//! Every Codex conversation lives in one shared `codex app-server`; a session's
//! terminal is only a screen onto it. Closing the screen stops no work.
use crate::session::{hex, missing, random, Doing, Job, Kind, Res};
use crate::store::App;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

/// With no screen and no running turn, the server itself is given back after this.
const LINGER: Duration = Duration::from_secs(60);

struct Up {
    port: u16,
    token: String,
}

#[derive(Default)]
pub struct Hub {
    up: tokio::sync::Mutex<Option<Up>>,
    /// Held while a new screen waits for its conversation id, so two cannot swap.
    pub naming: Arc<tokio::sync::Mutex<()>>,
    /// Loaded conversations with a turn under way.
    busy: Mutex<HashMap<String, Doing>>,
    job: Mutex<std::sync::Weak<Job>>,
    out: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Value>>>,
}

/// What a screen needs to join.
#[derive(Clone)]
pub struct Address {
    pub url: String,
    pub token: String,
}

/// Takes a thread out of Codex's own archive, as going on with it requires.
pub fn unshelve(id: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(program()).args(["unarchive", id]).creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect()) }
}

/// The npm shim costs a cmd and a node per process; the program is beside it.
pub fn program() -> PathBuf {
    fn find(d: &Path, depth: u8) -> Option<PathBuf> {
        let mut dirs = vec![];
        for e in std::fs::read_dir(d).ok()?.flatten() {
            if e.file_name().eq_ignore_ascii_case("codex.exe") {
                return Some(e.path());
            }
            if e.path().is_dir() {
                dirs.push(e.path());
            }
        }
        dirs.iter().filter(|_| depth > 0).find_map(|d| find(d, depth - 1))
    }
    let shim = crate::mcp::resolve("codex");
    shim.parent().and_then(|d| find(&d.join("node_modules/@openai"), 7)).unwrap_or(shim)
}

impl Hub {
    /// Asks the server for something. An answer, if it matters, arrives in `heard`.
    pub fn ask(&self, method: &str, params: Value) {
        if let Some(o) = &*self.out.lock().unwrap() {
            let _ = o.send(json!({"id": 2, "method": method, "params": params}));
        }
    }

    pub fn job_mb(&self) -> u64 {
        self.job.lock().unwrap().upgrade().map_or(0, |j| j.mb())
    }

    /// Passes on what the user decided, and nothing else ever does.
    pub fn answer(&self, request: Value, allow: bool) {
        if let Some(o) = &*self.out.lock().unwrap() {
            let _ = o.send(json!({"id": request, "result": {"decision": if allow { "accept" } else { "decline" }}}));
        }
    }

    /// A closed conversation must not work on where nobody can see it.
    pub fn stop(&self, id: &str) {
        if self.busy.lock().unwrap().contains_key(id) {
            // An empty turn id means whichever turn is running.
            self.ask("turn/interrupt", json!({"threadId": id, "turnId": ""}));
        }
    }
}

fn same_folder(a: &str, b: &Path) -> bool {
    let n = |s: &str| s.trim_start_matches(r"\\?\").trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
    n(a) == n(&b.to_string_lossy())
}

pub async fn ensure(app: &Arc<App>) -> Res<Address> {
    let mut up = app.codex.up.lock().await;
    if up.is_none() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        let u = Up { port, token: hex(&random::<24>()) };
        let ready = serve(app, &u).await?;
        tokio::spawn(keep(app.clone(), ready));
        *up = Some(u);
    }
    let u = up.as_ref().unwrap();
    Ok(Address { url: format!("ws://127.0.0.1:{}", u.port), token: u.token.clone() })
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn serve(app: &Arc<App>, u: &Up) -> Res<(Arc<Job>, Socket)> {
    let file = app.data.join("codex-token");
    std::fs::write(&file, &u.token).map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(program());
    for n in app.door.names() {
        c.arg("-c").arg(format!("mcp_servers.{n}={{url=\"http://127.0.0.1:{}/mcp/{n}\",bearer_token_env_var=\"UTATANE_MCP_TOKEN\"}}", app.port));
    }
    let port = app.port;
    // Our own tools ask the user themselves where that is due.
    c.arg("-c").arg(format!("mcp_servers.utatane={{url=\"http://127.0.0.1:{port}/mcp/utatane\",bearer_token_env_var=\"UTATANE_MCP_TOKEN\",default_tools_approval_mode=\"approve\"}}"));
    c.args(["app-server", "--listen", &format!("ws://127.0.0.1:{}", u.port), "--ws-auth", "capability-token", "--ws-token-file"]);
    c.arg(&file).env("UTATANE_MCP_TOKEN", &app.mcp_token).current_dir(&app.data);
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    std::os::windows::process::CommandExt::creation_flags(&mut c, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let child = c.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { missing("codex") } else { format!("codex: {e}") })?;
    let job = Arc::new(Job::holding(child.id())?);
    *app.codex.job.lock().unwrap() = Arc::downgrade(&job);
    let mut last = String::new();
    for _ in 0..150 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut r = format!("ws://127.0.0.1:{}", u.port).into_client_request().map_err(|e| e.to_string())?;
        r.headers_mut().insert("authorization", format!("Bearer {}", u.token).parse().unwrap());
        match tokio_tungstenite::connect_async(r).await {
            Ok((mut ws, _)) => {
                let _ = std::fs::remove_file(&file);
                let hello = json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "utatane", "version": "0"}}});
                for m in [hello, json!({"method": "initialized"}), json!({"id": 2, "method": "account/rateLimits/read"})] {
                    ws.send(Message::text(m.to_string())).await.map_err(|e| e.to_string())?;
                }
                return Ok((job, ws));
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("codex server did not answer: {last}"))
}

/// Listens until the server is not needed, and brings it back if it dies while
/// it is. Screens reconnect by themselves, so the address must not change.
async fn keep(app: Arc<App>, first: (Arc<Job>, Socket)) {
    let mut now = Some(first);
    let mut failures = 0u32;
    loop {
        if let Some((job, mut ws)) = now.take() {
            let began = std::time::Instant::now();
            let mut unused = 0;
            let (out, mut asked) = tokio::sync::mpsc::unbounded_channel();
            *app.codex.out.lock().unwrap() = Some(out);
            loop {
                let m = tokio::select! {
                    m = ws.next() => m,
                    Some(m) = asked.recv() => {
                        if ws.send(Message::text(m.to_string())).await.is_err() { break }
                        continue
                    }
                    _ = tokio::time::sleep(LINGER / 4) => {
                        unused = if needed(&app) { 0 } else { unused + 1 };
                        if unused < 4 { continue }
                        // Under the lock, so no screen can be joining meanwhile.
                        let mut up = app.codex.up.lock().await;
                        if needed(&app) { unused = 0; continue }
                        *up = None;
                        job.kill();
                        return;
                    }
                };
                match m {
                    Some(Ok(Message::Text(t))) => if let Ok(m) = serde_json::from_str(&t) { heard(&app, &m) },
                    Some(Ok(_)) => {}
                    _ => break,
                }
            }
            job.kill();
            app.codex.busy.lock().unwrap().clear();
            if began.elapsed() > LINGER {
                failures = 0;
            }
        }
        failures += 1;
        let mut up = app.codex.up.lock().await;
        if !needed(&app) || failures > 5 {
            *up = None;
            return;
        }
        now = serve(&app, up.as_ref().unwrap()).await.ok();
    }
}

fn needed(app: &App) -> bool {
    !app.codex.busy.lock().unwrap().is_empty() || app.sessions.lock().unwrap().values().any(|s| s.kind == Kind::Codex && s.is_live())
}

fn heard(app: &App, m: &Value) {
    let p = &m["params"];
    let method = m["method"].as_str().unwrap_or("");
    if !method.is_empty() && !m["id"].is_null() {
        return question(app, method, m);
    }
    match method {
        "" if m["result"]["rateLimits"].is_object() => crate::quota::codex(app, &m["result"]),
        "" => adopt(app, &m["result"]["thread"]),
        "account/rateLimits/updated" => crate::quota::codex(app, p),
        "thread/started" => adopt(app, &p["thread"]),
        "thread/name/updated" => {
            if let (Some(s), Some(n)) = (shows(app, p), p["threadName"].as_str()) {
                s.title(n.into());
            }
        }
        // Answered, here or on a screen.
        "serverRequest/resolved" => {
            if let Some(s) = shows(app, p).filter(|s| s.asked_by(&p["requestId"])) {
                s.does(Doing::Working, 0);
            }
            app.codex.ask("thread/unsubscribe", json!({"threadId": p["threadId"]}));
        }
        "thread/status/changed" => {
            let Some(id) = p["threadId"].as_str() else { return };
            let d = match p["status"]["type"].as_str() {
                Some("active") if p["status"]["activeFlags"].as_array().is_some_and(|f| !f.is_empty()) => Doing::Waiting,
                Some("active") => Doing::Working,
                _ => Doing::Idle,
            };
            {
                let mut b = app.codex.busy.lock().unwrap();
                if d == Doing::Idle { b.remove(id); } else { b.insert(id.into(), d); }
            }
            let s = app.sessions.lock().unwrap().values().find(|s| s.is(id)).cloned();
            match s {
                // Joining is the only way to be told what the question is.
                Some(s) if d == Doing::Waiting && s.info().ask.is_some() => {}
                Some(s) if d == Doing::Waiting => {
                    s.asks("回答を待っています".into(), false, None);
                    app.codex.ask("thread/resume", json!({"threadId": id, "excludeTurns": true}));
                }
                Some(s) if d == Doing::Idle => s.done(0, String::new()),
                Some(s) => s.does(d, 0),
                // Perhaps picked with `/resume`, which announces nothing.
                None if d != Doing::Idle => app.codex.ask("thread/read", json!({"threadId": id})),
                None => {}
            }
        }
        _ => {}
    }
}

fn shows(app: &App, p: &Value) -> Option<Arc<crate::session::Session>> {
    let id = p["threadId"].as_str()?;
    app.sessions.lock().unwrap().values().find(|s| s.is(id)).cloned()
}

fn question(app: &App, method: &str, m: &Value) {
    let p = &m["params"];
    let Some(s) = shows(app, p) else { return };
    let reason = p["reason"].as_str().unwrap_or("");
    let (text, plain) = match method {
        "item/commandExecution/requestApproval" => (p["command"].as_str().unwrap_or(reason).to_string(), true),
        "item/fileChange/requestApproval" => (format!("ファイルの変更 {reason}"), true),
        // Left to the screen: these need more than a yes or no.
        _ => ("端末を開いて答えてください".to_string(), false),
    };
    s.asks(text, plain, Some(m["id"].clone()));
}

/// Finds the session whose screen shows this conversation.
fn adopt(app: &App, t: &Value) {
    // Codex also starts hidden conversations, for example to pick a title.
    let (Some(id), Some("user")) = (t["id"].as_str(), t["threadSource"].as_str()) else { return };
    if t["ephemeral"] == true || !t["parentThreadId"].is_null() {
        return;
    }
    let all = app.sessions.lock().unwrap();
    if all.values().any(|s| s.is(id)) {
        return;
    }
    let here = || all.values().filter(|s| s.kind == Kind::Codex && s.is_live() && same_folder(t["cwd"].as_str().unwrap_or(""), &s.cwd));
    // A new screen, or else `/new` in the one last typed into.
    if let Some(s) = here().find(|s| s.conversation().is_none()).or_else(|| here().max_by_key(|s| s.typed())) {
        s.converse(id);
        if let Some(d) = app.codex.busy.lock().unwrap().get(id) {
            s.does(*d, 0);
        }
    }
}
