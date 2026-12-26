//! What the core offers to the agents themselves, as an MCP server named `utatane`.
//!
//! Within a Project an agent may do these things by itself. Anything reaching into
//! another Project waits for the user, and so does nothing until they press a button.
use crate::session::{Doing, Kind, Session, State};
use crate::store::{self, App};
use crate::{queue, quota, talk, web};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Agents started by agents, at one time.
const HIRED: usize = 4;
/// Messages one session may send in an hour, so that two agents cannot talk forever.
const HOURLY: usize = 30;

/// Something an agent wants and only the user may allow.
#[derive(Serialize, Clone)]
pub struct Request {
    pub n: u32,
    pub text: String,
    #[serde(skip)]
    act: Act,
}

#[derive(Clone)]
enum Act {
    Send { to: u32, text: String, by: String, now: bool },
    Start { project: u32, kind: Kind, task: String, by: u32 },
}

/// A local port opened to the user's own devices, until its session closes.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Share {
    pub port: u16,
    pub at: u16,
    pub url: String,
    pub by: u32,
}

#[derive(Default)]
pub struct Desk {
    pub requests: std::sync::Mutex<Vec<Request>>,
    pub shares: std::sync::Mutex<Vec<Share>>,
    /// Who was started by an agent.
    hired: std::sync::Mutex<Vec<u32>>,
    sent: std::sync::Mutex<Vec<(u32, Instant)>>,
    /// `tailscale serve` changes one shared configuration.
    serving: tokio::sync::Mutex<()>,
}

impl Desk {
    pub fn new(shares: Vec<Share>) -> Self {
        Self { shares: shares.into(), ..Default::default() }
    }
}

fn list() -> Value {
    let id = json!({"type": "integer", "description": "Session id from list_sessions"});
    let kind = json!({"type": "string", "enum": ["claude", "codex", "agy"], "description": "Which CLI. Yours if omitted."});
    let tool = |name: &str, what: &str, props: Value, need: Value| json!({"name": name, "description": what, "inputSchema": {"type": "object", "properties": props, "required": need, "additionalProperties": false}});
    json!([
        tool("list_sessions", "List the agent sessions running in the user's utatane, with ids, titles and what each is doing. Yours is marked. By default only your own Project.", json!({"all": {"type": "boolean", "description": "Every Project"}}), json!([])),
        tool("read_session", "Read the latest messages of another session in your Project.", json!({"id": id, "count": {"type": "integer", "minimum": 1, "maximum": 30, "description": "How many messages. Default 6."}}), json!(["id"])),
        tool("send_message", "Send a message to another agent session. It is delivered when that agent is at rest, waking it if needed, and marked as coming from you. A session in another Project gets it only after the user allows it.", json!({"id": id, "text": {"type": "string"}, "when": {"type": "string", "enum": ["rest", "now"], "description": "rest, the default: when its work is done. now: it reads the message between two steps of the work under way, which goes on. Use now only for what cannot wait, such as a correction to what it is doing; anything else distracts it."}}), json!(["id", "text"])),
        tool("start_session", "Start a new agent session with a task of its own. It knows nothing of your conversation, so state everything it needs. It is asked to report back to you with send_message. Another Project needs the user's permission.", json!({"task": {"type": "string"}, "kind": kind, "project": {"type": "string", "description": "Name of another Project. Yours if omitted."}}), json!(["task"])),
        tool("resume_later", "Send yourself a message at a later time, for example to go on once the usage limit has lifted. The session is woken by itself; nothing has to stay open. Finish your turn after calling this. It replaces an earlier one of yours.", json!({"text": {"type": "string", "description": "What to tell you then"}, "after_limit": {"type": "boolean", "description": "When the current usage limit window resets"}, "at": {"type": "string", "description": "Or a time, RFC 3339 in UTC, like 2026-12-24T03:00:00Z"}, "minutes": {"type": "integer", "minimum": 1, "description": "Or so many minutes from now"}}), json!(["text"])),
        tool("share_local", "Open a web server running on this PC's localhost to the user's own devices, such as their phone, and get the https URL to give them. It is reachable only inside the user's private Tailscale network, never from the internet. It closes with this session. If the page says the host is not allowed, add the URL's host to the dev server's allowed hosts.", json!({"port": {"type": "integer", "minimum": 1, "maximum": 65535}, "stop": {"type": "boolean", "description": "Close it again"}}), json!(["port"])),
    ])
}

pub async fn post(app: &Arc<App>, h: &HeaderMap, m: Value) -> Value {
    let id = m["id"].clone();
    let result = match m["method"].as_str().unwrap_or("") {
        "ping" => json!({}),
        "initialize" => {
            let v = crate::mcp::version(m["params"]["protocolVersion"].as_str().unwrap_or(""));
            json!({"protocolVersion": v, "capabilities": {"tools": {}}, "serverInfo": {"name": "utatane", "version": "0"}, "instructions": "Work with the user's other agent sessions, resume later, and show local pages on the user's phone."})
        }
        "tools/list" => json!({"tools": list()}),
        "tools/call" => {
            let r = match caller(app, h, &m["params"]) {
                Some(me) => call(app, &me, m["params"]["name"].as_str().unwrap_or(""), &m["params"]["arguments"]).await,
                None => Err("utatane cannot tell which session this call comes from".into()),
            };
            let bad = r.is_err();
            json!({"isError": bad, "content": [{"type": "text", "text": r.unwrap_or_else(|e| e)}]})
        }
        _ => return json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}),
    };
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Claude and agy prove their session with its key. Codex calls from one server for
/// all of its threads and names the thread instead.
fn caller(app: &App, h: &HeaderMap, p: &Value) -> Option<Arc<Session>> {
    let text = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("");
    if let Some(s) = text("x-utatane-session").parse().ok().and_then(|i| app.session(i)) {
        return Some(s).filter(|s| web::same(text("x-utatane-key"), &s.key));
    }
    let id = p["_meta"]["threadId"].as_str()?;
    app.sessions.lock().unwrap().values().find(|s| s.kind == Kind::Codex && s.is(id)).cloned()
}

fn title(s: &Session) -> String {
    let t = s.info().title;
    if t.is_empty() { "無題".into() } else { t }
}

async fn call(app: &Arc<App>, me: &Arc<Session>, name: &str, a: &Value) -> Result<String, String> {
    let target = || a["id"].as_u64().and_then(|i| app.session(i as u32)).filter(|s| s.kind != Kind::Shell).ok_or("no such session".to_string());
    let text = |k: &str| a[k].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or(format!("{k} is missing"));
    let from = || format!("#{} {}", me.id, title(me));
    match name {
        "list_sessions" => {
            let names: std::collections::HashMap<_, _> = app.projects.lock().unwrap().iter().map(|p| (p.id, p.name.clone())).collect();
            let all: Vec<_> = app.sessions.lock().unwrap().values().filter(|s| s.kind != Kind::Shell && (a["all"] == true || s.project == me.project)).cloned().collect();
            let line = |s: &Arc<Session>| {
                let i = s.info();
                let doing = match (i.state, i.doing) {
                    (State::Live, Doing::Working) => "working",
                    (State::Live, Doing::Waiting) => "waiting for the user",
                    (State::Live, _) if !s.is_ready() => "starting",
                    (State::Live, _) => "at rest",
                    (State::Asleep, _) => "asleep (a message wakes it)",
                    (State::Exited, _) => "ended",
                };
                json!({"id": s.id, "you": s.id == me.id, "title": i.title, "cli": s.kind, "doing": doing, "project": names.get(&s.project)}).to_string()
            };
            Ok(all.iter().map(line).collect::<Vec<_>>().join("\n"))
        }
        "read_session" => {
            let s = target()?;
            if s.project != me.project {
                return Err("only sessions in your own Project can be read".into());
            }
            let (kind, id, n) = (s.kind, s.conversation().ok_or("it has said nothing yet")?, a["count"].as_u64().unwrap_or(6).clamp(1, 30) as usize);
            tokio::task::spawn_blocking(move || talk::latest(kind, &id, n)).await.map_err(|e| e.to_string())?.ok_or("it has said nothing yet".into())
        }
        "send_message" => {
            let (s, t) = (target()?, text("text")?);
            if s.id == me.id {
                return Err("that is you; use resume_later".into());
            }
            let now = match (&a["when"], a["when"].as_str()) {
                (Value::Null, _) | (_, Some("rest")) => false,
                (_, Some("now")) => true,
                _ => return Err("when is rest or now".into()),
            };
            allowed(app, me)?;
            if s.project != me.project {
                let how = if now { "、作業の終わりを待たずにすぐ" } else { "" };
                let what = format!("{} が「{}」へ{how}送ろうとしています:\n{t}", from(), title(&s));
                return ask(app, me, what, Act::Send { to: s.id, text: t.into(), by: from(), now }).await;
            }
            // As it is before the message, which may change it.
            let how = arrives(&s, now);
            deliver(app, s.id, t, &from(), now)?;
            Ok(format!("Queued. {how} A reply, if any, comes to you as a new message; do not wait for it in this turn."))
        }
        "start_session" => {
            let task = text("task")?;
            let kind: Kind = if a["kind"].is_null() { me.kind } else { serde_json::from_value(a["kind"].clone()).map_err(|_| "unknown kind")? };
            if kind == Kind::Shell {
                return Err("unknown kind".into());
            }
            let project = match a["project"].as_str() {
                None => me.project,
                Some(n) => app.projects.lock().unwrap().iter().find(|p| p.name.eq_ignore_ascii_case(n)).map(|p| p.id).ok_or("no such Project")?,
            };
            allowed(app, me)?;
            if project != me.project {
                let to = app.projects.lock().unwrap().iter().find(|p| p.id == project).map(|p| p.name.clone()).unwrap_or_default();
                let what = format!("{} が Project「{to}」で新しいセッションを始めようとしています:\n{task}", from());
                return ask(app, me, what, Act::Start { project, kind, task: task.into(), by: me.id }).await;
            }
            hire(app, project, kind, task, me.id).await.map(|id| format!("Started as session {id}. Its report comes to you as a new message; do not wait for it in this turn."))
        }
        "resume_later" => {
            let t = text("text")?;
            let at = if a["after_limit"] == true {
                store::after_limit_of(app, me.id)?
            } else if let Some(m) = a["minutes"].as_u64() {
                quota::now() + m.min(60 * 24 * 60) * 60
            } else {
                a["at"].as_str().filter(|t| t.ends_with('Z')).and_then(quota::epoch).ok_or("give after_limit, minutes, or at in UTC")?
            };
            let by = "予約".to_string();
            let n = queue::add(app, me.id, t, Some(at), false, Some(by.clone()))?;
            app.queue.lock().unwrap().retain(|q| q.session != me.id || q.n == n || q.by.as_ref() != Some(&by));
            Ok(format!("Set for {} minutes from now. End your turn; the message will arrive then.", (at - quota::now()).div_ceil(60)))
        }
        "share_local" => {
            let port = a["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or("port is missing")?;
            if a["stop"] == true {
                unshare(app, |s| s.port == port && s.by == me.id).await;
                return Ok("Closed.".into());
            }
            share(app, port, me.id).await
        }
        _ => Err("no such tool".into()),
    }
}

fn allowed(app: &App, me: &Session) -> Result<(), String> {
    let mut sent = app.desk.sent.lock().unwrap();
    sent.retain(|(_, t)| t.elapsed() < Duration::from_secs(3600));
    if sent.iter().filter(|(i, _)| *i == me.id).count() >= HOURLY {
        return Err(format!("limit of {HOURLY} messages an hour reached"));
    }
    sent.push((me.id, Instant::now()));
    Ok(())
}

/// What the sender may expect.
fn arrives(s: &Session, now: bool) -> &'static str {
    let i = s.info();
    match (i.state, i.doing) {
        _ if !now => "It is delivered as soon as that agent is at rest.",
        (State::Live, Doing::Waiting) => "That agent waits for the user's answer; it is delivered after that.",
        (State::Live, Doing::Working) if s.kind == Kind::Agy && !s.is_hosted() => "That agent cannot take messages during the work it is doing, so it is delivered as soon as the agent is at rest.",
        (State::Live, Doing::Working) => "That agent is at work and is handed it between two steps, or at the end if there is no further step.",
        _ => "That agent is not at work, so it is delivered shortly.",
    }
}

fn deliver(app: &App, to: u32, text: &str, by: &str, now: bool) -> Result<(), String> {
    queue::add(app, to, &format!("[utatane: セッション {by} からの連絡]\n{text}"), None, now, Some(by.into())).map(|_| ())
}

async fn hire(app: &Arc<App>, project: u32, kind: Kind, task: &str, by: u32) -> Result<u32, String> {
    {
        let mut h = app.desk.hired.lock().unwrap();
        h.retain(|i| app.session(*i).is_some_and(|s| s.is_live() || app.queue.lock().unwrap().iter().any(|q| q.session == *i && q.failed.is_none())));
        if h.len() >= HIRED {
            return Err(format!("{HIRED} sessions started by agents are already running; wait until one is done"));
        }
    }
    if crate::session::free_mb() < app.low_mb {
        return Err("this PC is short of memory; do the work yourself or try later".into());
    }
    let root = app.projects.lock().unwrap().iter().find(|p| p.id == project).map(|p| p.root.clone()).ok_or("no such Project")?;
    let i = web::open(app, web::New { kind, project: Some(project), cwd: Some(root), conversation: None, title: String::new(), anyway: false, beside: false, later: kind == Kind::Agy }).await.map_err(|e| e.1)?;
    app.desk.hired.lock().unwrap().push(i.id);
    let task = format!("[utatane: セッション #{by} からの依頼。終わったら utatane の send_message で id {by} に結果を伝えること]\n{task}");
    queue::add(app, i.id, &task, None, false, Some(format!("#{by}")))?;
    Ok(i.id)
}

async fn ask(app: &Arc<App>, me: &Session, text: String, act: Act) -> Result<String, String> {
    let n = app.fresh_id();
    {
        let mut r = app.desk.requests.lock().unwrap();
        if r.len() >= 20 {
            return Err("too many requests are waiting for the user".into());
        }
        r.push(Request { n, text: text.clone(), act });
    }
    app.home.touch();
    let (app, id, text) = (app.clone(), me.id, text.chars().take(160).collect::<String>());
    tokio::spawn(async move { store::announce(&app, id, "許可の確認", &text).await });
    Ok("The user is being asked. If they allow it, it happens by itself; go on without waiting.".into())
}

/// The user's own decision.
pub async fn decide(app: &Arc<App>, n: u32, allow: bool) -> Result<(), String> {
    let r = {
        let mut all = app.desk.requests.lock().unwrap();
        let i = all.iter().position(|r| r.n == n).ok_or("この確認はもう終わっています")?;
        all.remove(i)
    };
    app.home.touch();
    if !allow {
        return Ok(());
    }
    match r.act {
        Act::Send { to, text, by, now } => deliver(app, to, &text, &by, now),
        Act::Start { project, kind, task, by } => hire(app, project, kind, &task, by).await.map(|_| ()),
    }
}

async fn tailscale(a: &[&str]) -> Result<String, String> {
    let mut c = tokio::process::Command::new("tailscale");
    c.args(a).stdin(std::process::Stdio::null()).creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).kill_on_drop(true);
    let o = tokio::time::timeout(Duration::from_secs(15), c.output()).await.map_err(|_| "tailscale did not answer")?.map_err(|e| format!("tailscale: {e}"))?;
    if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().into()) }
}

async fn share(app: &Arc<App>, port: u16, by: u32) -> Result<String, String> {
    // Neither terminal server may be opened by an agent: not this one, nor swe-mux at its usual port.
    if port == app.port || port == 8765 {
        return Err("that port cannot be shared".into());
    }
    let _one = app.desk.serving.lock().await;
    if let Some(s) = app.desk.shares.lock().unwrap().iter().find(|s| s.port == port) {
        return Ok(s.url.clone());
    }
    let mut to = None;
    // Node servers often listen on one of the two only.
    for host in ["127.0.0.1", "[::1]"] {
        if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(1), tokio::net::TcpStream::connect(format!("{host}:{port}"))).await {
            to = Some(format!("http://{host}:{port}"));
            break;
        }
    }
    let to = to.ok_or(format!("nothing is listening on localhost:{port}"))?;
    let used: Value = serde_json::from_str(&tailscale(&["serve", "status", "--json"]).await?).unwrap_or_default();
    let at = (8450..8500).find(|p| used["TCP"][p.to_string()].is_null()).ok_or("no free port")?;
    let host = web::tailnet(app).await.map(|t| t.host).filter(|h| !h.is_empty()).ok_or("Tailscale is not running")?;
    // `serve` is for the tailnet only. `funnel`, which is not, is never used.
    tailscale(&["serve", "--bg", &format!("--https={at}"), &to]).await?;
    let url = format!("https://{host}:{at}/");
    app.desk.shares.lock().unwrap().push(Share { port, at, url: url.clone(), by });
    app.home.touch();
    Ok(url)
}

pub async fn unshare(app: &App, which: impl Fn(&Share) -> bool) {
    let _one = app.desk.serving.lock().await;
    let gone: Vec<Share> = app.desk.shares.lock().unwrap().iter().filter(|s| which(s)).cloned().collect();
    for s in gone {
        match tailscale(&["serve", &format!("--https={}", s.at), "off"]).await {
            Ok(_) => app.desk.shares.lock().unwrap().retain(|x| x.at != s.at),
            Err(e) => crate::log(&format!("unshare: {e}")),
        }
    }
    app.home.touch();
}

/// Closes what outlived its session, also after the core itself was restarted.
pub async fn tidy(app: Arc<App>) {
    loop {
        if app.desk.shares.lock().unwrap().iter().any(|s| app.session(s.by).is_none()) {
            unshare(&app, |s| app.session(s.by).is_none()).await;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}
