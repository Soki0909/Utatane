//! Every Codex conversation lives in one shared `codex app-server`; a session's
//! terminal is only a screen onto it. Closing the screen stops no work.
use crate::session::{hex, missing, random, Doing, Job, Kind, Res};
use crate::store::App;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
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
    resume_cwd: bool,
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
    /// Who waits for the answer to which question of ours.
    asked: Mutex<HashMap<u64, tokio::sync::oneshot::Sender<Value>>>,
    /// The folders the running server was told to trust.
    trusted: Mutex<Vec<String>>,
}

/// What a screen needs to join.
#[derive(Clone)]
pub struct Address {
    pub url: String,
    pub token: String,
    pub resume_cwd: bool,
}

/// Takes a thread out of Codex's own archive, as going on with it requires.
pub fn unshelve(id: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(program()).args(["unarchive", id]).creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect()) }
}

/// The npm shim costs a cmd and a node per process; the program is beside it.
pub fn program() -> PathBuf {
    let shim = crate::mcp::resolve("codex");
    shim.parent().and_then(|d| find(&d.join("node_modules/@openai"), 7)).unwrap_or(shim)
}

fn find(d: &Path, depth: u8) -> Option<PathBuf> {
    let mut dirs = vec![];
    for e in std::fs::read_dir(d).ok()?.flatten() {
        if e.file_name().eq_ignore_ascii_case("codex.exe") {
            return Some(e.path());
        }
        // An update leaves the old one in `.codex-…` while it runs, and that comes first.
        if e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.') {
            dirs.push(e.path());
        }
    }
    dirs.iter().filter(|_| depth > 0).find_map(|d| find(d, depth - 1))
}

impl Hub {
    /// Asks the server for something. An answer, if it matters, arrives in `heard`.
    pub fn ask(&self, method: &str, params: Value) {
        if let Some(o) = &*self.out.lock().unwrap() {
            let _ = o.send(json!({"id": 2, "method": method, "params": params}));
        }
    }

    /// Asks, and waits for what it says, be it a result or an error.
    async fn call(&self, method: &str, params: Value) -> Res<Value> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1000);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tell, heard) = tokio::sync::oneshot::channel();
        self.asked.lock().unwrap().insert(id, tell);
        let sent = self.out.lock().unwrap().as_ref().is_some_and(|o| o.send(json!({"id": id, "method": method, "params": params})).is_ok());
        let r = if sent { tokio::time::timeout(Duration::from_secs(20), heard).await.ok().and_then(Result::ok) } else { None };
        self.asked.lock().unwrap().remove(&id);
        r.ok_or_else(|| "Codex の応答がありません".into())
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

/// Folders to start in without the question whether to trust them, the way Codex
/// writes them, if the user agreed to it.
fn trusted(app: &App) -> Vec<String> {
    if !app.home.options.lock().unwrap().consent {
        return vec![];
    }
    let mut v: Vec<_> = trustable(app).iter().map(|f| key(f)).collect();
    v.sort();
    v.dedup();
    v
}

/// The folders that agreeing is about: those the user added. They are shown before the
/// user agrees, for an older list does not say which were added.
///
/// Codex applies each to the folder itself or, if it is the top of a repository, to that
/// repository. A drive or a home could then stand for everything below, so these stay
/// questions, and so does what the user told Codex not to trust.
pub fn trustable(app: &App) -> Vec<String> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    let config = std::env::var_os("CODEX_HOME").map_or_else(|| home.join(".codex"), PathBuf::from).join("config.toml");
    let refused = match std::fs::read_to_string(config) {
        Ok(t) => refused(&t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        // It may hold a no that we cannot see.
        Err(_) => return vec![],
    };
    let all = app.projects.lock().unwrap();
    let home = key(&home.to_string_lossy());
    all.iter().filter(|p| p.added).map(|p| p.root.to_string_lossy().into_owned()).filter(|f| may_trust(&key(f), &home, &refused)).collect()
}

/// Codex compares them in lower case on Windows.
fn key(folder: &str) -> String {
    let k = folder.trim_start_matches(r"\\?\").replace('/', "\\").to_ascii_lowercase();
    k.trim_end_matches('\\').to_string()
}

fn may_trust(folder: &str, home: &str, refused: &[String]) -> bool {
    let within = |inner: &str, outer: &str| inner.strip_prefix(outer).is_some_and(|r| r.is_empty() || r.starts_with('\\'));
    // A drive has lost its backslash here, and a share is \\server\name.
    let deep = folder.trim_start_matches('\\').matches('\\').count() > usize::from(folder.starts_with('\\'));
    deep && !within(home, folder) && !refused.iter().any(|r| within(folder, r))
}

/// What Codex's settings mark as `untrusted`. Only the names of folders are kept.
fn refused(config: &str) -> Vec<String> {
    let mut last: Option<String> = None;
    let mut all = vec![];
    for l in config.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        if l.starts_with('[') {
            last = None;
        }
        // `[projects."C:\\x"]`, `projects.'C:\x'.trust_level = …`, or one line for all.
        for part in l.split_inclusive(['}', ',']) {
            if let Some((q, at)) = part.find(['"', '\'']).map(|i| (part.as_bytes()[i] as char, i)) {
                let name = part[at + 1..].split(q).next().unwrap_or("");
                if name.contains(['\\', '/']) {
                    last = Some(key(&if q == '"' { name.replace("\\\\", "\\") } else { name.into() }));
                }
            }
            if part.contains("trust_level") && part.contains("untrusted") {
                all.extend(last.clone());
            }
        }
    }
    all
}

pub async fn ensure(app: &Arc<App>) -> Res<Address> {
    // A server learns whom to trust only when it starts. One that nobody uses makes way.
    for _ in 0..50 {
        if app.codex.up.lock().await.is_none() || needed(app) || *app.codex.trusted.lock().unwrap() == trusted(app) {
            break;
        }
        if let Some(j) = app.codex.job.lock().unwrap().upgrade() {
            j.kill();
        }
        // `keep` sees it end.
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let mut up = app.codex.up.lock().await;
    if up.is_none() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        let program = program();
        let resume_cwd = run(&program, "--version", 3).await.is_ok_and(|v| supports_resume_cwd(&v));
        let u = Up { port, token: hex(&random::<24>()), resume_cwd };
        let ready = serve(app, &u).await?;
        tokio::spawn(keep(app.clone(), ready));
        *up = Some(u);
    }
    let u = up.as_ref().unwrap();
    Ok(Address { url: format!("ws://127.0.0.1:{}", u.port), token: u.token.clone(), resume_cwd: u.resume_cwd })
}

// 0.180.0 is the first version verified here. Keep older or unknown builds on
// their existing startup arguments.
fn supports_resume_cwd(version: &str) -> bool {
    let Some(version) = version.strip_prefix("codex-cli ") else { return false };
    let mut parts = version.split('.');
    let parsed = (|| Some((parts.next()?.parse::<u32>().ok()?, parts.next()?.parse::<u32>().ok()?, parts.next()?.parse::<u32>().ok()?)))();
    parts.next().is_none() && parsed.is_some_and(|v| v >= (0, 180, 0))
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn serve(app: &Arc<App>, u: &Up) -> Res<(Arc<Job>, Socket)> {
    let file = app.data.join("codex-token");
    std::fs::write(&file, &u.token).map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(program());
    for n in app.door.names() {
        c.arg("-c").arg(format!("mcp_servers.{n}={{url=\"http://127.0.0.1:{}/mcp/{n}\",bearer_token_env_var=\"UTATANE_MCP_TOKEN\"}}", app.port));
    }
    let folders = trusted(app);
    if !folders.is_empty() {
        // For this process only. The user's own settings stay as they are.
        let all: Vec<_> = folders.iter().map(|f| format!("{}={{trust_level=\"trusted\"}}", json!(f))).collect();
        c.arg("-c").arg(format!("projects={{{}}}", all.join(",")));
    }
    *app.codex.trusted.lock().unwrap() = folders;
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
            *app.codex.out.lock().unwrap() = None;
            app.codex.asked.lock().unwrap().clear();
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
    if let Some(who) = m["id"].as_u64().and_then(|i| app.codex.asked.lock().unwrap().remove(&i)) {
        let _ = who.send(m.clone());
        return;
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

/// Hands a message to the turn under way, past the screen, so that it can answer no
/// question. `false`: not taken, try again later.
///
/// The server says yes before the agent reads it, and forgets it if the turn is stopped
/// first. So it counts as sent once it is in the conversation, under the name we gave it.
pub async fn steer(app: &Arc<App>, s: &crate::session::Session, q: &crate::queue::Queued) -> Res<bool> {
    let hub = &app.codex;
    let Some(id) = s.conversation().filter(|_| s.info().ask.is_none()) else { return Ok(false) };
    let Ok(turns) = hub.call("thread/turns/list", json!({"threadId": id, "limit": 1})).await else { return Ok(false) };
    let Ok(items) = hub.call("thread/items/list", json!({"threadId": id, "limit": 1, "sortDirection": "desc"})).await else { return Ok(false) };
    // An older Codex without these could not tell us whether it arrived.
    if turns["error"]["code"] == -32601 || items["error"]["code"] == -32601 {
        crate::queue::no_hurry(app, q.n);
        return Ok(false);
    }
    let last = &turns["result"]["data"][0];
    let Some(turn) = last["id"].as_str().filter(|_| last["status"] == "inProgress" && items["error"].is_null()) else { return Ok(false) };
    if s.info().ask.is_some() {
        return Ok(false);
    }
    if !crate::queue::begin(app, q.n) {
        return Ok(true);
    }
    let name = format!("utatane-{}", hex(&random::<8>()));
    let unsure = |_| "届いたか確かめられません。端末を確かめてください".to_string();
    let params = json!({"threadId": id, "expectedTurnId": turn, "clientUserMessageId": name, "input": [{"type": "text", "text": q.text}]});
    if !hub.call("turn/steer", params).await.map_err(unsure)?["error"].is_null() {
        // The turn has just ended, or is one that takes nothing, such as a review.
        return Ok(false);
    }
    let (mut n, mut rest) = (0, 0);
    while rest < 3 {
        n += 1;
        tokio::time::sleep(Duration::from_secs(if n < 10 { 1 } else { 3 })).await;
        rest = if hub.busy.lock().unwrap().contains_key(&id) { 0 } else { rest + 1 };
        // At work it is among the last. Once all is over, look through the whole turn.
        if taken(hub, &id, turn, &name, rest == 3).await.map_err(unsure)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the message of this name is in the conversation.
async fn taken(hub: &Hub, id: &str, turn: &str, name: &str, all: bool) -> Res<bool> {
    let mut p = json!({"threadId": id, "limit": if all { 100 } else { 10 }, "sortDirection": "desc"});
    loop {
        let r = hub.call("thread/items/list", p.clone()).await?;
        let page = r["result"]["data"].as_array().ok_or("no list")?;
        if page.iter().any(|i| i["item"]["clientId"] == name) {
            return Ok(true);
        }
        let next = &r["result"]["nextCursor"];
        // Newest first, and the ids of turns grow: an older one ends the search.
        if !all || next.is_null() || page.iter().any(|i| i["turnId"].as_str().is_some_and(|t| t < turn)) {
            return Ok(false);
        }
        p["cursor"] = next.clone();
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

/// How the last update went, in `codex.json`.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Updated {
    /// Seconds since 1970.
    at: u64,
    from: String,
    /// Empty if it failed.
    to: String,
    failed: String,
}

pub fn updated(app: &App) -> Updated {
    std::fs::read(app.data.join("codex.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// For those who agreed: once a day, while no Codex runs, Codex's own `codex update`.
/// The other two update themselves and do not ask.
pub async fn update(app: Arc<App>) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let last = updated(&app);
        if !app.home.options.lock().unwrap().consent || crate::quota::now() < last.at + 86400 {
            continue;
        }
        // Held, so that no session starts on a program that is being replaced.
        let Ok(up) = app.codex.up.try_lock() else { continue };
        let program = program();
        // Windows lets nobody write to a program that runs, perhaps outside of here.
        if up.is_some() || needed(&app) || std::fs::OpenOptions::new().write(true).open(&program).is_err() {
            continue;
        }
        let Ok(from) = run(&program, "--version", 30).await else { continue };
        // The user went back to it, and so stays there.
        if !last.to.is_empty() && last.from == from {
            continue;
        }
        let r = run(&crate::mcp::resolve("codex"), "update", 600).await;
        let to = run(&self::program(), "--version", 30).await;
        let mut now = Updated { at: crate::quota::now(), ..last };
        match (r, to) {
            (_, Err(e)) => (now.from, now.to, now.failed) = (from, String::new(), format!("起動できません: {e}")),
            (Err(e), Ok(v)) if v == from => now.failed = e,
            (_, Ok(to)) => {
                now.failed.clear();
                if to != from {
                    (now.from, now.to) = (from, to);
                }
            }
        }
        crate::log(&format!("codex update: {} -> {} {}", now.from, now.to, now.failed));
        if let Err(e) = crate::store::replace(&app.data.join("codex.json"), &serde_json::to_vec(&now).unwrap()) {
            crate::log(&format!("codex.json: {e}"));
        }
        drop(up);
    }
}

/// Its last line, or why it failed.
async fn run(program: &Path, arg: &str, secs: u64) -> Res<String> {
    let mut c = tokio::process::Command::new(program);
    c.arg(arg).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).kill_on_drop(true);
    let child = c.spawn().map_err(|e| e.to_string())?;
    // It works through others, which must not outlive it.
    let _job = child.id().map(Job::holding);
    let out = tokio::time::timeout(Duration::from_secs(secs), child.wait_with_output()).await.map_err(|_| "時間内に終わりませんでした")?.map_err(|e| e.to_string())?;
    let last = |b: &[u8]| String::from_utf8_lossy(b).lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("").chars().take(200).collect::<String>();
    if out.status.success() { Ok(last(&out.stdout)) } else { Err(format!("{} {}", out.status, last(&out.stderr))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_releases_get_resume_cwd() {
        assert!(supports_resume_cwd("codex-cli 0.180.0"));
        assert!(supports_resume_cwd("codex-cli 1.0.0"));
        assert!(!supports_resume_cwd("codex-cli 0.179.0"));
        assert!(!supports_resume_cwd("codex-cli 0.180.0-alpha.1"));
        assert!(!supports_resume_cwd("unknown"));
    }

    #[test]
    fn what_an_update_left_behind_is_not_started() {
        let d = std::env::temp_dir().join(format!("utatane-codex-{}", std::process::id()));
        for n in [".codex-gone", "codex"] {
            std::fs::create_dir_all(d.join(n).join("vendor/bin")).unwrap();
            std::fs::write(d.join(n).join("vendor/bin/codex.exe"), "").unwrap();
        }
        let found = find(&d, 7);
        std::fs::remove_dir_all(d.join("codex")).unwrap();
        let old_only = find(&d, 7);
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(found, Some(d.join("codex").join("vendor/bin").join("codex.exe")));
        assert_eq!(old_only, None);
    }

    #[test]
    fn only_a_folder_of_its_own_is_trusted() {
        let ok = |f: &str| may_trust(&key(f), r"c:\users\me", &[r"c:\work\no".to_string()]);
        assert!(ok(r"C:\Users\me\app") && ok(r"C:\work\nothing\") && ok("D:/code/x") && ok(r"\\server\share\x"));
        assert!(!ok(r"C:\") && !ok(r"C:\Users") && !ok(r"C:\Users\Me") && !ok(r"D:\") && !ok(r"\\server\share"));
        assert!(!ok(r"C:\work\no") && !ok(r"C:\work\NO\deep"));
    }

    #[test]
    fn a_no_to_codex_is_found_however_it_is_written() {
        let t = r#"
model = "x"
[projects."C:\\a"]
trust_level = "trusted"
[projects.'C:\b']
trust_level = "untrusted" # mine
[other]
trust_level = "untrusted"
"#;
        assert_eq!(refused(t), [r"c:\b"]);
        assert_eq!(refused(r#"projects."C:\\C".trust_level = "untrusted""#), [r"c:\c"]);
        assert_eq!(refused(r#"projects = { "C:\\d" = { trust_level = "trusted" }, 'C:\e' = { trust_level = "untrusted" } }"#), [r"c:\e"]);
    }
}
