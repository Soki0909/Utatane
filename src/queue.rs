//! Messages waiting to be sent to an agent: at once, at a time, or once a limit
//! lifts. Each goes only to an agent that is at rest, and counts as sent only when the
//! agent is seen to start on it. agy takes them in its own way, in `agy.rs`.
use crate::quota;
use crate::session::{Doing, Kind, Session, State};
use crate::store::{self, App};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Queued {
    pub n: u32,
    pub session: u32,
    pub text: String,
    /// Not before this, in seconds since 1970.
    #[serde(default)]
    pub at: Option<u64>,
    /// Which session sent it, if the user did not.
    #[serde(default)]
    pub by: Option<String>,
    /// Why it was given up. It stays until the user decides.
    #[serde(default)]
    pub failed: Option<String>,
    /// Being typed, so too late to take back.
    #[serde(skip)]
    pub sending: bool,
}

pub fn add(app: &App, session: u32, text: &str, at: Option<u64>, by: Option<String>) -> Result<u32, String> {
    let s = app.session(session).ok_or("セッションが見つかりません")?;
    if s.kind == Kind::Shell {
        return Err("シェルには送れません".into());
    }
    let text = text.trim();
    if text.is_empty() || text.len() > 64 << 10 {
        return Err("文が空か、長すぎます".into());
    }
    if at.is_some_and(|t| t < quota::now() || t > quota::now() + 60 * 86400) {
        return Err("時刻が過去か、先すぎます".into());
    }
    let n = app.fresh_id();
    let mut q = app.queue.lock().unwrap();
    if q.len() >= 200 {
        return Err("待っている文が多すぎます".into());
    }
    forget_refusal(&q, &s);
    q.push(Queued { n, session, text: text.into(), at, by, failed: None, sending: false });
    drop(q);
    app.home.touch();
    Ok(n)
}

/// A no fails what waits then, and not what the user sends after it.
fn forget_refusal(q: &[Queued], s: &Session) {
    if !q.iter().any(|q| q.session == s.id && q.failed.is_none()) {
        s.take_refusal();
    }
}

pub fn retry(app: &App, n: u32) {
    let mut all = app.queue.lock().unwrap();
    if let Some(i) = all.iter().position(|q| q.n == n) {
        if let Some(s) = app.session(all[i].session) {
            forget_refusal(&all, &s);
        }
        (all[i].failed, all[i].at) = (None, None);
    }
    drop(all);
    app.home.touch();
}

/// For the user, who goes on to edit it: what was sent must not come back as a draft.
pub fn take_back(app: &App, n: u32) -> Result<(), String> {
    let mut all = app.queue.lock().unwrap();
    let i = all.iter().position(|q| q.n == n && !q.sending).ok_or("もう送信されています")?;
    all.remove(i);
    Ok(())
}

pub fn remove(app: &App, n: u32) {
    app.queue.lock().unwrap().retain(|q| q.n != n);
    app.home.touch();
}

/// Tries the first message of every session. One session never waits for another.
pub async fn work(app: Arc<App>) {
    let busy: Arc<std::sync::Mutex<std::collections::HashSet<u32>>> = Default::default();
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let all: Vec<_> = app.sessions.lock().unwrap().values().cloned().collect();
        all.iter().for_each(|s| s.look_for_question());
        let now = quota::now();
        let mut first: Vec<Queued> = vec![];
        for q in app.queue.lock().unwrap().iter().filter(|q| q.failed.is_none() && q.at.is_none_or(|t| t <= now)) {
            if !first.iter().any(|f| f.session == q.session) {
                first.push(q.clone());
            }
        }
        for q in first {
            let Some(s) = app.session(q.session) else {
                remove(&app, q.n);
                continue;
            };
            if quota::blocked_until(&app, s.kind).is_some() || !busy.lock().unwrap().insert(s.id) {
                continue;
            }
            let (app, busy) = (app.clone(), busy.clone());
            tokio::spawn(async move {
                let r = send(&app, &s, &q).await;
                if let Some(q) = app.queue.lock().unwrap().iter_mut().find(|x| x.n == q.n) {
                    q.sending = false;
                }
                match r {
                    Ok(true) => remove(&app, q.n),
                    Ok(false) => {}
                    Err(e) => {
                        crate::log(&format!("queue: {e}"));
                        if let Some(q) = app.queue.lock().unwrap().iter_mut().find(|x| x.n == q.n) {
                            q.failed = Some(e.clone());
                        }
                        app.home.touch();
                        store::announce(&app, s.id, "送れませんでした", &e).await;
                    }
                }
                busy.lock().unwrap().remove(&s.id);
            });
        }
    }
}

/// `false`: not now, try again later.
async fn send(app: &Arc<App>, s: &Arc<Session>, q: &Queued) -> Result<bool, String> {
    if s.take_refusal() {
        let why = "起動の途中で終了しました";
        // Else the next one would start it again, and bring the same question back.
        for x in app.queue.lock().unwrap().iter_mut().filter(|x| x.session == s.id && x.n != q.n && x.failed.is_none()) {
            x.failed = Some(why.into());
        }
        return Err(why.into());
    }
    if s.kind == Kind::Agy {
        return crate::agy::send(app, s, q).await;
    }
    // A CLI stopped by a limit may be showing a menu, where typed text would choose
    // something. Starting it again brings a clean prompt.
    if q.at.is_some() && s.is_live() && s.sleep().is_err() {
        return Ok(false);
    }
    if !s.is_live() {
        for _ in 0..50 {
            if s.stopped() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let address = if s.kind == Kind::Codex { Some(crate::codex::ensure(app).await?) } else { None };
        let me = s.clone();
        tokio::task::spawn_blocking(move || me.wake(address)).await.map_err(|e| e.to_string())??;
    }
    // Quiet for a moment, and long enough since the start to be reading its input.
    let settled = || s.settled(3);
    for _ in 0..120 {
        if settled() || !s.is_live() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // It asks something first. The message waits, and goes once the user has answered.
    if s.is_live() && !s.is_ready() {
        return Ok(false);
    }
    if s.kind == Kind::Claude && s.asks_how_to_resume() && s.turns() == 0 {
        return Err("再開の方法を尋ねられています。端末で選んでから、もう一度送ってください".into());
    }
    if !settled() {
        // Restarted once already; from here on it is a message like any other.
        if let Some(x) = app.queue.lock().unwrap().iter_mut().find(|x| x.n == q.n) {
            x.at = None;
        }
        return Ok(false);
    }
    let turns = s.turns();
    // The user may have cancelled it meanwhile.
    match app.queue.lock().unwrap().iter_mut().find(|x| x.n == q.n) {
        Some(x) => x.sending = true,
        None => return Ok(true),
    }
    // A CLI may drop what is typed while it is still starting, hence the second try.
    for paste in [true, false, true] {
        if paste {
            s.put(format!("\x1b[200~{}\x1b[201~", q.text.replace('\x1b', "")).into_bytes())?;
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        s.put(b"\r".to_vec())?;
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if s.turns() != turns {
                return Ok(true);
            }
            let i = s.info();
            if i.doing == Doing::Waiting || i.state != State::Live {
                return Err("送る途中で別の画面が出ました".into());
            }
        }
    }
    Err("エージェントが受け取りませんでした。端末を確かめてください".into())
}
