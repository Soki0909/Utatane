//! Messages waiting to be sent to an agent: once it is at rest, now, at a time, or once
//! a limit lifts. Each counts as sent only when the agent is seen to take it. One to be
//! sent now is also handed to an agent at work, which reads it between two steps and is
//! not stopped. How differs: Claude here, Codex in `codex.rs`, agy in `agy.rs`.
use crate::{quota, repeat};
use crate::session::{Doing, Kind, Session, State};
use crate::store::{self, App};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<repeat::Repeat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_of: Option<u32>,
    #[serde(default)]
    pub ci_checked: u64,
    #[serde(default)]
    pub ci_errors: u8,
    /// How many checks there were, all ended, at the last look.
    #[serde(default)]
    pub ci_seen: u32,
    /// Without waiting for the end of the work, where the CLI can take it.
    #[serde(default)]
    pub now: bool,
    /// Which session sent it, if the user did not.
    #[serde(default)]
    pub by: Option<String>,
    /// That session's id, for it may take back its own. 0 is Utatane itself.
    #[serde(default)]
    pub from: Option<u32>,
    /// An Utatane notice about a startup question was queued for the sender.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    startup_reported: bool,
    /// Why it was given up. It stays until the user decides.
    #[serde(default)]
    pub failed: Option<String>,
    /// Handed over but not yet seen to be taken, so too late to take back.
    #[serde(skip_deserializing)]
    pub sending: bool,
}

impl Queued {
    fn message(n: u32, session: u32, text: &str, at: Option<u64>, now: bool, by: Option<(u32, String)>) -> Self {
        Self { n, session, text: text.into(), at, ci: None, repeat: None, repeat_of: None, ci_checked: 0, ci_errors: 0, ci_seen: 0, now: now && at.is_none(), from: by.as_ref().map(|b| b.0), by: by.map(|b| b.1), startup_reported: false, failed: None, sending: false }
    }

    /// May go to an agent at work. Claude holds commands until the end of a turn.
    pub fn may_cut_in(&self) -> bool {
        self.now && !self.text.starts_with(['/', '!'])
    }
}

/// One taken out of the line that can be put back.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Gone {
    #[serde(flatten)]
    pub was: Queued,
    /// The agent that did it, if the user did not.
    pub who: Option<String>,
    pub when: u64,
}

/// How long the user may think again about their own.
const REGRET: u64 = 600;
pub const CAPACITY: usize = 200;
const INPUT_CHANGED: &str = "送る途中で別の操作か確認がありました。入力欄に文が残っていれば、消してからもう一度送ってください";

pub fn add(app: &App, session: u32, text: &str, at: Option<u64>, now: bool, by: Option<(u32, String)>) -> Result<u32, String> {
    add_with(app, session, text, at, now, by, |_| {})
}

pub fn add_with(app: &App, session: u32, text: &str, at: Option<u64>, now: bool, by: Option<(u32, String)>, configure: impl FnOnce(&mut Queued)) -> Result<u32, String> {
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
    if q.len() >= CAPACITY {
        return Err("待っている文が多すぎます".into());
    }
    forget_refusal(&q, &s);
    let mut message = Queued::message(n, session, text, at, now, by);
    configure(&mut message);
    q.push(message);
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
        let q = &mut all[i];
        if q.repeat.is_some() {
            if let Err(e) = repeat::restore(q, quota::now()) {
                q.failed = Some(e);
            } else {
                q.repeat.as_mut().unwrap().failures = 0;
                q.failed = None;
            }
        } else {
            (q.failed, q.at) = (None, None);
        }
    }
    drop(all);
    app.home.touch();
}

/// The user would rather not wait for the time, or for the end of the work.
pub fn hurry(app: &App, n: u32) -> Result<(), String> {
    let mut all = app.queue.lock().unwrap();
    let q = all.iter_mut().find(|q| q.n == n && !q.sending).ok_or("もう送信されています")?;
    if q.ci.is_some() || q.repeat.is_some() { return Err("この予約はすぐに送れません".into()); }
    (q.now, q.at) = (true, None);
    Ok(())
}

/// The CLI cannot take it at work after all, so it waits for the end like any other.
pub fn no_hurry(app: &App, n: u32) {
    if let Some(q) = app.queue.lock().unwrap().iter_mut().find(|q| q.n == n) {
        q.now = false;
    }
    app.home.touch();
}

/// Marks it as on its way. `false`: the user has taken it back.
pub fn begin(app: &App, n: u32) -> bool {
    let there = app.queue.lock().unwrap().iter_mut().find(|q| q.n == n).map(|q| q.sending = true).is_some();
    app.home.touch();
    there
}

/// For the user, who goes on to edit it: what was sent must not come back as a draft.
pub fn take_back(app: &App, n: u32) -> Result<(), String> {
    let mut all = app.queue.lock().unwrap();
    let i = all.iter().position(|q| q.n == n && !q.sending).ok_or("もう送信されています")?;
    let q = all.remove(i);
    cancel_delivery(&mut all, &q);
    Ok(())
}

fn cancel_delivery(all: &mut Vec<Queued>, q: &Queued) {
    if q.repeat.is_some() {
        all.retain(|child| child.repeat_of != Some(q.n) || child.sending);
    }
}

/// Out of the line, by the user or by an agent. What is not an agent's own can be put back.
pub fn cancel(app: &App, n: u32, who: Option<(u32, String)>) -> Result<Queued, String> {
    let mut all = app.queue.lock().unwrap();
    let i = all.iter().position(|q| q.n == n).ok_or("その予約はもうありません")?;
    if all[i].sending {
        return Err("もう渡し始めたので、取り消せません".into());
    }
    let q = all.remove(i);
    cancel_delivery(&mut all, &q);
    if who.is_none() || who.as_ref().map(|w| w.0) != q.from {
        let mut gone = app.gone.lock().unwrap();
        gone.push(Gone { was: q.clone(), who: who.map(|w| w.1), when: quota::now() });
        if gone.len() > 50 {
            // The user's own first, for they know of those.
            let i = gone.iter().position(|g| g.who.is_none()).unwrap_or(0);
            gone.remove(i);
        }
    }
    drop(all);
    app.home.touch();
    Ok(q)
}

/// Back as it was, under its old number, so that it can only be there once.
pub fn restore(app: &App, n: u32) -> Result<(), String> {
    let mut all = app.queue.lock().unwrap();
    let mut gone = app.gone.lock().unwrap();
    let i = gone.iter().position(|g| g.was.n == n).ok_or("もう元に戻せません")?;
    let s = app.session(gone[i].was.session).ok_or("セッションが見つかりません")?;
    if all.len() >= CAPACITY {
        return Err("待っている文が多すぎます".into());
    }
    let mut q = gone[i].was.clone();
    if let Some(parent) = q.repeat_of {
        if !all.iter().any(|x| x.n == parent) || all.iter().any(|x| x.repeat_of == Some(parent)) {
            return Err("繰り返しのこの回は元に戻せません".into());
        }
    }
    repeat::restore(&mut q, quota::now())?;
    forget_refusal(&all, &s);
    gone.remove(i);
    all.push(q);
    all.sort_by_key(|q| q.n);
    Ok(())
}

pub fn remove(app: &App, n: u32) {
    app.queue.lock().unwrap().retain(|q| q.n != n);
    app.home.touch();
}

/// Settles what became of a message: gone, waiting on, or given up.
async fn over(app: &Arc<App>, s: &Session, n: u32, r: Result<bool, String>) {
    {
        let mut all = app.queue.lock().unwrap();
        if let Some(i) = all.iter().position(|x| x.n == n) {
            if matches!(r, Ok(true)) {
                let done = all.remove(i);
                if let Some(parent) = done.repeat_of {
                    if let Some(r) = all.iter_mut().find(|q| q.n == parent).and_then(|q| q.repeat.as_mut()) {
                        r.failures = 0;
                    }
                }
            } else {
                all[i].sending = false;
                all[i].failed = r.as_ref().err().cloned();
            }
        }
    }
    match r {
        Ok(true) => app.home.touch(),
        Ok(false) => {}
        Err(e) => {
            crate::log(&format!("queue: {e}"));
            app.home.touch();
            store::announce(app, s.id, "送れませんでした", &e).await;
        }
    }
}

/// Claude is between two steps: the tools have run, and it goes on only once we return.
/// So no question of theirs can come up while we type, and it reads the message at once.
pub async fn at_pause(app: &Arc<App>, s: &Arc<Session>) {
    let next = app.queue.lock().unwrap().iter().find(|q| q.session == s.id && q.may_cut_in() && q.failed.is_none() && !q.sending).cloned();
    let Some(q) = next.filter(|_| quota::blocked_until(app, s.kind).is_none()) else { return };
    if !app.sending.lock().unwrap().insert(s.id) {
        return;
    }
    // On its own, for Claude may stop waiting for us.
    let (app, s) = (app.clone(), s.clone());
    let done = tokio::spawn(async move {
        let r = cut_in(&app, &s, &q).await;
        over(&app, &s, q.n, r).await;
        app.sending.lock().unwrap().remove(&s.id);
    });
    let _ = done.await;
}

async fn cut_in(app: &App, s: &Session, q: &Queued) -> Result<bool, String> {
    if !s.can_cut_in() || !begin(app, q.n) {
        return Ok(false);
    }
    let heard = s.prompts();
    if !s.put_at_work(pasted(&q.text))? {
        return Ok(false);
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    // Enter would answer a question that came up meanwhile.
    if !s.put_at_work(b"\r".to_vec())? {
        s.left_unsent(&q.text);
        return Err(INPUT_CHANGED.into());
    }
    // The hook gives us 5 seconds in all.
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if s.prompts() != heard {
            return Ok(true);
        }
    }
    // Typed again it might arrive twice.
    s.left_unsent(&q.text);
    Err("届いたか確かめられません。端末を確かめてください".into())
}

/// Another is to go now, or this one after all, since the user said so.
fn overtaken(app: &App, q: &Queued) -> bool {
    !q.now && app.queue.lock().unwrap().iter().any(|x| x.session == q.session && x.now && x.failed.is_none())
}

fn pasted(text: &str) -> Vec<u8> {
    format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes()
}

/// Tries the first message of every session. One session never waits for another.
pub async fn work(app: Arc<App>) {
    let mut checking: Option<tokio::task::JoinHandle<()>> = None;
    let (mut waiting, mut drafts) = (HashSet::new(), HashMap::new());
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let all: Vec<_> = app.sessions.lock().unwrap().values().cloned().collect();
        all.iter().for_each(|s| s.look_for_question());
        if !app.desk.wishes.lock().unwrap().is_empty() {
            tokio::spawn(crate::tools::hire_next(app.clone()));
        }
        let now = quota::now();
        let old = |g: &Gone| g.who.is_none() && g.when + REGRET < now;
        if app.gone.lock().unwrap().iter().any(old) {
            app.gone.lock().unwrap().retain(|g| !old(g));
            app.home.touch();
        }
        let (changed, notices) = repeat::tick(&mut app.queue.lock().unwrap(), now, || app.fresh_id());
        if changed { app.home.touch(); }
        for (session, reason) in notices {
            let app = app.clone();
            tokio::spawn(async move { store::announce(&app, session, "繰り返しの予約", reason).await; });
        }
        let mut first: Vec<Queued> = vec![];
        let mut blocked = vec![];
        let (mut check_due, mut expired) = (false, false);
        for q in app.queue.lock().unwrap().iter_mut().filter(|q| q.failed.is_none()) {
            expired |= crate::ci::expire(q, now);
            if q.ci.is_some() {
                check_due |= crate::ci::due(q, now);
                continue;
            }
            if q.repeat.is_some() { continue; }
            if !q.sending { waiting.insert(q.session); }
            if q.at.is_some_and(|t| t > now) { continue; }
            if !q.startup_reported && !q.sending {
                if let Some(from) = q.from.filter(|&from| from != 0 && from != q.session) {
                    blocked.push((q.n, q.session, from));
                }
            }
            match first.iter_mut().find(|f| f.session == q.session) {
                Some(f) if q.now && !f.now => *f = q.clone(),
                Some(_) => {}
                None => first.push(q.clone()),
            }
        }
        report_startup_waits(&app, blocked);
        if expired { app.home.touch(); }
        if check_due && checking.as_ref().is_none_or(|job| job.is_finished()) {
            checking = Some(tokio::spawn(crate::ci::poll(app.clone())));
        }
        // A draft only matters in the queue while a message waits for this session.
        drafts.retain(|id, _| waiting.contains(id));
        let mut changed = false;
        for id in waiting.drain() {
            if let Some(s) = app.session(id) {
                let draft = s.has_draft();
                changed |= drafts.insert(id, draft) != Some(draft);
            }
        }
        if changed { app.home.touch(); }

        for q in first {
            let Some(s) = app.session(q.session) else {
                remove(&app, q.n);
                continue;
            };
            if quota::blocked_until(&app, s.kind).is_some() || !app.sending.lock().unwrap().insert(s.id) {
                continue;
            }
            let app = app.clone();
            tokio::spawn(async move {
                let r = send(&app, &s, &q).await;
                over(&app, &s, q.n, r).await;
                app.sending.lock().unwrap().remove(&s.id);
            });
        }
    }
}

/// Save each notice and the flag that suppresses duplicates under the same queue lock.
fn report_startup_waits(app: &App, blocked: Vec<(u32, u32, u32)>) {
    let mut changed = false;
    for (n, to, from) in blocked {
        if !app.session(to).is_some_and(|s| s.waiting_at_start()) {
            continue;
        }
        let Some(sender) = app.session(from) else { continue };
        let mut all = app.queue.lock().unwrap();
        if all.len() >= CAPACITY {
            break;
        }
        let Some(q) = all.iter_mut().find(|q| q.n == n && !q.startup_reported && !q.sending && q.failed.is_none()) else { continue };
        q.startup_reported = true;
        let text = format!("[utatane からの知らせ]\n依頼 {} は、セッション #{} の起動時の質問で回答待ちです。利用者が端末で答えるまで配送を待ちます。", n, to);
        forget_refusal(&all, &sender);
        all.push(Queued::message(app.fresh_id(), from, &text, None, false, Some((0, "utatane".into()))));
        changed = true;
    }
    if changed { app.home.touch(); }
}

/// `false`: not now, try again later.
async fn send(app: &Arc<App>, s: &Arc<Session>, q: &Queued) -> Result<bool, String> {
    let why = "起動の途中で終了しました";
    if s.take_refusal() {
        // Else the next one would start it again, and bring the same question back.
        for x in app.queue.lock().unwrap().iter_mut().filter(|x| x.session == s.id && x.n != q.n && x.failed.is_none()) {
            x.failed = Some(why.into());
        }
        return Err(why.into());
    }
    if s.kind == Kind::Agy {
        return crate::agy::send(app, s, q).await;
    }
    if s.is_live() && s.info().doing == Doing::Working && q.may_cut_in() {
        // Claude's goes at its next pause.
        return if s.kind == Kind::Codex { crate::codex::steer(app, s, q).await } else { Ok(false) };
    }
    // A CLI stopped by a limit may be showing a menu, where typed text would choose
    // something. Starting it again brings a clean prompt.
    if !s.prepare_delivery(q.at.is_some(), q.now) {
        return Ok(false);
    }
    let waking = !s.is_live();
    if waking {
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
    let settled = || s.settled_but_for_background(3);
    for _ in 0..120 {
        // At work it may take one sent now at any moment, so do not hold the place.
        if settled() || !s.is_live() || s.info().doing == Doing::Working || overtaken(app, q) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if waking && s.info().state == State::Exited {
        s.take_refusal();
        return Err(why.into());
    }
    // It asks something first. The message waits, and goes once the user has answered.
    if s.is_live() && !s.is_ready() {
        return Ok(false);
    }
    // Some CLI startup events arrive before a resume menu. Check the startup
    // output even then, before sending any input.
    if s.is_live() && s.info().doing == Doing::Unknown && s.asks_how_to_resume() {
        return Err("再開の方法を尋ねられています。端末で選んでから、もう一度送ってください".into());
    }
    if !settled() {
        // A skipped restart keeps the time; a completed restart need not repeat.
        if waking {
            if let Some(x) = app.queue.lock().unwrap().iter_mut().find(|x| x.n == q.n) {
                x.at = None;
            }
        }
        return Ok(false);
    }
    let turns = s.turns();
    // The user may have cancelled it meanwhile.
    if !begin(app, q.n) {
        return Ok(true);
    }
    // A CLI may drop what is typed while it is still starting, hence the second try.
    for (attempt, paste) in [true, false, true].into_iter().enumerate() {
        if paste {
            if !s.put_at_rest(pasted(&q.text))? {
                return if attempt == 0 { Ok(false) } else { Err(INPUT_CHANGED.into()) };
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        if !s.put_at_rest(b"\r".to_vec())? {
            s.left_unsent(&q.text);
            return Err(INPUT_CHANGED.into());
        }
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
