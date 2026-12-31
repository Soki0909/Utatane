//! utatane: ConPTY sessions, HTTP, WebSocket and the client page in one process.
//! It listens on loopback only; a phone reaches it through Tailscale Serve.
// No console window. Output still reaches a caller that redirects it.
#![windows_subsystem = "windows"]
#[cfg(not(windows))]
compile_error!("utatane is a Windows program: process-tree ownership uses Job Objects");

mod agy;
mod awake;
mod ci;
mod codex;
mod https;
mod keep;
mod mcp;
mod osc;
mod push;
mod queue;
mod quota;
mod repeat;
mod ring;
mod session;
mod sqlite;
mod store;
mod talk;
mod tools;
mod tray;
mod view;
mod web;
mod window_class;
mod window_memory;

use session::{hex, random, Home};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

static LOG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// For what went wrong, never for what was said. Starts over at 256 KB.
pub fn log(m: &str) {
    use std::io::Write as _;
    eprintln!("{m}");
    let Some(f) = LOG.get() else { return };
    if std::fs::metadata(f).is_ok_and(|m| m.len() > 256 << 10) {
        let _ = std::fs::rename(f, f.with_extension("old.txt"));
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let _ = writeln!(o, "{t} {m}");
    }
}

/// `utatane event NAME`: hands one agy hook to the core. It must answer the CLI
/// whatever happens, so failures are silent.
fn forward(name: &str) {
    use std::io::{Read as _, Write as _};
    if name != "Status" {
        println!("{{}}");
    }
    let mut b = String::new();
    let _ = std::io::stdin().read_to_string(&mut b);
    let var = |k| std::env::var(k).unwrap_or_default();
    let (url, Ok(mut m)) = (var("UTATANE_URL"), serde_json::from_str::<serde_json::Value>(b.trim_start_matches('\u{feff}'))) else { return };
    m["hookEventName"] = name.into();
    if name == "Status" {
        println!("{}", status(&m));
    }
    let (at, b) = (url.trim_start_matches("http://"), m.to_string());
    if let Ok(mut c) = std::net::TcpStream::connect(at) {
        let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = write!(c, "POST /event HTTP/1.1\r\nHost: {at}\r\nX-Utatane-Session: {}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", var("UTATANE_SESSION"), var("UTATANE_KEY"), b.len());
        let _ = c.read(&mut [0; 64]);
    }
}

/// The line Claude shows under its prompt.
fn status(m: &serde_json::Value) -> String {
    let mut v = vec![m["model"]["display_name"].as_str().unwrap_or("Claude").to_string()];
    if let Some(p) = m["context_window"]["used_percentage"].as_f64() {
        v.push(format!("文脈 {p:.0}%"));
    }
    for (k, n) in [("five_hour", "5時間"), ("seven_day", "週")] {
        if let Some(u) = m["rate_limits"][k]["used_percentage"].as_f64() {
            v.push(format!("{n} 残り{:.0}%", (100.0 - u).max(0.0)));
        }
    }
    v.join(" · ")
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("event") {
        return forward(&std::env::args().nth(2).unwrap_or_default());
    }
    let (mut port, mut ring_kb, mut extra) = (18800u16, 1024usize, vec![]);
    let mut quiet = false;
    let (mut idle_s, mut low_mb) = (10 * 60, 1500);
    let mut keep = true;
    let mut data = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("utatane");
    let mut a = std::env::args().skip(1);
    while let Some(k) = a.next() {
        let v = a.next().unwrap_or_default();
        match k.as_str() {
            "--port" => port = v.parse().expect("--port"),
            "--ring-kb" => ring_kb = v.parse().expect("--ring-kb"),
            "--allow-host" => extra.push(v),
            "--idle-s" => idle_s = v.parse().expect("--idle-s"),
            // For tests: no icon and no notifications on this PC.
            "--tray" => quiet = v == "0",
            "--low-mb" => low_mb = v.parse().expect("--low-mb"),
            "--data" => (data, keep) = (v.into(), false),
            _ => panic!("usage: utatane [--port N] [--ring-kb N] [--allow-host name.ts.net] [--data folder] [--idle-s N, 0 = never] [--low-mb N, 0 = never]"),
        }
    }
    let mut hosts = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    hosts.extend(extra);
    let door = mcp::Door::open(&data);
    let mcp_token = std::env::var("UTATANE_MCP_TOKEN").ok().filter(|t| t.len() >= 32).unwrap_or_else(|| hex(&random::<24>()));
    let (events, happened) = tokio::sync::mpsc::unbounded_channel();
    let push = push::Push::open(data.join("push.json")).expect("push");
    let home = Home { url: format!("http://127.0.0.1:{port}"), data: data.clone(), mcp_token: mcp_token.clone(), servers: door.names().cloned().collect(), changed: tokio::sync::watch::channel(0).0, events, options: Default::default(), trusted: Default::default() };
    std::fs::create_dir_all(&data).expect("data folder");
    LOG.set(data.join("log.txt")).ok();
    std::panic::set_hook(Box::new(|p| log(&format!("panic: {p}"))));
    // Kept, so a phone stays signed in over a restart.
    let file = data.join("token");
    let token = std::fs::read_to_string(&file).ok().filter(|t| t.len() == 48).unwrap_or_else(|| {
        let t = hex(&random::<24>());
        store::replace(&file, t.as_bytes()).expect("token");
        t
    });
    let (home, ring) = (Arc::new(home), ring_kb.clamp(64, 65536) * 1024);
    *home.options.lock().unwrap() = match std::fs::read(data.join("settings.json")) {
        Ok(b) => serde_json::from_slice(&b).expect("settings.json is damaged"),
        Err(_) => Default::default(),
    };
    home.prepare().expect("data folder");
    let kept = store::load(&data);
    *home.trusted.lock().unwrap() = kept.trusted;
    let sessions = kept.sessions.into_iter().map(|v| (v.id, session::Session::asleep(v, ring, home.clone()))).collect::<std::collections::BTreeMap<_, _>>();
    let l = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.expect("port in use");
    let app = Arc::new(store::App {
        sessions: sessions.into(),
        projects: kept.projects.into(),
        next: kept.next.into(),
        closed: kept.closed.into(),
        marks: kept.marks.into(),
        queue: kept.queue.into(),
        gone: kept.gone.into(),
        sending: Default::default(),
        quota: kept.quota.into(),
        ci: Default::default(),
        asking_agy: Default::default(),
        wants_agy: Default::default(),
        desk: tools::Desk::new(kept.shares, kept.hired, kept.wishes),
        low_mb,
        asked: Default::default(),
        cpu: Default::default(),
        window_memory: Default::default(),
        awake: Default::default(),
        tailnet: Default::default(),
        push: Arc::new(push),
        token,
        hosts,
        port,
        ring,
        door,
        mcp_token,
        data,
        home,
        codex: Default::default(),
    });
    // A core started for a test has no business with the user's conversations.
    if keep {
        let to = app.data.join("conversations");
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(3600));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                let to = to.clone();
                if let Ok((new, bad)) = tokio::task::spawn_blocking(move || keep::all(&talk::sources(), &to)).await {
                    if new + bad > 0 {
                        log(&format!("conversations: {new} more files kept, {bad} failed"));
                    }
                }
            }
        });
    }
    tokio::spawn(store::save(app.clone()));
    let old = app.clone();
    tokio::task::spawn_blocking(move || {
        let all: Vec<_> = old.sessions.lock().unwrap().values().cloned().collect();
        all.iter().for_each(|s| s.answered_before());
        old.home.touch();
    });
    let after = if idle_s > 0 { Duration::from_secs(idle_s) } else { Duration::MAX };
    tokio::spawn(store::notify(app.clone(), happened));
    tokio::spawn(tools::tidy(app.clone()));
    tokio::spawn(queue::work(app.clone()));
    tokio::spawn(codex::update(app.clone()));
    tokio::spawn(store::hibernate(app.clone(), after, low_mb));
    if !quiet {
        tray::start(app.data.clone(), port);
    }
    log(&format!("started on {port}"));
    println!("http://127.0.0.1:{port}/?t={}", app.token);
    axum::serve(l, web::router(app)).await.expect("server");
}
