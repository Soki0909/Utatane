//! Everything reachable over HTTP. It serves a shell, so `guard` comes first.
use crate::ring::Read;
use crate::session::{self, Info, Kind, Session};
use crate::store::{self, App, Command};
use crate::{codex, push, quota, talk, tools, view};
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State as Ax};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const CHUNK: usize = 64 * 1024;
type S = Ax<Arc<App>>;

/// This computer's name in the tailnet and the one person who may come through it.
#[derive(Clone)]
pub struct Tailnet {
    pub host: String,
    login: String,
    asked: Instant,
}

pub async fn tailnet(app: &App) -> Option<Tailnet> {
    let known = app.tailnet.lock().unwrap().clone();
    // Asked again now and then: Tailscale may have started later, or changed hands.
    if let Some(t) = known.filter(|t| t.asked.elapsed() < Duration::from_secs(if t.host.is_empty() { 10 } else { 3600 })) {
        return Some(t);
    }
    let mut c = tokio::process::Command::new("tailscale");
    c.args(["status", "--json"]).creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(5), c.output()).await.ok().and_then(|o| o.ok()).map(|o| o.stdout).unwrap_or_default();
    let j: serde_json::Value = serde_json::from_slice(&out).unwrap_or_default();
    let host = j["Self"]["DNSName"].as_str().unwrap_or("").trim_end_matches('.').to_lowercase();
    let login = j["User"][j["Self"]["UserID"].to_string()]["LoginName"].as_str().unwrap_or("").to_string();
    let t = Tailnet { host, login, asked: Instant::now() };
    *app.tailnet.lock().unwrap() = Some(t.clone());
    Some(t)
}

fn err(code: StatusCode, m: impl Into<String>) -> Response {
    (code, m.into()).into_response()
}

pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (p, q)| x | (p ^ q)) == 0
}

/// This serves a shell, so every request proves three things: it named this host
/// (DNS rebinding), it holds the token, and a page elsewhere did not send it.
async fn guard(Ax(app): S, req: Request, next: Next) -> Response {
    let h = &req.headers().clone();
    let text = |n: header::HeaderName| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("");
    let host = text(header::HOST);
    // Tailscale Serve names the person and drops any such header that came from
    // outside, so on this route their name stands in for the token.
    let mut owner = false;
    if !app.hosts.iter().any(|x| x == host) {
        let name = host.rsplit_once(':').map_or(host, |(n, _)| n).to_lowercase();
        let t = if name.ends_with(".ts.net") { tailnet(&app).await } else { None };
        match t.filter(|t| t.host == name) {
            Some(t) => owner = !t.login.is_empty() && h.get("tailscale-user-login").is_some_and(|v| v.as_bytes() == t.login.as_bytes()),
            None => return err(StatusCode::MISDIRECTED_REQUEST, "unknown host"),
        }
    }
    // How many are at work, or which and why, for `install.ps1`, which holds no token. This PC only.
    if req.uri().path() == "/busy" && !h.contains_key(header::ORIGIN) && host == format!("127.0.0.1:{}", app.port) {
        let all: Vec<_> = app.sessions.lock().unwrap().values().filter_map(|s| Some(format!("#{} {}", s.id, s.busy()?))).collect();
        return if req.uri().query() == Some("why") { all.join("、") } else { all.len().to_string() }.into_response();
    }
    // Checked against the session's own key by the handler.
    if req.uri().path() == "/event" && !h.contains_key(header::ORIGIN) {
        return next.run(req).await;
    }
    if req.uri().path().starts_with("/mcp/") {
        let t = text(header::AUTHORIZATION).strip_prefix("Bearer ").unwrap_or("");
        // A browser never belongs here, and it always names its origin.
        if h.contains_key(header::ORIGIN) || !same(t, &app.mcp_token) {
            return err(StatusCode::UNAUTHORIZED, "bad token");
        }
        return next.run(req).await;
    }
    if let Some(t) = req.uri().query().and_then(|q| q.strip_prefix("t=")) {
        if req.uri().path() == "/" && same(t, &app.token) {
            let c = format!(
                "utatane{}={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000",
                app.port, app.token
            );
            // A page rather than a redirect: a Strict cookie is not sent on a
            // redirect chain that began at another site.
            let page = "<script>location.replace('/'+location.hash)</script>";
            return ([(header::SET_COOKIE, c), (header::CONTENT_TYPE, "text/html".into())], page).into_response();
        }
    }
    let name = format!("utatane{}=", app.port);
    let known = text(header::COOKIE)
        .split("; ")
        .filter_map(|c| c.strip_prefix(&name))
        .any(|t| same(t, &app.token));
    if !known && !owner {
        return err(StatusCode::UNAUTHORIZED, "open the link printed at start");
    }
    if h.contains_key(header::UPGRADE) || req.method() != Method::GET {
        let o = text(header::ORIGIN);
        if o.strip_prefix("https://").or(o.strip_prefix("http://")) != Some(host) {
            return err(StatusCode::FORBIDDEN, "cross-origin");
        }
    }
    next.run(req).await
}

const CSP: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; frame-ancestors 'none'";

fn matches_etag(h: &HeaderMap, etag: &str) -> bool {
    h.get_all(header::IF_NONE_MATCH).iter().any(|v| {
        let mut quoted = false;
        v.as_bytes().split(|&b| {
            if b == b'"' { quoted = !quoted; }
            b == b',' && !quoted
        }).any(|tag| {
            let tag = tag.trim_ascii();
            tag == b"*" || tag.strip_prefix(b"W/").unwrap_or(tag) == etag.as_bytes()
        })
    })
}

fn asset(req: &HeaderMap, kind: &'static str, cache: &'static str, etag: &'static str, b: &'static [u8], gzip: bool) -> Response {
    let h = [(header::CACHE_CONTROL, cache), (header::ETAG, etag), (header::CONTENT_SECURITY_POLICY, CSP)];
    if matches_etag(req, etag) {
        return (StatusCode::NOT_MODIFIED, h).into_response();
    }
    let mut r = (h, [(header::CONTENT_TYPE, kind)], Bytes::from_static(b)).into_response();
    if gzip {
        r.headers_mut().insert(header::CONTENT_ENCODING, header::HeaderValue::from_static("gzip"));
    }
    r
}

async fn list(Ax(app): S) -> Json<Vec<Info>> {
    let all: Vec<_> = app.sessions.lock().unwrap().values().cloned().collect();
    Json(all.iter().map(|s| s.info()).collect())
}

fn done(r: Result<(), String>) -> Response {
    match r {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(m) => err(StatusCode::CONFLICT, m),
    }
}

async fn command(Ax(app): S, Json(c): Json<Command>) -> Response {
    done(store::run(&app, c).await)
}

/// All of a question that is too long for the state.
async fn question(Ax(app): S, Path((id, n)): Path<(u32, u32)>) -> Response {
    match app.session(id).and_then(|s| s.question(n)) {
        Some(t) => t.to_string().into_response(),
        None => err(StatusCode::CONFLICT, "この確認はもう終わっています"),
    }
}

/// Sends the whole state at once and after every change, so a page never polls.
async fn live(Ax(app): S, up: WebSocketUpgrade) -> Response {
    up.read_buffer_size(1024).write_buffer_size(1024).max_message_size(1024).on_upgrade(move |mut w| async move {
        let mut changes = app.home.changed.subscribe();
        let mut last = String::new();
        loop {
            changes.borrow_and_update();
            let now = serde_json::to_string(&app.shown()).unwrap();
            if now != last {
                if w.send(Message::Text(now.clone().into())).await.is_err() {
                    return;
                }
                last = now;
            }
            tokio::select! {
                c = changes.changed() => if c.is_err() { return },
                m = w.recv() => if !matches!(m, Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Text(_)))) { return },
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    })
}

#[derive(Deserialize)]
struct Dir {
    #[serde(default)]
    path: String,
}

/// Folders only, for choosing a Project.
async fn dirs(Query(d): Query<Dir>) -> Response {
    let at = if d.path.is_empty() { std::env::var("USERPROFILE").unwrap_or_default() } else { d.path };
    let at = PathBuf::from(at);
    let Ok(all) = std::fs::read_dir(&at) else { return err(StatusCode::NOT_FOUND, "フォルダを開けません") };
    let mut names: Vec<_> = all.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with(['.', '$'])).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.truncate(500);
    Json(serde_json::json!({"path": at, "parent": at.parent(), "names": names})).into_response()
}

#[derive(Deserialize)]
struct Talk {
    kind: Kind,
    id: String,
    before: Option<u64>,
}

async fn conversation(Query(q): Query<Talk>) -> Response {
    let read = tokio::task::spawn_blocking(move || talk::open(q.kind, &q.id, q.before).ok_or_else(|| talk::exists(q.kind, &q.id)));
    match read.await {
        Ok(Ok(p)) => Json(p).into_response(),
        // Antigravity's older form, which only it can read.
        Ok(Err(true)) if q.kind == Kind::Agy => err(StatusCode::CONFLICT, "この会話は、再開すると読めます"),
        _ => err(StatusCode::NOT_FOUND, "まだ会話がありません"),
    }
}

#[derive(Deserialize)]
struct Looking {
    #[serde(default)]
    words: String,
}

/// A conversation of any time, open or not.
#[derive(serde::Serialize)]
struct Found {
    project: u32,
    archived: bool,
    #[serde(flatten)]
    past: talk::Past,
}

async fn history(Ax(app): S, Query(q): Query<Looking>) -> Response {
    let (projects, closed, marks) = (app.projects.lock().unwrap().clone(), app.closed.lock().unwrap().clone(), app.marks.lock().unwrap().clone());
    let look = move || {
        let all = talk::past(&closed, &marks.names, q.words.trim(), |id, d| marks.project(&projects, id, d));
        let shelved = talk::shelved();
        all.into_iter().map(|(project, past)| Found { project, archived: marks.is_archived(&past.id, &shelved), past }).collect::<Vec<_>>()
    };
    match tokio::task::spawn_blocking(look).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct Since {
    days: u64,
}

/// An estimate, worked out from the CLIs' records each time it is asked for.
async fn spend(Ax(app): S, Query(q): Query<Since>) -> Response {
    let mut mine = app.closed.lock().unwrap().clone();
    mine.extend(app.sessions.lock().unwrap().values().filter_map(|s| s.past()));
    let own = std::fs::read_to_string(app.data.join("prices.txt")).ok();
    let since = quota::now().saturating_sub(q.days.clamp(1, 366) * 86400);
    let Ok(mut v) = tokio::task::spawn_blocking(move || quota::spent(since, own, &mine)).await else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "集計できませんでした");
    };
    for s in v.iter_mut().filter(|s| !s.cwd.is_empty()) {
        s.project = store::holding(&app.projects.lock().unwrap(), std::path::Path::new(&s.cwd));
    }
    Json(v).into_response()
}

/// Looked up only while somebody is reading it.
async fn memory(Ax(app): S) -> Response {
    quota::keep_fresh(&app);
    let sessions: std::collections::BTreeMap<_, _> = app.sessions.lock().unwrap().values().filter(|s| s.is_live()).map(|s| (s.id, s.mb())).collect();
    let codex = app.codex.job_mb();
    let window = app.window_memory.mb(app.port);
    Json(serde_json::json!({"core": session::private_mb(std::process::id()), "sessions": sessions, "codex": codex, "window": window, "cpu": app.cpu.percent(), "free": session::free_mb()})).into_response()
}

/// Asks each CLI again. The answers arrive with the rest of the state.
async fn refresh(Ax(app): S, _: Bytes) -> Response {
    tokio::spawn(quota::agy(app.clone()));
    if !codex::program().is_file() {
        // Not here, which is no failure of the other two.
        return StatusCode::NO_CONTENT.into_response();
    }
    let up = codex::ensure(&app).await;
    app.codex.ask("account/rateLimits/read", serde_json::Value::Null);
    done(up.map(|_| ()))
}

async fn push_key(Ax(app): S) -> String {
    app.push.public()
}

async fn push_add(Ax(app): S, Json(d): Json<push::Device>) -> Response {
    done(app.push.add(d))
}

/// A body left unread makes Windows reset the connection under the answer.
async fn push_test(Ax(app): S, _: Bytes) -> Response {
    if app.push.devices().is_empty() && !crate::tray::running() {
        return err(StatusCode::CONFLICT, "通知を受け取る端末がありません");
    }
    let wrong = store::announce(&app, 0, "通知のテスト", "Utatane から届きました").await;
    done(if wrong.is_empty() { Ok(()) } else { Err(wrong.join(" / ")) })
}

#[derive(Deserialize)]
pub struct New {
    pub kind: Kind,
    pub project: Option<u32>,
    pub cwd: Option<PathBuf>,
    /// To go on with an old conversation.
    pub conversation: Option<String>,
    #[serde(default)]
    pub title: String,
    /// Although another program seems to have it open.
    #[serde(default)]
    pub anyway: bool,
    /// Although another agy is at work.
    #[serde(default)]
    pub beside: bool,
    /// Set aside for it before.
    #[serde(skip)]
    pub id: Option<u32>,
    /// Its first message starts it, once no other agy is at work.
    #[serde(skip)]
    pub later: bool,
}

/// agy has been seen to take over what another one is doing when it starts.
fn one_agy(app: &App, id: Option<u32>, beside: bool) -> Option<Response> {
    (!beside && crate::agy::at_work(app, id)).then(|| err(StatusCode::LOCKED, "ほかのAntigravityが作業中です"))
}

async fn create(Ax(app): S, Json(n): Json<New>) -> Response {
    if let Some(r) = one_agy(&app, None, n.beside).filter(|_| n.kind == Kind::Agy) {
        return r;
    }
    match open(&app, n).await {
        Ok(i) => Json(i).into_response(),
        Err((c, m)) => err(c, m),
    }
}

pub async fn open(app: &Arc<App>, n: New) -> Result<Info, (StatusCode, String)> {
    let broken = |m: String| (StatusCode::INTERNAL_SERVER_ERROR, m);
    let root = n.project.and_then(|id| app.projects.lock().unwrap().iter().find(|p| p.id == id).map(|p| p.root.clone()));
    let there = |c: &PathBuf| c.is_absolute() && c.is_dir();
    let gone = n.conversation.is_some() && !n.cwd.as_ref().is_none_or(there);
    if gone && n.kind == Kind::Claude {
        // It looks for a conversation only under the folder it was held in.
        return Err((StatusCode::GONE, "元のフォルダがないため再開できません。会話は読めます".into()));
    }
    let cwd = n.cwd.filter(|_| !gone).or(root).filter(there).ok_or((StatusCode::BAD_REQUEST, "フォルダが見つかりません".to_string()))?;
    if let Some(c) = &n.conversation {
        if !talk::exists(n.kind, c) {
            return Err((StatusCode::NOT_FOUND, "会話が見つかりません".into()));
        }
        // Two processes writing one conversation would tangle it.
        if let Some(s) = app.sessions.lock().unwrap().values().find(|s| s.is(c)) {
            return Ok(s.info());
        }
        let closed = app.closed.lock().unwrap().iter().find(|p| p.id == *c).map(|p| p.at);
        if !n.anyway && talk::elsewhere(n.kind, c, closed) {
            return Err((StatusCode::CONFLICT, "別の画面で開いたままのようです".into()));
        }
    }
    if let Some(c) = n.conversation.clone() {
        let kind = n.kind;
        let ready = move || match kind {
            Kind::Agy => talk::adopt(&c).map_err(|e| format!("会話を写せませんでした: {e}")),
            Kind::Codex if talk::is_shelved(&c) => codex::unshelve(&c),
            _ => Ok(()),
        };
        tokio::task::spawn_blocking(ready).await.map_err(|e| broken(e.to_string()))?.map_err(broken)?;
    }
    let known = n.conversation.clone();
    let project = n.project.unwrap_or_else(|| app.project_for(&cwd));
    let id = n.id.unwrap_or_else(|| app.fresh_id());
    let address = codex_address(app, n.kind).await.map_err(broken)?;
    let naming = match n.kind {
        Kind::Codex => Some(app.codex.naming.clone().lock_owned().await),
        _ => None,
    };
    let (ring, home) = (app.ring, app.home.clone());
    let start = move || {
        let s = Session::start(id, project, n.kind, cwd, n.conversation.map(|c| (c, n.title)), ring, home, address, n.later)?;
        s.answered_before();
        Ok::<_, String>(s)
    };
    let s = tokio::task::spawn_blocking(start).await.map_err(|e| broken(e.to_string()))?.map_err(broken)?;
    if let Some(c) = known {
        let mut m = app.marks.lock().unwrap();
        m.archived.remove(&c);
        m.listed.remove(&c);
        s.name(m.names.get(&c).cloned());
    }
    let i = s.info();
    app.sessions.lock().unwrap().insert(id, s.clone());
    app.home.touch();
    if let Some(held) = naming {
        tokio::spawn(async move {
            for _ in 0..200 {
                if s.conversation().is_some() || !s.is_live() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            drop(held);
        });
    }
    Ok(i)
}

async fn codex_address(app: &Arc<App>, kind: Kind) -> session::Res<Option<codex::Address>> {
    Ok(if kind == Kind::Codex { Some(codex::ensure(app).await?) } else { None })
}

async fn event(Ax(app): S, h: HeaderMap, Json(m): Json<serde_json::Value>) -> Response {
    let text = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("");
    let s = text("x-utatane-session").parse().ok().and_then(|i: u32| app.sessions.lock().unwrap().get(&i).cloned());
    match s.filter(|s| same(text("authorization").strip_prefix("Bearer ").unwrap_or(""), &s.key)) {
        Some(s) if m["hookEventName"] == "Status" => {
            if s.kind == Kind::Claude {
                quota::claude(&app, &m);
            }
        }
        Some(s) => {
            s.event(&m);
            // One of a subagent is no pause of the conversation itself.
            if m["hook_event_name"] == "PostToolBatch" && m["agent_id"].is_null() {
                crate::queue::at_pause(&app, &s).await;
            }
        }
        None => return err(StatusCode::UNAUTHORIZED, "bad key"),
    }
    Json(serde_json::json!({})).into_response()
}

async fn act(Ax(app): S, Path((id, what)): Path<(u32, String)>, b: Bytes) -> Response {
    let Some(s) = app.sessions.lock().unwrap().get(&id).cloned() else {
        return err(StatusCode::NOT_FOUND, "no such session");
    };
    let beside = serde_json::from_slice::<serde_json::Value>(&b).is_ok_and(|b| b["beside"] == true);
    if let Some(r) = one_agy(&app, Some(id), beside).filter(|_| what == "wake" && s.kind == Kind::Agy && !s.is_live()) {
        return r;
    }
    let address = match codex_address(&app, if what == "wake" { s.kind } else { Kind::Shell }).await {
        Ok(a) => a,
        Err(m) => return err(StatusCode::INTERNAL_SERVER_ERROR, m),
    };
    let done = tokio::task::spawn_blocking(move || match what.as_str() {
        "sleep" => s.sleep(),
        "wake" => s.wake(address),
        "close" => {
            app.end(id);
            Ok(())
        }
        "archive" => {
            let c = s.conversation().ok_or("まだ会話がありません")?;
            // Before it closes, for the page then reads the list again.
            app.marks.lock().unwrap().archive(&c, true);
            app.end(id);
            Ok(())
        }
        _ => Err("unknown action".into()),
    });
    match done.await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(m)) => err(StatusCode::CONFLICT, m),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn mcp_post(Ax(app): S, Path(name): Path<String>, h: HeaderMap, Json(m): Json<serde_json::Value>) -> Response {
    if name == "utatane" {
        // A notification is due no answer.
        return if m["id"].is_null() { StatusCode::ACCEPTED.into_response() } else { Json(tools::post(&app, &h, m).await).into_response() };
    }
    app.door.post(&name, m).await
}

async fn attach(Ax(app): S, Path(id): Path<u32>, up: WebSocketUpgrade) -> Response {
    let Some(s) = app.sessions.lock().unwrap().get(&id).cloned() else {
        return err(StatusCode::NOT_FOUND, "no such session");
    };
    up.read_buffer_size(4096)
        .write_buffer_size(4096)
        .max_message_size(1 << 20)
        .on_upgrade(move |w| async move {
            terminal(s.clone(), w).await;
            s.unwatched();
        })
}

/// Text frames are control, binary frames are terminal bytes. `reset` precedes a
/// snapshot, during which the page must not answer terminal queries again.
async fn terminal(s: Arc<Session>, mut w: WebSocket) {
    let mut moved = s.moved.subscribe();
    let mut pos = None;
    loop {
        moved.borrow_and_update();
        loop {
            let r = s.ring.lock().unwrap().read(pos, CHUNK);
            let sent = match r {
                Read::Next(b, _) if b.is_empty() => break,
                Read::Next(b, p) => {
                    pos = Some(p);
                    w.send(Message::Binary(b.into())).await
                }
                Read::Reset(b, p) => {
                    pos = Some(p);
                    if w.send(Message::Text("reset".into())).await.is_err() {
                        return;
                    }
                    w.send(Message::Binary(b.into())).await
                }
            };
            if sent.is_err() {
                return;
            }
        }
        tokio::select! {
            m = moved.changed() => if m.is_err() { return },
            m = w.recv() => match m {
                Some(Ok(Message::Binary(b))) => if s.write(b.to_vec()).is_err() { return },
                Some(Ok(Message::Text(t))) if t.as_str() == "here" => s.attend(),
                Some(Ok(Message::Text(t))) => {
                    if let Ok([c, r]) = serde_json::from_str::<[u16; 2]>(&t) {
                        s.resize(c, r);
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

pub fn router(app: Arc<App>) -> Router {
    macro_rules! file {
        ($kind:literal, $name:literal, $body:expr, $cache:literal, $gzip:literal) => {
            get(|h: HeaderMap| async move {
                asset(&h, $kind, $cache, include_str!(concat!(env!("OUT_DIR"), "/", $name, ".etag")), $body, $gzip)
            })
        };
        (page $kind:literal, $name:literal) => {
            file!($kind, $name, include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".gz")), "no-cache", true)
        };
        (gz $kind:literal, $name:literal) => {
            file!($kind, $name, include_bytes!(concat!("../assets/", $name)), "private, max-age=86400", true)
        };
        (icon $name:literal) => {
            file!("image/png", $name, include_bytes!(concat!("../assets/", $name)), "no-cache", false)
        };
    }
    Router::new()
        .route("/", file!(page "text/html; charset=utf-8", "index.html"))
        .route("/app.js", file!(page "text/javascript", "app.js"))
        .route("/xterm.mjs", file!(gz "text/javascript", "xterm.mjs.gz"))
        .route("/fit.mjs", file!(gz "text/javascript", "fit.mjs.gz"))
        .route("/xterm.css", file!(gz "text/css", "xterm.css.gz"))
        .route("/panel.js", file!(page "text/javascript", "panel.js"))
        .route("/keys.js", file!(page "text/javascript", "keys.js"))
        .route("/sw.js", file!(page "text/javascript", "sw.js"))
        .route("/manifest.json", file!(page "application/manifest+json", "manifest.json"))
        .route("/icon-180.png", file!(icon "icon-180.png"))
        .route("/icon-192.png", file!(icon "icon-192.png"))
        .route("/icon-tab.png", file!(icon "icon-tab.png"))
        .route("/icon-512.png", file!(icon "icon-512.png"))
        .route("/live", get(live))
        .route("/api/do", post(command))
        .route("/api/dirs", get(dirs))
        .route("/api/talk", get(conversation))
        .route("/api/history", get(history))
        .route("/api/spend", get(spend))
        .route("/api/git", get(view::changes))
        .route("/api/file", get(view::file))
        .route("/api/note/{id}", get(view::note_get).post(view::note_put))
        .route("/api/options", get(view::options_get).post(view::options_put))
        .route("/api/picture", post(view::picture).layer(axum::extract::DefaultBodyLimit::max(20 << 20)))
        .route("/api/quota", post(refresh))
        .route("/api/memory", get(memory))
        .route("/api/push", get(push_key).post(push_add))
        .route("/api/push/test", post(push_test))
        .route("/api/s", get(list).post(create))
        .route("/api/s/{id}/{what}", post(act))
        .route("/api/s/{id}/ask/{n}", get(question))
        .route("/ws/{id}", get(attach))
        .route("/mcp/{name}", post(mcp_post))
        .route("/event", post(event))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}
