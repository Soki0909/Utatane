//! The state every screen shows, what of it survives a restart, and the few
//! commands that change it.
use crate::session::{Doing, Happened, Home, Info, Kind, Saved, Session, State};
use crate::tools::{Desk, Share, Wish};
use crate::{codex, mcp, queue::{Gone, Queued}, quota::Quota, push::Push, talk::Past};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A folder the user works in. Everything belongs to one.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Project {
    pub id: u32,
    pub name: String,
    pub root: PathBuf,
    #[serde(default)]
    pub hidden: bool,
    /// By the user, and not because a session was opened there. Older lists do not say.
    #[serde(default = "yes")]
    pub added: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Kept {
    pub next: u32,
    pub projects: Vec<Project>,
    pub sessions: Vec<Saved>,
    /// Closed ones, newest last.
    pub closed: Vec<Past>,
    pub queue: Vec<Queued>,
    pub gone: Vec<Gone>,
    pub quota: HashMap<Kind, Quota>,
    pub shares: Vec<Share>,
    pub hired: Vec<u32>,
    pub wishes: Vec<Wish>,
    pub marks: Marks,
    /// Where agy may be started without a screen.
    pub trusted: BTreeSet<PathBuf>,
}

/// What the user did to conversations that are not open. Their files stay as they are.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Marks {
    /// Out of the list, until brought back or opened.
    pub archived: BTreeSet<String>,
    /// In the list although Codex has them in its own archive.
    pub listed: BTreeSet<String>,
    pub names: BTreeMap<String, String>,
    /// In another Project than the one of its folder.
    pub placed: BTreeMap<String, u32>,
}

impl Marks {
    pub fn archive(&mut self, conversation: &str, archived: bool) {
        let (to, from) = if archived { (&mut self.archived, &mut self.listed) } else { (&mut self.listed, &mut self.archived) };
        from.remove(conversation);
        to.insert(conversation.into());
    }

    /// `shelved` are those in Codex's archive.
    pub fn is_archived(&self, conversation: &str, shelved: &std::collections::HashSet<String>) -> bool {
        self.archived.contains(conversation) || shelved.contains(conversation) && !self.listed.contains(conversation)
    }

    pub fn project(&self, all: &[Project], conversation: &str, dir: &Path) -> Option<u32> {
        self.placed.get(conversation).copied().filter(|id| all.iter().any(|p| p.id == *id)).or_else(|| holding(all, dir))
    }
}

/// The Project holding this folder: the innermost.
pub fn holding(all: &[Project], dir: &Path) -> Option<u32> {
    let dir = dir.to_string_lossy();
    all.iter().filter(|p| crate::talk::inside(&dir, &p.root.to_string_lossy())).max_by_key(|p| p.root.as_os_str().len()).map(|p| p.id)
}

/// Everything a page needs to draw itself, sent whole whenever it changes.
#[derive(Serialize)]
pub struct Shown {
    projects: Vec<Project>,
    sessions: Vec<Info>,
    queue: Vec<Queued>,
    /// Taken out of it, and may be put back.
    gone: Vec<Gone>,
    quota: HashMap<Kind, Quota>,
    /// Always empty. A page left open since an older version still reads it.
    requests: [(); 0],
    shares: Vec<Share>,
    /// What agents asked to start and waits for a place.
    wishes: Vec<Wish>,
}

pub struct App {
    pub sessions: Mutex<BTreeMap<u32, Arc<Session>>>,
    pub projects: Mutex<Vec<Project>>,
    pub next: Mutex<u32>,
    pub closed: Mutex<Vec<Past>>,
    pub marks: Mutex<Marks>,
    pub queue: Mutex<Vec<Queued>>,
    /// Locked after the queue, where both are.
    pub gone: Mutex<Vec<Gone>>,
    /// Sessions a message is on its way to, so that a second waits.
    pub sending: Mutex<std::collections::HashSet<u32>>,
    pub ci: tokio::sync::Mutex<()>,
    pub quota: Mutex<HashMap<Kind, Quota>>,
    /// Held while agy starts to answer something of ours, so that only one does.
    pub asking_agy: tokio::sync::Mutex<()>,
    /// Held while its limits are to be asked for, or are.
    pub wants_agy: tokio::sync::Mutex<()>,
    pub desk: Desk,
    /// When a CLI was last asked for its limits without being told to.
    pub asked: Mutex<HashMap<Kind, u64>>,
    pub cpu: crate::session::Cpu,
    pub window_memory: crate::window_memory::Memory,
    pub awake: Mutex<crate::awake::Awake>,
    pub low_mb: u64,
    pub token: String,
    pub hosts: Vec<String>,
    pub tailnet: Mutex<Option<crate::web::Tailnet>>,
    pub port: u16,
    pub ring: usize,
    pub door: mcp::Door,
    /// Opens the MCP door only. Agents hold it, so it must not open a shell.
    pub mcp_token: String,
    pub data: PathBuf,
    pub home: Arc<Home>,
    pub codex: codex::Hub,
    pub push: Arc<Push>,
}

impl App {
    pub fn refresh_awake(&self, resumed: bool) {
        let settings = self.home.options.lock().unwrap();
        self.awake.lock().unwrap().refresh(settings.awake, resumed);
    }

    pub fn session(&self, id: u32) -> Option<Arc<Session>> {
        self.sessions.lock().unwrap().get(&id).cloned()
    }

    /// A point-in-time record only where low memory affected work or coincided with failure.
    pub fn note_memory_pressure(&self, event: &str, id: u32, free: u64) {
        let working: Vec<_> = self.sessions.lock().unwrap().values().filter(|s| s.at_work()).map(|s| s.id).collect();
        crate::log(&format!("low memory: {event} #{id}, free={free} MiB, threshold={} MiB, cpu={}%, working={working:?}", self.low_mb, self.cpu.percent()));
    }

    pub fn fresh_id(&self) -> u32 {
        let mut x = self.next.lock().unwrap();
        *x += 1;
        *x
    }

    pub fn shown(&self) -> Shown {
        let projects = self.projects.lock().unwrap().clone();
        let sessions = self.sessions.lock().unwrap().values().map(|s| s.info()).collect();
        let shares = self.desk.shares.lock().unwrap().clone();
        // Sent whole at every change, so only the beginning of a long task.
        let wishes = self.desk.wishes.lock().unwrap().iter().map(|w| Wish { task: w.task.chars().take(1000).collect(), ..w.clone() }).collect();
        Shown { projects, sessions, requests: [], shares, wishes, queue: self.queue.lock().unwrap().clone(), gone: self.gone.lock().unwrap().clone(), quota: self.quota.lock().unwrap().clone() }
    }

    fn kept(&self) -> Kept {
        // Together, for a wish becomes a message; and before the sessions, so that no
        // message is without its own.
        let (wishes, queue, gone) = {
            let w = self.desk.wishes.lock().unwrap();
            let q = self.queue.lock().unwrap();
            (w.clone(), q.clone(), self.gone.lock().unwrap().clone())
        };
        let hired = self.desk.hired.lock().unwrap().clone();
        let sessions = self.sessions.lock().unwrap().values().filter_map(|s| s.saved()).collect();
        let projects = self.projects.lock().unwrap().clone();
        let next = *self.next.lock().unwrap();
        let closed = self.closed.lock().unwrap().clone();
        let shares = self.desk.shares.lock().unwrap().clone();
        Kept { next, projects, sessions, closed, shares, hired, wishes, queue, gone, trusted: self.home.trusted.lock().unwrap().clone(), marks: self.marks.lock().unwrap().clone(), quota: self.quota.lock().unwrap().clone() }
    }

    /// The Project holding this folder, or a new one.
    pub fn project_for(&self, dir: &Path) -> u32 {
        if let Some(id) = holding(&self.projects.lock().unwrap(), dir) {
            return id;
        }
        let id = self.fresh_id();
        let name = dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into());
        self.projects.lock().unwrap().push(Project { id, name, root: dir.into(), hidden: false, added: false });
        id
    }

    pub fn end(&self, id: u32) {
        let Some(s) = self.sessions.lock().unwrap().remove(&id) else { return };
        s.kill();
        self.queue.lock().unwrap().retain(|q| q.session != id);
        self.gone.lock().unwrap().retain(|g| g.was.session != id);
        if let Some(p) = s.past() {
            let own = holding(&self.projects.lock().unwrap(), &p.cwd) == Some(s.project);
            let m = &mut self.marks.lock().unwrap();
            match s.named() {
                Some(n) => m.names.insert(p.id.clone(), n),
                None => m.names.remove(&p.id),
            };
            if own { m.placed.remove(&p.id) } else { m.placed.insert(p.id.clone(), s.project) };
            let mut c = self.closed.lock().unwrap();
            c.retain(|x| x.id != p.id);
            let over = (c.len() + 1).saturating_sub(500);
            c.drain(..over);
            c.push(p);
        }
        if let (Kind::Codex, Some(c)) = (s.kind, s.conversation()) {
            self.codex.stop(&c);
        }
        self.home.touch();
    }
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    AddProject { root: PathBuf },
    RenameProject { id: u32, name: String },
    /// Only the entry goes. The folder and its conversations stay.
    RemoveProject { id: u32 },
    HideProject { id: u32, hidden: bool },
    /// The whole order at once, so that two screens cannot interleave moves.
    OrderProjects { ids: Vec<u32> },
    RenameSession { id: u32, name: String },
    /// A conversation that is not open, by the CLI's own id.
    Archive { conversation: String, archived: bool },
    /// Files it under another Project. The folder it works in stays the same.
    Place { conversation: String, project: u32 },
    /// An empty name brings back the CLI's title.
    RenamePast { conversation: String, name: String },
    Answer { id: u32, ask: u32, allow: bool },
    /// `at` is seconds since 1970; `after_limit` finds the time itself.
    Queue {
        id: u32,
        text: String,
        at: Option<u64>,
        repeat: Option<crate::repeat::Rule>,
        repeat_at: Option<String>,
        #[serde(default)]
        after_limit: bool,
        #[serde(default)]
        now: bool,
    },
    /// To be edited.
    Unqueue { n: u32 },
    Cancel { n: u32 },
    Restore { n: u32 },
    /// It was right to cancel it.
    Forget { n: u32 },
    /// One that waits goes now instead.
    Hurry { n: u32 },
    Retry { n: u32 },
    /// A session that waits to start. Who asked is told.
    Dismiss { n: u32 },
    Unshare { at: u16 },
    /// Takes over from another program: open conversations, closed ones, limits.
    Import {
        sessions: Vec<Old>,
        closed: Vec<Past>,
        quota: HashMap<Kind, Quota>,
    },
}

#[derive(Deserialize)]
pub struct Old {
    #[serde(flatten)]
    past: Past,
    /// The user chose the title.
    #[serde(default)]
    named: bool,
}

/// Nothing starts, and what is here already stays as it is.
fn import(app: &App, sessions: Vec<Old>, closed: Vec<Past>, quota: HashMap<Kind, Quota>) {
    let there = |p: &Past| crate::talk::exists(p.kind, &p.id);
    for o in sessions.into_iter().filter(|o| there(&o.past)) {
        let p = o.past;
        if app.sessions.lock().unwrap().values().any(|s| s.is(&p.id)) {
            continue;
        }
        let project = app.project_for(&p.cwd);
        let (name, title) = if o.named { (Some(p.title), String::new()) } else { (None, p.title) };
        let v = Saved::of(app.fresh_id(), project, p.kind, p.cwd, title, name, p.id);
        let (id, s) = (v.id, Session::asleep(v, app.ring, app.home.clone()));
        s.answered_before();
        app.sessions.lock().unwrap().insert(id, s);
    }
    let open: Vec<_> = app.sessions.lock().unwrap().values().filter_map(|s| s.conversation()).collect();
    let mut all = app.closed.lock().unwrap();
    for p in closed.into_iter().filter(there) {
        if !open.contains(&p.id) && !all.iter().any(|x| x.id == p.id) {
            all.push(p);
        }
    }
    all.sort_by_key(|p| p.at);
    let mut known = app.quota.lock().unwrap();
    for (k, q) in quota {
        known.entry(k).or_insert(q);
    }
}

pub async fn run(app: &Arc<App>, c: Command) -> Result<(), String> {
    fn change(app: &App, id: u32, f: impl FnOnce(&mut Project)) -> Result<(), String> {
        app.projects.lock().unwrap().iter_mut().find(|p| p.id == id).map(f).ok_or("no such project".into())
    }
    let clean = |n: String| Some(n.trim().chars().take(80).collect::<String>()).filter(|n| !n.is_empty());
    match c {
        Command::AddProject { root } => {
            if !root.is_absolute() || !root.is_dir() {
                return Err("フォルダが見つかりません".into());
            }
            let known = app.projects.lock().unwrap().iter_mut().find(|p| p.root == root).map(|p| std::mem::replace(&mut p.added, true));
            match known {
                Some(true) => return Err("すでに登録されています".into()),
                Some(false) => {}
                None => {
                    let id = app.fresh_id();
                    let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into());
                    app.projects.lock().unwrap().push(Project { id, name, root, hidden: false, added: true });
                }
            }
        }
        Command::RenameProject { id, name } => {
            let name = clean(name).ok_or("名前が空です")?;
            change(app, id, |p| p.name = name)?;
        }
        Command::HideProject { id, hidden } => change(app, id, |p| p.hidden = hidden)?,
        Command::RemoveProject { id } => {
            if app.sessions.lock().unwrap().values().any(|s| s.project == id) {
                return Err("先にセッションを閉じてください".into());
            }
            app.projects.lock().unwrap().retain(|p| p.id != id);
        }
        Command::OrderProjects { ids } => {
            let at = |p: &Project| ids.iter().position(|i| *i == p.id).unwrap_or(usize::MAX);
            app.projects.lock().unwrap().sort_by_key(at);
        }
        Command::RenameSession { id, name } => app.session(id).ok_or("no such session")?.name(clean(name)),
        Command::Archive { conversation: c, .. } | Command::Place { conversation: c, .. } | Command::RenamePast { conversation: c, .. } if !crate::talk::is_id(&c) => return Err("no such conversation".into()),
        Command::Archive { conversation, archived } => app.marks.lock().unwrap().archive(&conversation, archived),
        Command::Place { conversation, project } => {
            change(app, project, |_| ())?;
            app.marks.lock().unwrap().placed.insert(conversation, project);
        }
        Command::RenamePast { conversation, name } => {
            let name = clean(name);
            if name.is_none() {
                app.closed.lock().unwrap().iter_mut().filter(|p| p.id == conversation).for_each(|p| p.title.clear());
            }
            let names = &mut app.marks.lock().unwrap().names;
            match name {
                Some(n) => names.insert(conversation, n),
                None => names.remove(&conversation),
            };
        }
        Command::Queue { id, text, at, after_limit, now, repeat, repeat_at } => {
            if let Some(rule) = repeat {
                if at.is_some() || after_limit || now {
                    return Err("繰り返しは PC の時刻を指定してください".into());
                }
                let time = repeat_at.as_deref().ok_or("繰り返す時刻を指定してください")?;
                let (at, r) = crate::repeat::start(rule, time, crate::quota::now())?;
                crate::queue::add_with(app, id, &text, Some(at), false, None, |q| q.repeat = Some(r))?;
            } else {
                let at = if after_limit { Some(after_limit_of(app, id)?) } else { at };
                crate::queue::add(app, id, &text, at, now, None)?;
            }
        }
        Command::Import { sessions, closed, quota } => import(app, sessions, closed, quota),
        Command::Unqueue { n } => crate::queue::take_back(app, n)?,
        Command::Cancel { n } => crate::queue::cancel(app, n, None).map(|_| ())?,
        Command::Restore { n } => crate::queue::restore(app, n)?,
        Command::Forget { n } => app.gone.lock().unwrap().retain(|g| g.was.n != n),
        Command::Hurry { n } => crate::queue::hurry(app, n)?,
        Command::Retry { n } => crate::queue::retry(app, n),
        Command::Dismiss { n } => crate::tools::dismiss(app, n)?,
        Command::Unshare { at } => crate::tools::unshare(app, |s| s.at == at).await,
        Command::Answer { id, ask, allow } => {
            let s = app.session(id).ok_or("no such session")?;
            if let Some(request) = s.answer(ask, allow)? {
                app.codex.answer(request, allow);
            }
        }
    }
    app.home.touch();
    Ok(())
}

/// A minute after the limit lifts, for clocks differ.
pub fn after_limit_of(app: &App, id: u32) -> Result<u64, String> {
    let s = app.session(id).ok_or("no such session")?;
    Ok(crate::quota::next_reset(app, s.kind).ok_or("制限の解除時刻がまだ分かりません。時刻を指定してください")? + 60)
}

#[test]
fn a_folder_belongs_to_the_innermost_project() {
    let p = |id, root: &str| Project { id, name: String::new(), root: root.into(), hidden: false, added: true };
    let all = [p(1, r"C:\Users\me"), p(2, r"C:\Users\me\work\"), p(3, r"C:\Users\me\work\deep")];
    let of = |d: &str| holding(&all, Path::new(d));
    assert_eq!(of(r"c:\users\me\work\deep\er"), Some(3));
    assert_eq!(of(r"C:\Users\me\work"), Some(2));
    assert_eq!(of(r"C:\Users\me\workshop"), Some(1));
    assert_eq!(of(r"D:\work"), None);
}

/// Writes beside the file and swaps, so a crash leaves the old or the new one.
pub fn replace(file: &Path, b: &[u8]) -> std::io::Result<()> {
    let new = file.with_extension("new");
    std::fs::write(&new, b)?;
    std::fs::rename(new, file)
}

pub fn load(data: &Path) -> Kept {
    match std::fs::read(data.join("sessions.json")) {
        // Starting empty over an unreadable list would then overwrite it.
        Ok(b) => serde_json::from_slice(&b).expect("sessions.json is damaged"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Kept::default(),
        Err(e) => panic!("sessions.json: {e}"),
    }
}

pub async fn save(app: Arc<App>) {
    let mut changes = app.home.changed.subscribe();
    let mut last = vec![];
    while changes.changed().await.is_ok() {
        tokio::time::sleep(Duration::from_millis(200)).await;
        changes.borrow_and_update();
        let b = serde_json::to_vec(&app.kept()).unwrap();
        // Most changes are of state, which is not kept.
        if b != last {
            match replace(&app.data.join("sessions.json"), &b) {
                Ok(()) => last = b,
                Err(e) => eprintln!("sessions.json: {e}"),
            }
        }
    }
}

/// How long one stays awake that was woken and asked nothing.
const LOOKED: Duration = Duration::from_secs(120);

/// Ends agents nobody has used or looked at for `after` or, while memory is short,
/// the one left alone the longest. Opening one resumes it. `sleep` refuses whenever
/// something would be lost.
pub async fn hibernate(app: Arc<App>, after: Duration, low_mb: u64) {
    app.refresh_awake(false);
    let every = (after / 4).clamp(Duration::from_secs(1), Duration::from_secs(15));
    loop {
        let before = Instant::now();
        tokio::time::sleep(every).await;
        let resumed = before.elapsed() >= every + Duration::from_secs(30);
        app.refresh_awake(resumed);
        if resumed {
            // Time spent suspended is neither time left alone nor silence from the CLI.
            for s in app.sessions.lock().unwrap().values() {
                s.count_idle_again();
            }
            continue;
        }
        let mut all: Vec<_> = app.sessions.lock().unwrap().values().filter_map(|s| Some((s.left_alone()?, s.clone()))).collect();
        all.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
        let early: std::collections::HashSet<_> = app.queue.lock().unwrap().iter()
            .filter(|q| q.failed.is_none() && q.ci.is_some()).map(|q| q.session).collect();
        let free = crate::session::free_mb();
        let mut short = free < low_mb;
        for (t, s) in all {
            let after = if s.untouched() || early.contains(&s.id) { after.min(LOOKED) } else { after };
            // One at a time: the memory it frees shows only by the next look.
            if (t > after || short && t > Duration::from_secs(60).min(after)) && s.sleep().is_ok() {
                if t <= after {
                    app.note_memory_pressure("early sleep", s.id, free);
                }
                short = false;
            }
        }
    }
}

/// Tells the user what they are waiting for, unless they are looking at it.
pub async fn notify(app: Arc<App>, mut events: tokio::sync::mpsc::UnboundedReceiver<(u32, Happened)>) {
    while let Some((id, h)) = events.recv().await {
        let app = app.clone();
        tokio::spawn(async move {
            // Long enough for the agent to go on by itself, or for the user to answer.
            tokio::time::sleep(Duration::from_secs(3)).await;
            let Some(s) = app.session(id) else { return };
            let i = s.info();
            let (head, body) = match h {
                Happened::Done(t) if i.doing == Doing::Idle && i.background == 0 => ("完了", t),
                Happened::Asks(n) => match i.ask {
                    Some(a) if a.n == n => ("回答待ち", a.text),
                    _ => return,
                },
                Happened::Died if i.state == State::Exited => ("終了", "予期せず終了しました".into()),
                _ => return,
            };
            if s.attended() {
                return;
            }
            let project = app.projects.lock().unwrap().iter().find(|p| p.id == s.project).map(|p| p.name.clone());
            let title = format!("{head} · {}", project.unwrap_or_default());
            let body: String = if body.is_empty() { i.title } else { body.chars().take(160).collect() };
            announce(&app, id, &title, &body).await;
        });
    }
}

/// To this PC and every registered device. Returns what went wrong, if anything did.
pub async fn announce(app: &Arc<App>, id: u32, title: &str, body: &str) -> Vec<String> {
    let text = serde_json::json!({"id": id, "title": title, "body": body}).to_string();
    crate::tray::tell(id, title, body);
    let mut wrong = vec![];
    for d in app.push.devices() {
        let (p, text) = (app.push.clone(), text.clone());
        if let Ok(Err(e)) = tokio::task::spawn_blocking(move || p.send(&d, text.as_bytes())).await {
            crate::log(&format!("push: {e}"));
            wrong.push(e);
        }
    }
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_word_goes_before_codexs_archive() {
        let (mut m, theirs) = (Marks::default(), ["c".to_string()].into());
        assert!(m.is_archived("c", &theirs) && !m.is_archived("d", &theirs));
        m.archive("c", false);
        assert!(!m.is_archived("c", &theirs));
        m.archive("c", true);
        assert!(m.is_archived("c", &Default::default()) && m.listed.is_empty());
    }
}
