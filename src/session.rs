//! One ConPTY-hosted process tree and its output.
use crate::codex::Address;
use crate::osc::{self, Osc};
use crate::ring::{Read, Ring};
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::{mpsc::UnboundedSender, oneshot, watch};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::{JobObjects::*, Threading::*};

pub type Res<T> = Result<T, String>;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Shell,
    Claude,
    Codex,
    Agy,
}

/// Worth telling the user about, if it is still so a moment later.
pub enum Happened {
    /// With the end of its answer, where the CLI reports it.
    Done(String),
    Asks(u32),
    Died,
}

/// A question that only the user may answer.
#[derive(Clone, Serialize)]
pub struct Ask {
    pub n: u32,
    /// Its beginning, if it is `long`: every page is sent this again at each change.
    pub text: String,
    /// The page asks for the rest with `question`, and lets nobody allow it before.
    long: bool,
    #[serde(skip)]
    whole: Arc<str>,
    /// A plain yes or no, so buttons will do. Otherwise the terminal must be opened.
    plain: bool,
    /// Somebody typed since, so a key could now mean something else.
    #[serde(skip)]
    touched: bool,
    /// Codex's own request id. The others are answered with a key.
    #[serde(skip)]
    request: Option<serde_json::Value>,
}

impl Ask {
    fn says(&mut self, whole: &str) {
        self.text = whole.chars().take(4000).collect();
        self.long = self.text.len() < whole.len();
        self.whole = whole.into();
    }
}

/// What the agent says it is doing. `Unknown` until it has said anything.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Doing {
    Unknown,
    Idle,
    Working,
    /// Wants an answer from the user.
    Waiting,
}

#[derive(Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Live,
    /// Process gone on purpose; `wake` resumes the conversation.
    Asleep,
    Exited,
}

struct Live {
    input: SyncSender<Vec<u8>>,
    /// None without a terminal, as agy is while a message of ours is worked on.
    master: Option<Box<dyn MasterPty + Send>>,
    job: Job,
}

struct Inner {
    state: State,
    live: Option<Live>,
    /// agy at work on a message of ours, over ACP and with no screen of its own.
    hosted: Option<UnboundedSender<Say>>,
    /// When its process was last seen to end, in seconds since 1970.
    ended: u64,
    size: PtySize,
    last_output: Instant,
    /// How much of a mark the last output ended in. See `osc::shows`.
    mark: u8,
    /// The CLI's own conversation id. It changes on `/clear` and `/new`.
    native: Option<String>,
    /// It has had a turn. Codex can reopen no conversation without one.
    spoken: bool,
    doing: Doing,
    /// Commands or timers the agent left running after its turn.
    background: usize,
    typed: Instant,
    /// When a screen was last closed on it.
    seen: Instant,
    /// Text typed since the last Enter, which only the process knows.
    /// In characters, and rather too many than too few.
    draft: usize,
    osc: Osc,
    /// What the CLI calls the conversation, and what the user does.
    title: String,
    name: Option<String>,
    ask: Option<Ask>,
    asked: u32,
    /// Claude is about to ask, unless a hook of the user's own answers for them. When
    /// it said so, the tool with its input, and whether a subagent wants it.
    asking: Option<(Instant, String, bool)>,
    /// When someone last touched a screen showing it.
    attended: Option<Instant>,
    /// How many turns have begun, to see that a message was taken.
    turns: u32,
    turns_at_start: u32,
    /// Messages it said it took, at rest or at work.
    prompts: u32,
    /// Its last turn ended in an error or at a limit, so a menu may be open.
    broke_off: bool,
    /// When its last answer came, or a new one began. 0 if that is not known yet.
    answered: u64,
    /// Woken, and nothing asked of it since.
    untouched: bool,
    started: Instant,
    /// The CLI has said that it takes messages. Until then it may be asking whether
    /// to trust the folder, which nobody may answer for the user.
    ready: bool,
    /// It ended by itself before it took messages, so the user may have said no.
    refused: bool,
}

/// What the user tells an agy that has no screen.
pub enum Say {
    /// To the request with this id.
    Answer(serde_json::Value, bool),
    /// Another message, for the work under way.
    More(String, oneshot::Sender<Took>),
    Stop,
}

/// What agy did with another message. Without an answer nobody can tell.
#[derive(PartialEq)]
pub enum Took {
    Yes,
    /// Not at this moment.
    Later,
    /// It said no.
    Never,
}

/// What a session's process is told about the core.
pub struct Home {
    pub url: String,
    pub data: PathBuf,
    pub mcp_token: String,
    pub servers: Vec<String>,
    pub options: Mutex<Options>,
    /// Moves whenever anything a page shows has changed.
    pub changed: watch::Sender<u64>,
    pub events: UnboundedSender<(u32, Happened)>,
    /// Folders where agy's own screen has opened, past its question whether to trust
    /// them. Without a screen it does not ask, so elsewhere it is not started that way.
    pub trusted: Mutex<BTreeSet<PathBuf>>,
}

/// What the user chose, in `settings.json`.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Options {
    /// Ours takes the place of Claude's status line in sessions started here.
    pub status_line: bool,
    /// Whether to keep Codex up to date automatically. Off until the user agrees.
    pub consent: bool,
    #[serde(default)]
    pub awake: bool,
    /// Extra arguments for each CLI, such as a model or a permission mode.
    pub args: std::collections::HashMap<Kind, Vec<String>>,
}

impl Default for Options {
    fn default() -> Self {
        Self { status_line: true, consent: false, awake: false, args: Default::default() }
    }
}

/// What survives a restart of the core.
#[derive(Serialize, serde::Deserialize, Clone, PartialEq)]
pub struct Saved {
    pub id: u32,
    #[serde(default)]
    pub project: u32,
    pub kind: Kind,
    pub cwd: PathBuf,
    #[serde(default)]
    title: String,
    #[serde(default)]
    name: Option<String>,
    conversation: Option<String>,
    spoken: bool,
    #[serde(default)]
    answered: u64,
}

impl Saved {
    pub fn of(id: u32, project: u32, kind: Kind, cwd: PathBuf, title: String, name: Option<String>, conversation: String) -> Self {
        Self { id, project, kind, cwd, title, name, conversation: Some(conversation), spoken: true, answered: 0 }
    }
}

pub struct Session {
    pub id: u32,
    pub project: u32,
    pub kind: Kind,
    pub cwd: PathBuf,
    home: Arc<Home>,
    /// Proves that an event came from this session's own process.
    pub key: String,
    pub ring: Mutex<Ring>,
    pub moved: watch::Sender<u64>,
    inner: Mutex<Inner>,
}

#[derive(Serialize)]
pub struct Info {
    pub id: u32,
    project: u32,
    kind: Kind,
    cwd: String,
    pub title: String,
    pub state: State,
    pub doing: Doing,
    pub background: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
    pub ask: Option<Ask>,
    conversation: Option<String>,
    /// No screen to type into for now; what is sent waits in the queue.
    hosted: bool,
    quiet_s: u64,
    answered: u64,
}

fn thread(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(128 * 1024).spawn(f).expect("thread");
}

/// Whether a terminal would find this program. It looks at the PATH of the registry
/// too, which may be newer than ours.
fn installed(exe: &str) -> Res<()> {
    let c = CommandBuilder::new(exe);
    // Not `is_file`: one from the Store is an alias, which has no file to look at.
    let there = |d: PathBuf| d.join(exe).symlink_metadata().is_ok();
    let found = c.get_env("PATH").is_some_and(|p| std::env::split_paths(p).any(there));
    found.then_some(()).ok_or_else(|| missing(exe))
}

/// Where agy is, for its screen and for our messages alike.
pub fn agy() -> Res<PathBuf> {
    locate("agy.exe")
}

/// The PATH we were started with comes first, which is how the tests put theirs before it.
pub(crate) fn locate(exe: &str) -> Res<PathBuf> {
    let c = CommandBuilder::new(exe);
    let paths = [std::env::var_os("PATH"), c.get_env("PATH").map(|p| p.to_os_string())];
    let all: Vec<PathBuf> = paths.iter().flatten().flat_map(|p| std::env::split_paths(p).collect::<Vec<_>>()).collect();
    all.into_iter().map(|d| d.join(exe)).find(|f| f.symlink_metadata().is_ok()).ok_or_else(|| missing(exe))
}

/// A user may have only some of the three.
pub fn missing(exe: &str) -> String {
    format!("{exe} が見つかりません。このPCに入れてから、もう一度試してください")
}

impl Home {
    pub fn touch(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    /// Settings that attach the CLIs to the core for one process only. Nothing is
    /// written into the user's own configuration or checkout.
    pub fn prepare(&self) -> std::io::Result<()> {
        use serde_json::json;
        std::fs::create_dir_all(&self.data)?;
        let hook = json!([{"hooks": [{"type": "http", "url": format!("{}/event", self.url), "timeout": 5,
            "headers": {"X-Utatane-Session": "${UTATANE_SESSION}", "Authorization": "Bearer ${UTATANE_KEY}"}, "allowedEnvVars": ["UTATANE_SESSION", "UTATANE_KEY"]}]}]);
        let events = ["UserPromptSubmit", "PermissionRequest", "PostToolUse", "PostToolUseFailure", "PostToolBatch", "Stop", "StopFailure", "Interrupt"];
        let hooks: serde_json::Map<_, _> = events.iter().map(|e| (e.to_string(), hook.clone())).collect();
        // The one event that takes only a command. It tells of `/clear` and `/resume`
        // at once, rather than at the next prompt.
        let mut hooks = hooks;
        let start = format!("\"{}\" event SessionStart", std::env::current_exe()?.display().to_string().replace('\\', "/"));
        hooks.insert("SessionStart".into(), json!([{"hooks": [{"type": "command", "command": &start, "timeout": 5}]}]));
        // The conversations are the user's record, so none started here may tidy them away.
        // Our own tools ask the user themselves where that is due.
        let mut settings = json!({"hooks": hooks, "permissions": {"allow": ["mcp__utatane"]}, "cleanupPeriodDays": 36500});
        // It is told the limits, and shows what we print.
        if self.options.lock().unwrap().status_line {
            settings["statusLine"] = json!({"type": "command", "command": start.replace("SessionStart", "Status")});
        }
        std::fs::write(self.data.join("claude-settings.json"), settings.to_string())?;
        let door = |n: &String| (n.clone(), json!({"type": "http", "url": format!("{}/mcp/{n}", self.url), "headers": {"Authorization": "Bearer ${UTATANE_MCP_TOKEN}"}}));
        let mut servers: serde_json::Map<_, _> = self.servers.iter().map(door).collect();
        servers.insert("utatane".into(), json!({"type": "http", "url": format!("{}/mcp/utatane", self.url), "headers": {"Authorization": "Bearer ${UTATANE_MCP_TOKEN}", "X-Utatane-Session": "${UTATANE_SESSION}", "X-Utatane-Key": "${UTATANE_KEY}"}}));
        std::fs::write(self.data.join("claude-mcp.json"), json!({"mcpServers": servers}).to_string())
    }

    /// agy takes hooks and servers only from a folder added to its workspace.
    fn agy_folder(&self, id: u32, key: &str) -> std::io::Result<PathBuf> {
        use serde_json::json;
        let dir = self.data.join("agy").join(id.to_string());
        std::fs::create_dir_all(dir.join(".agents"))?;
        let exe = std::env::current_exe()?.display().to_string().replace('\\', "/");
        let exe = if exe.contains(' ') { format!("\"{exe}\"") } else { exe };
        let hook = |e: &str| json!([{"type": "command", "command": format!("{exe} event {e}"), "timeout": 10}]);
        let hooks = json!({"utatane": {"SessionStart": hook("SessionStart"), "Stop": hook("Stop")}});
        std::fs::write(dir.join(".agents/hooks.json"), hooks.to_string())?;
        // It does not expand variables here, unlike the other two.
        let door = |n: &String| (n.clone(), json!({"serverUrl": format!("{}/mcp/{n}", self.url), "headers": {"Authorization": format!("Bearer {}", self.mcp_token)}}));
        let mut servers: serde_json::Map<_, _> = self.servers.iter().map(door).collect();
        servers.insert("utatane".into(), json!({"serverUrl": format!("{}/mcp/utatane", self.url), "headers": {"Authorization": format!("Bearer {}", self.mcp_token), "X-Utatane-Session": id.to_string(), "X-Utatane-Key": key}}));
        std::fs::write(dir.join(".agents/mcp_config.json"), json!({"mcpServers": servers}).to_string())?;
        Ok(dir)
    }
}

impl Inner {
    fn can_cut_in(&self) -> bool {
        self.state == State::Live && self.ready && self.doing == Doing::Working && self.ask.is_none() && self.asking.is_none() && self.draft == 0 && self.typed.elapsed().as_secs() >= 3
    }

    /// The CLI takes messages, so whatever it asked before that is answered.
    fn opened(&mut self) {
        if !std::mem::replace(&mut self.ready, true) && self.ask.take().is_some() {
            self.doing = Doing::Idle;
        }
    }

    fn set(&mut self, d: Doing, background: usize) {
        self.turns += u32::from(d == Doing::Working && self.doing != Doing::Working);
        self.doing = d;
        self.background = background;
        self.spoken |= d == Doing::Working;
        self.untouched &= d != Doing::Working;
        self.broke_off &= d != Doing::Working;
        if d != Doing::Waiting {
            self.ask = None;
            self.asking = None;
        }
    }
}

impl Session {
    /// `old` is a conversation to go on with, and its title. `later`: its first
    /// message starts it.
    #[allow(clippy::too_many_arguments)]
    pub fn start(id: u32, project: u32, kind: Kind, cwd: PathBuf, old: Option<(String, String)>, ring_cap: usize, home: Arc<Home>, codex: Option<Address>, later: bool) -> Res<Arc<Self>> {
        let spoken = old.is_some();
        let (conversation, title) = match old {
            Some((c, t)) => (Some(c), t),
            None => ((kind == Kind::Claude).then(uuid4), String::new()),
        };
        let s = Self::asleep(Saved { id, project, kind, cwd, title, name: None, conversation, spoken, answered: 0 }, ring_cap, home);
        if !spoken {
            s.inner.lock().unwrap().answered = crate::quota::now();
        }
        if !later {
            s.spawn(codex)?;
        }
        Ok(s)
    }

    pub fn asleep(v: Saved, ring_cap: usize, home: Arc<Home>) -> Arc<Self> {
        Arc::new(Self {
            id: v.id,
            project: v.project,
            kind: v.kind,
            cwd: v.cwd,
            home,
            key: hex(&random::<24>()),
            ring: Mutex::new(Ring::new(ring_cap)),
            moved: watch::channel(0).0,
            inner: Mutex::new(Inner {
                state: State::Asleep,
                live: None,
                hosted: None,
                ended: crate::quota::now(),
                size: PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 },
                last_output: Instant::now(),
                mark: 0,
                native: v.conversation,
                spoken: v.spoken,
                doing: Doing::Unknown,
                background: 0,
                typed: Instant::now(),
                seen: Instant::now(),
                draft: 0,
                osc: Osc::default(),
                title: v.title,
                name: v.name,
                ask: None,
                asked: 0,
                asking: None,
                attended: None,
                turns: 0,
                turns_at_start: 0,
                prompts: 0,
                broke_off: false,
                answered: v.answered,
                untouched: false,
                ready: false,
                refused: false,
                started: Instant::now(),
            }),
        })
    }

    pub fn saved(&self) -> Option<Saved> {
        let i = self.inner.lock().unwrap();
        // A shell is its process; there is nothing to come back to.
        (self.kind != Kind::Shell).then(|| Saved { id: self.id, project: self.project, kind: self.kind, cwd: self.cwd.clone(), title: i.title.clone(), name: i.name.clone(), conversation: i.native.clone(), spoken: i.spoken, answered: i.answered })
    }

    /// Start counting idle time again after the PC has been suspended.
    pub fn count_idle_again(&self) {
        let mut i = self.inner.lock().unwrap();
        if i.state == State::Live {
            i.last_output = Instant::now();
        }
    }

    /// How long nobody has looked and nothing has happened. None while in use.
    pub fn left_alone(&self) -> Option<std::time::Duration> {
        let i = self.inner.lock().unwrap();
        let free = self.kind != Kind::Shell && i.state == State::Live && self.moved.receiver_count() == 0;
        free.then(|| i.last_output.max(i.typed).max(i.seen).elapsed())
    }

    /// Woken for a look only. Going back to sleep loses nothing.
    pub fn untouched(&self) -> bool {
        self.inner.lock().unwrap().untouched
    }

    /// Did what it was asked, and is quiet at an empty prompt or one the user writes in.
    /// Not one whose first message is still to come, nor one an error or a limit stopped.
    pub fn is_done(&self) -> bool {
        let i = self.inner.lock().unwrap();
        i.state == State::Live
            && i.ready
            && i.spoken
            && !i.broke_off
            && i.hosted.is_none()
            && i.ask.is_none()
            && i.asking.is_none()
            && i.background == 0
            && matches!(i.doing, Doing::Idle | Doing::Unknown)
            // It may go on by itself, or have been told something it does not show yet.
            && i.last_output.elapsed().as_secs() >= 3
    }

    /// An update would cut into something: a turn, a question, or text not sent.
    /// Says which.
    pub fn busy(&self) -> Option<&'static str> {
        let i = self.inner.lock().unwrap();
        if self.kind == Kind::Shell || i.state != State::Live {
            return None;
        }
        match i.doing {
            Doing::Working => Some("作業中"),
            Doing::Waiting => Some("回答待ち"),
            _ if i.background > 0 => Some("裏の作業"),
            _ if i.draft > 0 => Some("未送信の文"),
            _ => None,
        }
    }

    /// From the CLI's record, for one that has not answered here.
    pub fn answered_before(&self) {
        let Some(id) = self.conversation() else { return };
        if self.inner.lock().unwrap().answered == 0 {
            let at = crate::talk::answered_at(self.kind, &id).unwrap_or(0);
            let mut i = self.inner.lock().unwrap();
            i.answered = i.answered.max(at);
        }
    }

    pub fn unwatched(&self) {
        self.inner.lock().unwrap().seen = Instant::now();
    }

    /// For the history, if there is anything to go back to.
    pub fn past(&self) -> Option<crate::talk::Past> {
        let i = self.inner.lock().unwrap();
        let id = i.native.clone().filter(|_| i.spoken)?;
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        Some(crate::talk::Past { kind: self.kind, id, cwd: self.cwd.clone(), title: i.name.as_ref().unwrap_or(&i.title).clone(), at })
    }

    pub fn mb(&self) -> u64 {
        self.inner.lock().unwrap().live.as_ref().map_or(0, |l| l.job.mb())
    }

    pub fn turns(&self) -> u32 {
        self.inner.lock().unwrap().turns
    }

    pub fn prompts(&self) -> u32 {
        self.inner.lock().unwrap().prompts
    }

    pub fn is_ready(&self) -> bool {
        self.inner.lock().unwrap().ready
    }

    /// Quiet since its start without taking messages: it asks something first, and the
    /// user has to know. Never typed into; `opened` ends it.
    pub fn look_for_question(&self) {
        let asks = {
            let i = self.inner.lock().unwrap();
            self.kind != Kind::Shell && i.state == State::Live && !i.ready && i.ask.is_none() && i.started.elapsed().as_secs() >= 10 && i.last_output.elapsed().as_secs() >= 4
        };
        if asks {
            let text = if self.asks_how_to_resume() {
                "再開の方法を尋ねられています。端末を開いて選んでください"
            } else {
                "起動時の質問が出ています。端末を開いて答えてください"
            };
            self.asks(text.into(), false, None);
        }
    }

    pub fn waiting_at_start(&self) -> bool {
        let i = self.inner.lock().unwrap();
        i.state == State::Live && !i.ready && i.doing == Doing::Waiting && i.ask.is_some()
    }

    /// Says so once, so that a message sent after that starts it again.
    pub fn take_refusal(&self) -> bool {
        std::mem::take(&mut self.inner.lock().unwrap().refused)
    }

    /// A cue to hold delivery only. The terminal stream also contains earlier screens.
    pub fn asks_how_to_resume(&self) -> bool {
        let i = self.inner.lock().unwrap();
        if !matches!(self.kind, Kind::Claude | Kind::Codex) || i.turns != i.turns_at_start {
            return false;
        }
        let b = match self.ring.lock().unwrap().read(None, 64 << 10) {
            Read::Next(b, _) | Read::Reset(b, _) => b,
        };
        let text = osc::plain(&b);
        match self.kind {
            Kind::Claude => ["Resumethisconversation?", "Resumefullsession", "Resumefromsummary"].iter().any(|cue| text.contains(cue)),
            Kind::Codex => text.contains("Usesessiondirectory(") && text.contains("Usecurrentdirectory("),
            _ => false,
        }
    }

    pub fn stopped(&self) -> bool {
        self.inner.lock().unwrap().live.is_none()
    }

    /// At rest with an empty prompt, and nobody typing. `after`: seconds from its start.
    pub fn settled(&self, after: u64) -> bool {
        self.background() == 0 && self.settled_but_for_background(after)
    }

    /// The same, but what it left running may run on.
    pub fn settled_but_for_background(&self, after: u64) -> bool {
        let i = self.inner.lock().unwrap();
        i.state == State::Live
            && matches!(i.doing, Doing::Idle | Doing::Unknown)
            && i.ready
            && i.draft == 0
            && (self.kind == Kind::Agy || i.asking.is_none())
            && i.started.elapsed().as_secs() >= after
            && i.last_output.elapsed().as_millis() >= 1500
            && i.typed.elapsed().as_secs() >= 3
    }

    /// Whether typing now reaches its prompt although it works: no question, and nobody's text.
    pub fn can_cut_in(&self) -> bool {
        self.inner.lock().unwrap().can_cut_in()
    }

    /// `put`, if that is so at this very moment.
    pub fn put_at_work(&self, d: Vec<u8>) -> Res<bool> {
        let i = self.inner.lock().unwrap();
        if !i.can_cut_in() {
            return Ok(false);
        }
        i.live.as_ref().ok_or("not running")?.input.try_send(d).map(|_| true).map_err(|_| "terminal is not reading input".into())
    }

    /// Text of ours may still be in the box, so nothing else is to be typed there.
    pub fn left_unsent(&self, text: &str) {
        self.inner.lock().unwrap().draft += text.chars().count();
        self.home.touch();
    }

    /// Hands a message to agy, which works on one of ours. `None`: it has no such work.
    pub fn tell_more(&self, text: &str) -> Option<oneshot::Receiver<Took>> {
        let i = self.inner.lock().unwrap();
        let (tell, took) = oneshot::channel();
        i.hosted.as_ref().filter(|_| i.doing == Doing::Working)?.send(Say::More(text.into(), tell)).ok()?;
        Some(took)
    }

    pub fn is_hosted(&self) -> bool {
        self.inner.lock().unwrap().hosted.is_some()
    }

    /// Only type into a ready prompt. Output may echo the paste before Enter.
    pub fn put_at_rest(&self, d: Vec<u8>) -> Res<bool> {
        let i = self.inner.lock().unwrap();
        if i.state != State::Live || !i.ready || !matches!(i.doing, Doing::Idle | Doing::Unknown)
            || i.ask.is_some() || i.asking.is_some() || i.draft > 0 {
            return Ok(false);
        }
        i.live.as_ref().ok_or("not running")?.input.try_send(d).map(|_| true).map_err(|_| "terminal is not reading input".into())
    }

    /// A message of ours goes to agy without a screen. Its progress is shown in place of one.
    pub fn host(&self, job: Job, say: UnboundedSender<Say>) -> Res<()> {
        let mut i = self.inner.lock().unwrap();
        if i.live.is_some() {
            return Err("already running".into());
        }
        self.ring.lock().unwrap().clear();
        i.live = Some(Live { input: sync_channel(1).0, master: None, job });
        i.hosted = Some(say);
        i.state = State::Live;
        i.started = Instant::now();
        i.last_output = Instant::now();
        i.draft = 0;
        i.osc = Osc::default();
        i.mark = 0;
        i.doing = Doing::Working;
        i.background = 0;
        // There is nothing it could ask before it takes the message.
        i.ready = true;
        i.refused = false;
        drop(i);
        self.home.touch();
        Ok(())
    }

    /// `died`: it was to go on, and did not.
    pub fn unhost(&self, died: bool) {
        let mut i = self.inner.lock().unwrap();
        i.hosted = None;
        i.live = None;
        self.ring.lock().unwrap().clear();
        i.ended = crate::quota::now();
        i.state = if died { State::Exited } else { State::Asleep };
        i.background = 0;
        i.ask = None;
        drop(i);
        if died {
            let _ = self.home.events.send((self.id, Happened::Died));
        }
        self.home.touch();
    }

    /// Its screen is back after a message, which was no mere look at it.
    pub fn rejoined(&self) {
        let mut i = self.inner.lock().unwrap();
        i.doing = Doing::Idle;
        i.untouched = false;
        drop(i);
        self.home.touch();
    }

    /// In the middle of something that another agy, starting, could disturb.
    pub fn at_work(&self) -> bool {
        let i = self.inner.lock().unwrap();
        // A turn stopped with Esc may report no end, but a working one is never still for long.
        let turning = i.doing == Doing::Working && i.last_output.elapsed().as_secs() < 60;
        i.state == State::Live && (i.hosted.is_some() || turning || i.doing == Doing::Waiting && i.ready || i.background > 0)
    }

    /// The user's own arguments for this CLI.
    pub fn launch_args(&self) -> Vec<String> {
        self.home.options.lock().unwrap().args.get(&self.kind).cloned().unwrap_or_default()
    }

    /// The folder that gives agy our hooks and servers.
    pub fn agy_folder(&self) -> Res<PathBuf> {
        self.home.agy_folder(self.id, &self.key).map_err(|e| e.to_string())
    }

    /// The MCP servers as ACP wants them named; there agy reads none from that folder.
    pub fn servers(&self) -> serde_json::Value {
        use serde_json::json;
        let h = &self.home;
        let door = |n: &str, more: Vec<serde_json::Value>| {
            let mut headers = vec![json!({"name": "Authorization", "value": format!("Bearer {}", h.mcp_token)})];
            headers.extend(more);
            json!({"type": "http", "name": n, "url": format!("{}/mcp/{n}", h.url), "headers": headers})
        };
        let me = vec![json!({"name": "X-Utatane-Session", "value": self.id.to_string()}), json!({"name": "X-Utatane-Key", "value": self.key})];
        h.servers.iter().map(|n| door(n, vec![])).chain([door("utatane", me)]).collect()
    }

    /// What its hooks and our tools need to find their way back.
    pub fn environment(&self) -> [(&'static str, String); 4] {
        let h = &self.home;
        [("UTATANE_URL", h.url.clone()), ("UTATANE_SESSION", self.id.to_string()), ("UTATANE_KEY", self.key.clone()), ("UTATANE_MCP_TOKEN", h.mcp_token.clone())]
    }

    pub fn has_draft(&self) -> bool {
        self.inner.lock().unwrap().draft > 0
    }

    pub fn background(&self) -> usize {
        self.inner.lock().unwrap().background
    }

    pub fn ended(&self) -> u64 {
        self.inner.lock().unwrap().ended
    }

    pub fn is_trusted(&self) -> bool {
        self.home.trusted.lock().unwrap().contains(&self.cwd)
    }

    pub fn attend(&self) {
        self.inner.lock().unwrap().attended = Some(Instant::now());
    }

    /// Someone is at a screen that shows it. A page merely left open does not count.
    pub fn attended(&self) -> bool {
        self.moved.receiver_count() > 0 && self.inner.lock().unwrap().attended.is_some_and(|t| t.elapsed().as_secs() < 60)
    }

    pub fn name(&self, n: Option<String>) {
        self.inner.lock().unwrap().name = n;
    }

    pub fn named(&self) -> Option<String> {
        self.inner.lock().unwrap().name.clone()
    }

    pub fn title(&self, t: String) {
        let mut i = self.inner.lock().unwrap();
        // What they show before a conversation has a subject.
        if i.title != t && !["claude", "claude code", "codex", "antigravity", "agy"].contains(&t.to_lowercase().as_str()) {
            i.title = t;
            self.home.touch();
        }
    }

    /// `request` is Codex's id for it. Without one, a key in the terminal answers.
    pub fn asks(&self, text: String, plain: bool, request: Option<serde_json::Value>) {
        let mut i = self.inner.lock().unwrap();
        let known = i.ask.as_ref().is_some_and(|a| *a.whole == *text && a.request == request);
        if known {
            return;
        }
        // Codex first says that there is a question and only later what it is.
        let n = match &i.ask {
            Some(a) if a.request.is_none() && request.is_some() => a.n,
            _ => i.asked + 1,
        };
        let new = n != i.asked;
        i.asked = n;
        let mut a = Ask { n, text: String::new(), long: false, whole: "".into(), plain, touched: false, request };
        a.says(&text);
        i.ask = Some(a);
        i.doing = Doing::Waiting;
        if new {
            let _ = self.home.events.send((self.id, Happened::Asks(n)));
        }
        self.home.touch();
    }

    pub fn asked_by(&self, request: &serde_json::Value) -> bool {
        self.inner.lock().unwrap().ask.as_ref().is_some_and(|a| a.request.as_ref() == Some(request))
    }

    /// All of question `n`, for nobody should allow what they cannot read to its end.
    pub fn question(&self, n: u32) -> Option<Arc<str>> {
        self.inner.lock().unwrap().ask.as_ref().filter(|a| a.n == n).map(|a| a.whole.clone())
    }

    /// The user's own answer to question `n`. Returns the request to answer for Codex.
    pub fn answer(&self, n: u32, allow: bool) -> Res<Option<serde_json::Value>> {
        let mut i = self.inner.lock().unwrap();
        let a = i.ask.clone().filter(|a| a.n == n).ok_or("この確認はもう終わっています")?;
        if !a.plain {
            return Err("端末を開いて答えてください".into());
        }
        let request = match (&i.hosted, a.request) {
            (Some(h), Some(r)) => {
                let _ = h.send(Say::Answer(r, allow));
                i.ask = None;
                i.doing = Doing::Working;
                return Ok(None);
            }
            (_, r) => r,
        };
        if request.is_none() {
            let l = i.live.as_ref().ok_or("not running")?;
            l.input.try_send(if allow { b"\r".to_vec() } else { b"\x1b".to_vec() }).map_err(|_| "terminal is not reading input")?;
        }
        i.ask = None;
        i.asking = None;
        i.doing = if allow || request.is_some() { Doing::Working } else { Doing::Idle };
        Ok(request)
    }

    pub fn info(&self) -> Info {
        let i = self.inner.lock().unwrap();
        Info {
            id: self.id,
            project: self.project,
            kind: self.kind,
            title: i.name.clone().unwrap_or_else(|| i.title.clone()),
            ask: i.ask.clone(),
            cwd: self.cwd.display().to_string(),
            state: i.state,
            doing: i.doing,
            background: i.background,
            draft: self.kind != Kind::Shell && i.draft > 0,
            conversation: i.native.clone(),
            hosted: i.hosted.is_some(),
            quiet_s: i.last_output.elapsed().as_secs(),
            answered: i.answered,
        }
    }

    pub fn is_live(&self) -> bool {
        self.inner.lock().unwrap().state == State::Live
    }

    pub fn conversation(&self) -> Option<String> {
        self.inner.lock().unwrap().native.clone()
    }

    pub fn is(&self, conversation: &str) -> bool {
        self.inner.lock().unwrap().native.as_deref() == Some(conversation)
    }

    pub fn typed(&self) -> Instant {
        self.inner.lock().unwrap().typed
    }

    pub fn converse(&self, id: &str) {
        let mut i = self.inner.lock().unwrap();
        i.opened();
        if i.native.as_deref() != Some(id) {
            i.native = Some(id.into());
            i.spoken = false;
            i.title.clear();
            self.home.touch();
        }
    }

    pub fn does(&self, d: Doing, background: usize) {
        self.inner.lock().unwrap().set(d, background);
        self.home.touch();
    }

    /// Its turn is over, by itself and not by the user stopping it.
    pub fn done(&self, background: usize, said: String) {
        let mut i = self.inner.lock().unwrap();
        let was = i.doing;
        i.set(Doing::Idle, background);
        if matches!(was, Doing::Working | Doing::Waiting) {
            i.answered = crate::quota::now();
            let _ = self.home.events.send((self.id, Happened::Done(said)));
        }
        self.home.touch();
    }

    /// Claude says that it is about to ask, and never that a hook has answered. Its title
    /// turns again within half a second then, so a second tells the two apart.
    fn may_ask(self: &Arc<Self>, m: &serde_json::Value, text: String, plain: bool) {
        let now = Instant::now();
        let alone = {
            let mut i = self.inner.lock().unwrap();
            // Of two at once the screen shows one, and we cannot tell which.
            let alone = i.asking.is_none();
            i.asking = Some((now, wanted(m), m["agent_id"].is_string()));
            alone
        };
        let me = self.clone();
        thread(move || {
            std::thread::sleep(std::time::Duration::from_millis(1000));
            if me.inner.lock().unwrap().asking.as_ref().is_some_and(|a| a.0 == now) {
                me.asks(text, plain && alone, None);
            }
        });
    }

    /// Claude's title turns, so no question is on its screen, or no longer.
    fn turning(&self) {
        let mut i = self.inner.lock().unwrap();
        // One just before the question may still be on its way.
        if i.asking.as_ref().is_some_and(|a| a.0.elapsed().as_millis() > 200) {
            let left = i.background;
            i.set(Doing::Working, left);
            self.home.touch();
        }
    }

    /// An event from Claude or agy, in the CLI's own words.
    pub fn event(self: &Arc<Self>, m: &serde_json::Value) {
        if let Some(id) = m["session_id"].as_str().or(m["conversationId"].as_str()) {
            self.converse(id);
        }
        let (hosted, was, background) = {
            let mut i = self.inner.lock().unwrap();
            i.opened();
            // Claude reports background tasks at Stop, not midway through a turn.
            let left = if self.kind == Kind::Claude { i.background } else { 0 };
            (i.hosted.is_some(), i.doing, left)
        };
        let count = |k: &str| m[k].as_array().map_or(0, |a| a.len());
        match m["hook_event_name"].as_str().or(m["hookEventName"].as_str()).unwrap_or("") {
            "UserPromptSubmit" => {
                self.inner.lock().unwrap().prompts += 1;
                self.does(Doing::Working, background)
            }
            "Interrupt" => self.does(Doing::Idle, background),
            // A limit reached, or the service failing.
            "StopFailure" => {
                self.inner.lock().unwrap().broke_off = true;
                self.done(0, m["last_assistant_message"].as_str().unwrap_or("エラーで止まりました").into());
            }
            // Another tool may end while the question stands.
            "PostToolUse" | "PostToolUseFailure" => {
                let same = self.inner.lock().unwrap().asking.as_ref().is_some_and(|a| a.1 == wanted(m));
                if same || was == Doing::Waiting && self.inner.lock().unwrap().asking.is_none() {
                    self.does(Doing::Working, background);
                }
            }
            "PermissionRequest" => {
                let (tool, input) = (m["tool_name"].as_str().unwrap_or(""), &m["tool_input"]);
                let detail = ["command", "file_path", "url", "description"].iter().find_map(|k| input[k].as_str());
                // These two offer choices, so a yes would pick one of them blindly.
                let plain = !["AskUserQuestion", "ExitPlanMode"].contains(&tool);
                let what = if plain { tool } else { "質問への回答" };
                self.may_ask(m, format!("{what}: {}", detail.map_or_else(|| input.to_string(), str::to_string)), plain)
            }
            "Stop" => {
                // A subagent's question outlives the turn that started it.
                if was == Doing::Waiting && self.inner.lock().unwrap().asking.as_ref().is_some_and(|a| a.2) {
                    return;
                }
                let left = count("background_tasks") + count("session_crons") + usize::from(m["fullyIdle"] == false);
                // The end itself is told over ACP, but not what still runs.
                if hosted {
                    self.inner.lock().unwrap().background = left;
                    return;
                }
                self.done(left, m["last_assistant_message"].as_str().unwrap_or("").into())
            }
            _ => {}
        }
    }

    fn command(&self, native: Option<&str>, codex: Option<Address>) -> Res<CommandBuilder> {
        let h = &self.home;
        let resume_cwd = codex.as_ref().is_some_and(|a| a.resume_cwd);
        let mut c = match self.kind {
            Kind::Shell => {
                // PowerShell 7 where there is one, or else the one that comes with Windows.
                let mut c = CommandBuilder::new(if installed("pwsh.exe").is_ok() { "pwsh.exe" } else { "powershell.exe" });
                c.arg("-NoLogo");
                c
            }
            Kind::Claude => {
                let mut c = CommandBuilder::new(locate("claude.exe")?);
                // `--resume` refuses an id with no transcript yet.
                let id = native.ok_or("no id")?;
                c.args([if crate::talk::find(Kind::Claude, id).is_some() { "--resume" } else { "--session-id" }, id]);
                c.arg("--settings");
                c.arg(h.data.join("claude-settings.json"));
                c.arg("--mcp-config");
                c.arg(h.data.join("claude-mcp.json"));
                c
            }
            Kind::Codex => {
                let a = codex.ok_or("no codex server")?;
                let mut c = CommandBuilder::new(crate::codex::program());
                if let Some(id) = native {
                    c.args(["resume", id]);
                }
                c.args(["--remote", &a.url, "--remote-auth-token-env", "UTATANE_CODEX_TOKEN", "-C"]);
                c.arg(&self.cwd);
                c.env("UTATANE_CODEX_TOKEN", a.token);
                // `codex::update` sees to it instead.
                if h.options.lock().unwrap().consent {
                    c.args(["-c", "check_for_update_on_startup=false"]);
                }
                c
            }
            Kind::Agy => {
                let mut c = CommandBuilder::new(agy()?);
                // Its hooks need this process's environment, which a shared server lacks.
                c.arg("--no-server");
                if let Some(id) = native {
                    c.args(["--conversation", id]);
                }
                c.arg("--add-dir");
                c.arg(self.agy_folder()?);
                c.env("AGY_CLI_OSC7501", "on");
                c
            }
        };
        if let Some(more) = h.options.lock().unwrap().args.get(&self.kind) {
            c.args(more);
        }
        if self.kind == Kind::Codex && native.is_some() && resume_cwd {
            c.args(["-c", r#"tui.resume_cwd="current""#]);
        }
        c.cwd(&self.cwd);
        // It would otherwise ask whether to go on from a summary, and lose the rest.
        c.env("CLAUDE_CODE_RESUME_TOKEN_THRESHOLD", "1000000000");
        c.env("CLAUDE_CODE_RESUME_THRESHOLD_MINUTES", "1000000000");
        c.env("TERM", "xterm-256color");
        c.env("COLORTERM", "truecolor");
        for (k, v) in self.environment() {
            c.env(k, v);
        }
        // Set when the core itself was started from inside an agent.
        for k in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SSE_PORT"] {
            c.env_remove(k);
        }
        Ok(c)
    }

    fn spawn(self: &Arc<Self>, codex: Option<Address>) -> Res<()> {
        let mut i = self.inner.lock().unwrap();
        if i.live.is_some() {
            return Ok(());
        }
        if self.kind == Kind::Codex && !i.spoken {
            i.native = None;
        }
        let command = self.command(i.native.as_deref(), codex)?;
        let pair = native_pty_system().openpty(i.size).map_err(|e| e.to_string())?;
        let mut child = pair.slave.spawn_command(command).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let job = match child.process_id().ok_or("no pid".to_string()).and_then(Job::holding) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        // The new CLI redraws the conversation itself.
        self.ring.lock().unwrap().clear();
        let (input, rx) = sync_channel::<Vec<u8>>(64);
        // ConPTY opens by asking for the cursor and blocks until answered, and at
        // that point no browser is attached to do it.
        input.send(b"\x1b[1;1R".to_vec()).ok();
        thread(move || {
            while let Ok(b) = rx.recv() {
                if writer.write_all(&b).and_then(|_| writer.flush()).is_err() {
                    break;
                }
            }
        });
        let me = self.clone();
        thread(move || {
            let mut b = vec![0u8; 16 * 1024];
            let mut first = true;
            while let Ok(n) = reader.read(&mut b) {
                if n == 0 {
                    break;
                }
                let mut d = &b[..n];
                if std::mem::take(&mut first) {
                    d = d.strip_prefix(b"\x1b[6n").unwrap_or(d);
                }
                me.output(d);
            }
            // A wake may already have put fresh output in the ring.
            let i = me.inner.lock().unwrap();
            if i.live.is_none() {
                me.ring.lock().unwrap().clear();
            }
        });
        let me = self.clone();
        thread(move || {
            let clean = child.wait().is_ok_and(|s| s.success());
            let live = {
                let mut i = me.inner.lock().unwrap();
                if i.state == State::Live {
                    i.state = State::Exited;
                    i.refused = !i.ready;
                    if !clean && me.kind != Kind::Shell {
                        let _ = me.home.events.send((me.id, Happened::Died));
                    }
                }
                i.ask = None;
                i.asking = None;
                i.background = 0;
                i.ended = crate::quota::now();
                i.live.take()
            };
            me.home.touch();
            // Closing the pseudoconsole waits for the reader, so never under the lock.
            drop(live);
        });
        i.live = Some(Live { input, master: Some(pair.master), job });
        i.state = State::Live;
        i.started = Instant::now();
        i.untouched = i.spoken;
        i.turns_at_start = i.turns;
        // A thread that is being reopened announces nothing.
        i.ready = self.kind == Kind::Codex && i.native.is_some();
        i.refused = false;
        i.last_output = Instant::now();
        i.doing = Doing::Unknown;
        i.background = 0;
        i.draft = 0;
        i.broke_off = false;
        i.osc = Osc::default();
        i.mark = 0;
        self.home.touch();
        Ok(())
    }

    /// agy has written the whole command to its record before it asks.
    fn complete(self: &Arc<Self>, short: String) {
        let me = self.clone();
        thread(move || {
            for _ in 0..12 {
                let full = me.conversation().and_then(|c| crate::talk::asked(&c, &short));
                {
                    let mut i = me.inner.lock().unwrap();
                    let Some(a) = i.ask.as_mut().filter(|a| *a.whole == *short && !a.touched) else { return };
                    if let Some(f) = full {
                        a.plain = true;
                        a.says(&f);
                        me.home.touch();
                        return;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        });
    }

    /// The CLI said something about itself, in-band.
    fn told(self: &Arc<Self>, b: &[u8]) {
        if self.kind == Kind::Claude {
            if osc::turns(b) {
                self.turning();
            }
            if let Some(t) = osc::title(b) {
                self.title(t);
            }
        }
        if self.kind != Kind::Agy {
            return;
        }
        if let Some(t) = osc::text(b, "title") {
            self.title(t);
        }
        let state = osc::field(b, "state");
        // It is "blocked" too while it asks whether to sign in or to trust the folder.
        if matches!(state.as_deref(), Some("idle" | "working" | "done")) {
            self.inner.lock().unwrap().opened();
            self.home.trusted.lock().unwrap().insert(self.cwd.clone());
        }
        match state.as_deref() {
            Some("working") => self.does(Doing::Working, 0),
            Some("blocked") if osc::field(b, "kind").as_deref() == Some("permission") => {
                let t = osc::text(b, "msg").unwrap_or_default();
                // It shortens long commands. Nobody should allow what they cannot read.
                let whole = !t.ends_with('…') && !t.is_empty();
                // One from before it takes messages is about the folder, which it does not name.
                let ready = self.is_ready();
                self.asks(t.clone(), whole && ready, None);
                if t.ends_with('…') {
                    self.complete(t);
                }
            }
            Some("done") => {
                let left = self.inner.lock().unwrap().background;
                self.done(left, osc::text(b, "msg").unwrap_or_default())
            }
            Some("idle") => {
                let left = self.inner.lock().unwrap().background;
                self.does(Doing::Idle, left)
            }
            _ => {}
        }
    }

    pub fn output(self: &Arc<Self>, d: &[u8]) {
        let mut told = vec![];
        let end = {
            let mut r = self.ring.lock().unwrap();
            r.push(d);
            r.end()
        };
        {
            let mut i = self.inner.lock().unwrap();
            // Codex at rest sends an empty update every few seconds. That is no work.
            if osc::shows(d, &mut i.mark) {
                i.last_output = Instant::now();
            }
            i.osc.feed(d, |b| told.push(b.to_vec()));
        }
        for b in told {
            self.told(&b);
        }
        self.moved.send_replace(end);
    }

    pub fn write(&self, d: Vec<u8>) -> Res<()> {
        let mut i = self.inner.lock().unwrap();
        if let Some(h) = i.hosted.clone() {
            // The screen is ours, and these keys are all it takes.
            let typing = i.typed.elapsed().as_secs() < 1;
            let request = i.ask.as_ref().and_then(|a| a.request.clone());
            i.attended = Some(Instant::now());
            if !terminal_reply(&d) {
                i.typed = Instant::now();
            }
            match (d.as_slice(), request) {
                (b"\x1b" | b"\x03", _) => drop(h.send(Say::Stop)),
                (b"1" | b"2", Some(r)) if !typing => {
                    i.ask = None;
                    i.doing = Doing::Working;
                    let _ = h.send(Say::Answer(r, d == b"1"));
                }
                _ => {}
            }
            self.home.touch();
            return Ok(());
        }
        // A lone escape sequence is a key or the terminal's own reply, not text.
        if d.first() != Some(&0x1b) || d.starts_with(b"\x1b[200~") {
            i.typed = Instant::now();
            i.untouched = false;
            // An answer to a question is no text either.
            let answer = i.ask.is_some() || i.asking.is_some();
            i.draft = match d.last() {
                Some(b'\r' | 0x03 | 0x15) => 0,
                Some(0x7f | 0x08) => i.draft.saturating_sub(d.len()),
                _ if answer => i.draft,
                _ => i.draft + String::from_utf8_lossy(&d).chars().filter(|c| !c.is_control()).count(),
            };
        }
        i.attended = Some(Instant::now());
        // Claude's permission selection stays put on an SGR wheel event.
        let claude_mouse = self.kind == Kind::Claude && d.starts_with(SGR_MOUSE);
        if self.kind != Kind::Codex && (claude_mouse || !terminal_reply(&d))
            && !(claude_mouse && sgr_wheel_only(&d))
        {
            if let Some(a) = &mut i.ask {
                // The selection may have moved, so a button could now mean something else.
                a.plain = false;
                a.touched = true;
                if d == b"\x1b" {
                    i.ask = None;
                    i.asking = None;
                    i.doing = Doing::Idle;
                }
                self.home.touch();
            }
        }
        let l = i.live.as_ref().ok_or("not running")?;
        l.input.try_send(d).map_err(|_| "terminal is not reading input".into())
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if !(2..=1000).contains(&cols) || !(2..=1000).contains(&rows) {
            return;
        }
        let mut i = self.inner.lock().unwrap();
        if (i.size.cols, i.size.rows) == (cols, rows) {
            return;
        }
        i.size.cols = cols;
        i.size.rows = rows;
        if let Some(l) = &i.live {
            let _ = l.master.as_ref().map(|m| m.resize(i.size));
        }
    }

    pub fn sleep(&self) -> Res<()> {
        if self.kind == Kind::Shell {
            return Err("シェルは休眠できません".into());
        }
        self.sleep_with(&mut self.inner.lock().unwrap())
    }

    /// Timed sends may need a fresh prompt, but only an unattended one.
    pub fn prepare_delivery(&self, timed: bool, now: bool) -> bool {
        let mut i = self.inner.lock().unwrap();
        let restart = timed && (self.kind == Kind::Codex || i.background == 0 || i.broke_off) || now && i.broke_off;
        if i.state != State::Live || !restart {
            return true;
        }
        if i.ask.is_some() || i.asking.is_some() || i.doing == Doing::Waiting
            || i.doing == Doing::Working && (self.kind == Kind::Codex || i.last_output.elapsed().as_secs() < 60) {
            return false;
        }
        self.sleep_with(&mut i).is_ok()
    }

    fn sleep_with(&self, i: &mut Inner) -> Res<()> {
        if i.live.is_none() {
            return Err("動いていません".into());
        }
        if i.draft > 0 {
            return Err("書きかけの文があるので、休眠しません".into());
        }
        if i.doing == Doing::Waiting && !i.ready {
            return Err("回答待ちなので、休眠しません".into());
        }
        if i.hosted.is_some() {
            return Err("作業中なので、休眠しません".into());
        }
        // Codex works on in its server, with or without a screen.
        if self.kind != Kind::Codex {
            let quiet = i.last_output.elapsed().as_secs();
            // A turn stopped with Esc reports no end. A working agent animates its
            // spinner, so a long silence settles it.
            let need = match i.doing {
                Doing::Working => 60,
                Doing::Idle => 0,
                _ => 5,
            };
            if i.doing == Doing::Waiting {
                return Err("回答待ちなので、休眠しません".into());
            }
            if i.background > 0 {
                return Err(format!("裏の作業が{}件あるので、休眠しません", i.background));
            }
            if quiet < need {
                return Err("作業中なので、休眠しません".into());
            }
        }
        i.state = State::Asleep;
        i.background = 0;
        if let Some(l) = &i.live {
            l.job.kill();
        }
        self.home.touch();
        Ok(())
    }

    pub fn wake(self: &Arc<Self>, codex: Option<Address>) -> Res<()> {
        {
            let i = self.inner.lock().unwrap();
            if i.live.is_some() {
                return if i.state == State::Live { Ok(()) } else { Err("still stopping".into()) };
            }
        }
        self.spawn(codex)
    }

    pub fn kill(&self) {
        if let Some(l) = &self.inner.lock().unwrap().live {
            l.job.kill();
        }
    }
}

fn wanted(m: &serde_json::Value) -> String {
    format!("{} {}", m["tool_name"], m["tool_input"])
}

const SGR_MOUSE: &[u8] = b"\x1b[<";

fn sgr_wheel_only(mut input: &[u8]) -> bool {
    if input.is_empty() {
        return false;
    }
    let digits = |field: &&[u8]| !field.is_empty() && field.iter().all(u8::is_ascii_digit);
    while let Some(report) = input.strip_prefix(SGR_MOUSE) {
        let Some(end) = memchr::memchr(b'M', report) else { return false };
        let mut fields = report[..end].split(|&b| b == b';');
        let Some(button) = fields.next().filter(digits).and_then(|b| std::str::from_utf8(b).ok()) else { return false };
        let Ok(button) = button.parse::<u8>() else { return false };
        if !matches!(button & !(4 | 8 | 16), 64 | 65)
            || fields.next().filter(digits).is_none()
            || fields.next().filter(digits).is_none()
            || fields.next().is_some()
        {
            return false;
        }
        input = &report[end + 1..];
    }
    input.is_empty()
}

/// The terminal page answering a query, not a person typing.
fn terminal_reply(d: &[u8]) -> bool {
    d.starts_with(b"\x1b[") && matches!(d.last(), Some(b'c' | b'n' | b'R' | b'I' | b'O' | b'y' | b'u')) || d.starts_with(b"\x1b]") || d.starts_with(b"\x1bP")
}

/// Memory Windows can hand out without swapping.
pub fn free_mb() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of_val(&m) as u32;
        // Unknown must not look like short.
        if GlobalMemoryStatusEx(&mut m) == 0 { u64::MAX } else { m.ullAvailPhys >> 20 }
    }
}

/// How busy the whole PC was since the last time somebody asked.
#[derive(Default)]
pub struct Cpu(Mutex<(u64, u64, u64)>);

impl Cpu {
    pub fn percent(&self) -> u64 {
        use windows_sys::Win32::Foundation::FILETIME;
        let mut t: [FILETIME; 3] = unsafe { std::mem::zeroed() };
        let [idle, kernel, user] = &mut t;
        if unsafe { GetSystemTimes(idle, kernel, user) } == 0 {
            return 0;
        }
        let n = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        // The kernel's time includes the idle time.
        let (idle, all) = (n(&t[0]), n(&t[1]) + n(&t[2]));
        let mut was = self.0.lock().unwrap();
        // Two screens asking at once would each measure too short a moment.
        let past = all.saturating_sub(was.1);
        if past > 10_000_000 {
            let share = 100 - (idle.saturating_sub(was.0) * 100 / past).min(100);
            *was = (idle, all, share);
        }
        was.2
    }
}

pub fn private_mb(pid: u32) -> u64 {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() { return 0; }
        let bytes = private_bytes(p);
        CloseHandle(p);
        bytes >> 20
    }
}

pub fn private_bytes(p: HANDLE) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        let ok = GetProcessMemoryInfo(p, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, std::mem::size_of_val(&m) as u32);
        if ok == 0 { 0 } else { m.PrivateUsage as u64 }
    }
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("os randomness");
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn uuid4() -> String {
    let mut b = random::<16>();
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// Owns a session's whole process tree. Closing the handle, including by this
/// process dying, ends the tree.
pub struct Job(HANDLE);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    pub fn holding(pid: u32) -> Res<Self> {
        unsafe {
            let job = Job(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
            if job.0.is_null() {
                return Err("CreateJobObject failed".into());
            }
            let mut l: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            l.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &l as *const _ as *const _,
                std::mem::size_of_val(&l) as u32,
            );
            let p = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            let ok = set != 0 && !p.is_null() && AssignProcessToJobObject(job.0, p) != 0;
            if !p.is_null() {
                CloseHandle(p);
            }
            if ok {
                Ok(job)
            } else {
                Err("could not contain the process".into())
            }
        }
    }

    /// What all of its processes have to themselves, in MB.
    pub fn mb(&self) -> u64 {
        #[repr(C)]
        struct List {
            assigned: u32,
            listed: u32,
            ids: [usize; 256],
        }
        unsafe {
            let mut l: List = std::mem::zeroed();
            QueryInformationJobObject(self.0, JobObjectBasicProcessIdList, &mut l as *mut _ as *mut _, std::mem::size_of_val(&l) as u32, std::ptr::null_mut());
            l.ids[..(l.listed as usize).min(256)].iter().map(|p| private_mb(*p as u32)).sum()
        }
    }

    pub fn kill(&self) {
        unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claude() -> Arc<Session> {
        let home = Home { url: String::new(), data: PathBuf::new(), mcp_token: String::new(), servers: vec![], options: Default::default(), changed: watch::channel(0).0, events: tokio::sync::mpsc::unbounded_channel().0, trusted: Default::default() };
        let s = Session::asleep(Saved::of(1, 1, Kind::Claude, PathBuf::new(), String::new(), None, "x".into()), 1024, Arc::new(home));
        s.event(&json!({"hook_event_name": "UserPromptSubmit"}));
        s
    }
    fn tool(s: &Arc<Session>, event: &str, command: &str, agent: Option<&str>) {
        s.event(&json!({"hook_event_name": event, "tool_name": "Bash", "tool_input": {"command": command}, "agent_id": agent}));
    }
    fn wait(ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    #[test]
    fn text_taken_back_is_not_unsent() {
        let s = claude();
        s.event(&json!({"hook_event_name": "Stop"}));
        s.inner.lock().unwrap().state = State::Live;
        let key = |k: &str| drop(s.write(k.as_bytes().to_vec()));
        key("あ");
        key("bc");
        key("\x7f");
        key("\x7f");
        assert_eq!(s.busy(), Some("未送信の文"));
        key("\x7f");
        assert_eq!(s.busy(), None);
        key("\x1b[200~two words\x1b[201~");
        key("\x7f");
        assert_eq!(s.busy(), Some("未送信の文"));
        key("\x15");
        assert_eq!(s.busy(), None);
        // Choosing by a number leaves nothing behind.
        s.asks("?".into(), true, None);
        key("1");
        s.does(Doing::Idle, 0);
        assert_eq!(s.busy(), None);
    }

    fn write_during_ask(kind: Kind, input: &[u8], plain: bool) {
        let base = claude();
        let s = if kind == Kind::Claude {
            base
        } else {
            Session::asleep(Saved::of(2, 1, kind, PathBuf::new(), String::new(), None, "x".into()), 1024, base.home.clone())
        };
        let (send, recv) = sync_channel(1);
        {
            let mut i = s.inner.lock().unwrap();
            i.state = State::Live;
            i.attended = None;
            i.live = Some(Live { input: send, master: None, job: Job(std::ptr::null_mut()) });
        }
        s.asks("?".into(), true, None);
        s.write(input.to_vec()).unwrap();
        assert_eq!(recv.try_recv().unwrap(), input);
        let i = s.inner.lock().unwrap();
        assert!(i.attended.is_some());
        let a = i.ask.as_ref().unwrap();
        assert_eq!((a.plain, a.touched), (plain, !plain));
    }

    #[test]
    fn sgr_wheel_keeps_claudes_answer_buttons() {
        write_during_ask(Kind::Claude, b"\x1b[<64;12;5M\x1b[<93;3;4M", true);
        write_during_ask(Kind::Agy, b"\x1b[<65;12;5M", false);
    }

    #[test]
    fn other_input_still_hides_claudes_answer_buttons() {
        for input in [
            b"\x1b[A".as_slice(),
            b"\x1b[<0;12;5M",
            b"\x1b[<32;12;5M",
            b"\x1b[M\x60!!",
            b"\x1b[<64;12;5m",
            b"\x1b[<64;;5M",
            b"\x1b[<+64;12;5M",
            b"\x1b[<64;12;5M\x1b[A",
            b"\x1b[<64;12;5Mc",
            b"x",
        ] {
            write_during_ask(Kind::Claude, input, false);
        }
    }

    // The order of events in these is as recorded from Claude Code 2.1.352.
    #[test]
    fn a_question_a_hook_answered_is_never_shown() {
        let s = claude();
        tool(&s, "PermissionRequest", "long", None);
        s.told("0;✳ x".as_bytes());
        wait(400);
        s.told("0;◐ x".as_bytes());
        wait(900);
        assert!(s.info().ask.is_none() && s.info().doing == Doing::Working);
    }

    #[test]
    fn one_answered_later_goes_when_the_title_turns() {
        let s = claude();
        tool(&s, "PermissionRequest", "long", None);
        s.told("0;✳ x".as_bytes());
        wait(1200);
        assert!(s.info().ask.is_some_and(|a| a.plain) && s.info().doing == Doing::Waiting);
        s.told("0;◐ x".as_bytes());
        assert!(s.info().ask.is_none() && s.info().doing == Doing::Working);
    }

    #[test]
    fn a_real_one_outlives_other_work() {
        let s = claude();
        tool(&s, "PermissionRequest", "theirs", Some("a1"));
        s.told("0;✳ x".as_bytes());
        wait(1200);
        tool(&s, "PostToolUse", "mine", None);
        s.event(&json!({"hook_event_name": "Stop"}));
        assert!(s.info().ask.is_some() && s.info().doing == Doing::Waiting);
        // Without a title to go by, the end of the tool itself will do.
        tool(&s, "PostToolUse", "theirs", Some("a1"));
        assert!(s.info().ask.is_none());
    }

    // As recorded from agy 1.6.4 in a folder new to it.
    #[test]
    fn a_folder_is_trusted_only_past_the_question() {
        let s = claude();
        let home = s.home.clone();
        let s = Session::asleep(Saved::of(2, 1, Kind::Agy, "C:\\new".into(), String::new(), None, "x".into()), 1024, home);
        s.told(b"7501;state=blocked:kind=auth:app=antigravity:msg=U2lnbiBpbiByZXF1aXJlZA==");
        s.told(b"7501;state=blocked:kind=permission:app=antigravity:msg=VHJ1c3QgdGhpcyBmb2xkZXI/");
        assert!(!s.is_trusted() && !s.is_ready() && s.info().ask.is_some_and(|a| !a.plain));
        s.told(b"7501;state=idle:app=antigravity");
        assert!(s.is_trusted() && s.is_ready() && s.info().ask.is_none() && s.info().doing == Doing::Idle);
        // Once it takes messages, a question is about what it does.
        s.told(b"7501;state=blocked:kind=permission:app=antigravity:msg=bHM=");
        assert!(s.info().ask.is_some_and(|a| a.plain));
    }

    #[test]
    fn a_long_question_has_buttons_and_can_be_read_to_its_end() {
        let s = claude();
        let long = format!("{}終わり", "あ".repeat(5000));
        s.asks(long.clone(), true, Some(json!(1)));
        let a = s.info().ask.unwrap();
        assert!(a.plain && a.long && a.text.chars().count() == 4000);
        assert_eq!(s.question(a.n).as_deref(), Some(&*long));
        assert!(s.question(a.n + 1).is_none());
        // Another one that only ends differently is another one.
        s.asks(format!("{long}。"), true, Some(json!(1)));
        assert_eq!(s.info().ask.unwrap().n, a.n + 1);
        s.asks("short".into(), true, Some(json!(2)));
        assert!(s.info().ask.is_some_and(|a| a.plain && !a.long));
    }

    #[test]
    fn a_missing_program_is_named() {
        assert!(installed("cmd.exe").is_ok());
        assert!(installed("no-such-cli.exe").unwrap_err().contains("no-such-cli.exe"));
    }

    #[test]
    fn two_at_once_are_answered_in_the_terminal() {
        let s = claude();
        tool(&s, "PermissionRequest", "one", Some("a1"));
        tool(&s, "PermissionRequest", "two", Some("a2"));
        wait(1200);
        assert!(s.info().ask.is_some_and(|a| !a.plain));
    }
}
