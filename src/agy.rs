//! Messages of ours to agy, over `agy acp`: one of the ways Google documents for a
//! program to go on with a conversation. Nothing is typed into agy's own screen, which
//! is closed first and opened again afterwards. One process per message.
use crate::queue::Queued;
use crate::session::{missing, Doing, Job, Kind, Say, Session};
use crate::store::App;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc::UnboundedReceiver, oneshot};

const PROMPT: u64 = 9;

/// Whether an agy other than `but` is in the middle of something. One that starts then
/// may take it over (google-antigravity/antigravity-cli#1884).
pub fn at_work(app: &App, but: Option<u32>) -> bool {
    app.sessions.lock().unwrap().values().any(|s| s.kind == Kind::Agy && Some(s.id) != but && s.at_work())
}

/// `false`: not now, try again later.
pub async fn send(app: &Arc<App>, s: &Arc<Session>, q: &Queued) -> Result<bool, String> {
    let Ok(one) = app.asking_agy.try_lock() else { return Ok(false) };
    if at_work(app, Some(s.id)) {
        return Ok(false);
    }
    let open = s.is_live();
    if !s.is_trusted() && !past_its_question(s).await? {
        return Ok(false);
    }
    if s.is_live() {
        // A CLI stopped by a limit may be showing a menu, and so never settle.
        if q.at.is_none() && !s.settled(3) || s.sleep().is_err() {
            return Ok(false);
        }
        for _ in 0..50 {
            if s.stopped() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    } else if s.conversation().is_some_and(|c| crate::talk::elsewhere(Kind::Agy, &c, Some(s.ended()))) {
        return Err("別の画面で開いたままのようです。閉じてから、もう一度送ってください".into());
    }
    let r = begin(app, s, q, open).await;
    drop(one);
    if !matches!(r, Ok(true)) {
        rejoin(app, s, open).await;
    }
    // Taken back meanwhile, so there is nothing to try again.
    r.map(|_| true)
}

/// Without a screen agy does not ask whether to trust a folder. So in one that is new
/// its screen comes first, and the question is left to the user.
async fn past_its_question(s: &Arc<Session>) -> Result<bool, String> {
    if !s.is_live() {
        let me = s.clone();
        tokio::task::spawn_blocking(move || me.wake(None)).await.map_err(|e| e.to_string())??;
    }
    for _ in 0..120 {
        if s.is_trusted() && s.settled(3) || !s.is_live() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if s.is_live() && !s.is_ready() {
        return Err("起動時の質問が出ています。端末で答えてから、もう一度送ってください".into());
    }
    Ok(s.is_trusted())
}

/// The screen again, for whoever had it open or is looking.
async fn rejoin(app: &Arc<App>, s: &Arc<Session>, open: bool) {
    let _one = app.asking_agy.lock().await;
    let now = crate::quota::now();
    let more = app.queue.lock().unwrap().iter().any(|q| q.session == s.id && q.failed.is_none() && !q.sending && q.at.is_none_or(|t| t <= now));
    if app.session(s.id).is_none() || !(open || s.moved.receiver_count() > 0) || more || at_work(app, Some(s.id)) {
        return;
    }
    let me = s.clone();
    if let Ok(Ok(())) = tokio::task::spawn_blocking(move || me.wake(None)).await {
        s.rejoined();
    }
}

struct Question {
    id: Value,
    text: String,
    allow: Option<Value>,
    deny: Option<Value>,
}

struct Turn {
    s: Arc<Session>,
    child: Child,
    to: Option<ChildStdin>,
    from: Lines<BufReader<ChildStdout>>,
    heard: UnboundedReceiver<Say>,
    /// agy's id for the conversation.
    id: String,
    /// Told once it is seen to have started, or why it did not.
    began: Option<oneshot::Sender<Result<(), String>>>,
    questions: Vec<Question>,
    /// What it said since its last tool, and which message that belongs to.
    said: String,
    message: Value,
}

/// `Ok(false)`: the user took the message back in time.
async fn begin(app: &Arc<App>, s: &Arc<Session>, q: &Queued, open: bool) -> Result<bool, String> {
    let own = s.launch_args();
    let mut t = Turn::start(s, &own)?;
    let ready = t.greet(&own).await;
    let wanted = ready.and_then(|()| {
        if matches!(t.heard.try_recv(), Ok(Say::Stop)) {
            return Err("送る前に止めました".to_string());
        }
        let mut all = app.queue.lock().unwrap();
        Ok(all.iter_mut().find(|x| x.n == q.n).map(|x| x.sending = true).is_some())
    });
    if !matches!(wanted, Ok(true)) {
        t.close().await;
        s.unhost(false);
        return wanted;
    }
    s.does(Doing::Working, 0);
    t.show(&format!("\x1b[2mUtatane から送信（Esc で止める）\x1b[0m\n\n\x1b[1m> {}\x1b[0m\n\n", plain(&q.text)));
    let (tell, began) = oneshot::channel();
    t.began = Some(tell);
    let prompt = json!({"sessionId": t.id, "prompt": [{"type": "text", "text": q.text}]});
    t.tell(json!({"id": PROMPT, "method": "session/prompt", "params": prompt})).await;
    let (app, s) = (app.clone(), s.clone());
    tokio::spawn(async move {
        let failed = t.work().await;
        t.close().await;
        let never = failed.as_ref().is_some_and(|_| t.began.is_some());
        s.unhost(failed.is_some() && !never);
        match (failed, t.began.take()) {
            // `send` opens the screen again.
            (Some(e), Some(b)) => drop(b.send(Err(e))),
            (Some(e), None) => crate::log(&format!("agy: {e}")),
            (None, b) => {
                if let Some(b) = b {
                    let _ = b.send(Ok(()));
                }
                rejoin(&app, &s, open).await;
            }
        }
    });
    began.await.unwrap_or_else(|_| Err("Antigravity が途中で終わりました".into())).map(|()| true)
}

/// Text for the terminal, without anything that would steer it.
fn plain(t: &str) -> String {
    t.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

fn why(e: &Value) -> String {
    let m = e["message"].as_str().unwrap_or("理由は不明です");
    match e["code"].as_i64() {
        Some(-32000) => "Antigravity にサインインしてから、もう一度送ってください".into(),
        _ => format!("Antigravity: {}", m.chars().take(300).collect::<String>()),
    }
}

/// The value of `--name x` or `--name=x`.
fn option<'a>(all: &'a [String], name: &str) -> Option<&'a str> {
    all.iter().enumerate().find_map(|(n, a)| match a.strip_prefix(name)? {
        "" => all.get(n + 1).map(String::as_str),
        rest => rest.strip_prefix('='),
    })
}

/// agy's full name for the model of the user's `--model` and `--effort`: over ACP each
/// effort is a model of its own.
fn model(now: &str, all: &[&str], want: &str, effort: Option<&str>) -> Option<String> {
    let with = effort.map(|e| format!("{want}-{e}"));
    let of = |m: &str| m.strip_prefix(want).is_some_and(|r| r.starts_with('-') && !r[1..].contains('-'));
    let exact = |w: &str| all.iter().find(|m| **m == w).map(|m| m.to_string());
    match with {
        Some(w) => exact(&w),
        None => exact(want).or_else(|| of(now).then(|| now.to_string())).or_else(|| exact(&format!("{want}-high"))).or_else(|| all.iter().find(|m| of(m)).map(|m| m.to_string())),
    }
}

impl Turn {
    fn start(s: &Arc<Session>, own: &[String]) -> Result<Self, String> {
        let mut c = Command::new("agy.exe");
        c.arg("acp").arg("--add-dir").arg(s.agy_folder()?);
        // Of the user's own arguments, those that `acp` has too. It asks for permission
        // whatever they say: the question can be passed on, so there is no need to skip it.
        for name in ["--add-dir", "--agent"] {
            if let Some(v) = option(own, name) {
                c.args([name, v]);
            }
        }
        if own.iter().any(|a| a == "--sandbox") {
            c.arg("--sandbox");
        }
        c.envs(s.environment()).current_dir(&s.cwd);
        c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).kill_on_drop(true);
        let gone = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        // It may have been installed since the core started.
        let child = c.spawn().or_else(|e| if gone(&e) { c.env("PATH", crate::session::fresh_path()).spawn() } else { Err(e) });
        let mut child = child.map_err(|e| if gone(&e) { missing("agy.exe") } else { format!("agy: {e}") })?;
        let job = Job::holding(child.id().ok_or("no pid")?)?;
        let (say, heard) = tokio::sync::mpsc::unbounded_channel();
        s.host(job, say)?;
        let (to, from) = (child.stdin.take(), BufReader::new(child.stdout.take().unwrap()).lines());
        Ok(Self { s: s.clone(), child, to, from, heard, id: String::new(), began: None, questions: vec![], said: String::new(), message: Value::Null })
    }

    async fn tell(&mut self, mut m: Value) {
        m["jsonrpc"] = "2.0".into();
        if let Some(to) = &mut self.to {
            // If it has gone, reading says so.
            let _ = to.write_all(format!("{m}\n").as_bytes()).await;
            let _ = to.flush().await;
        }
    }

    async fn next(&mut self) -> Option<Value> {
        while let Ok(Some(l)) = self.from.next_line().await {
            if let Ok(m) = serde_json::from_str(&l) {
                return Some(m);
            }
        }
        None
    }

    async fn call(&mut self, id: u64, method: &str, params: Value) -> Result<Value, String> {
        self.tell(json!({"id": id, "method": method, "params": params})).await;
        let answer = async {
            while let Some(mut m) = self.next().await {
                if m["method"].is_null() && m["id"] == id {
                    return if m["error"].is_null() { Ok(m["result"].take()) } else { Err(why(&m["error"])) };
                }
                self.hear(&m).await;
            }
            Err("Antigravity が起動できませんでした".into())
        };
        tokio::time::timeout(Duration::from_secs(60), answer).await.unwrap_or_else(|_| Err("Antigravity の応答がありません".into()))
    }

    /// Up to where it takes a message, in the conversation of this session or a new one.
    async fn greet(&mut self, own: &[String]) -> Result<(), String> {
        let me = json!({"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": "utatane", "version": env!("CARGO_PKG_VERSION")}});
        let r = self.call(1, "initialize", me).await?;
        if r["protocolVersion"] != 1 {
            return Err("この版の Antigravity には送れません".into());
        }
        let (cwd, servers) = (self.s.cwd.clone(), self.s.servers());
        let r = match self.s.conversation() {
            Some(id) => {
                self.id = id.clone();
                self.call(2, "session/resume", json!({"sessionId": id, "cwd": cwd, "mcpServers": servers})).await?
            }
            None => {
                let r = self.call(2, "session/new", json!({"cwd": cwd, "mcpServers": servers})).await?;
                self.id = r["sessionId"].as_str().ok_or("Antigravity が会話を始められませんでした")?.into();
                self.s.converse(&self.id);
                r
            }
        };
        if let Some(want) = option(own, "--model") {
            let (now, all) = (r["models"]["currentModelId"].as_str().unwrap_or(""), r["models"]["availableModels"].as_array());
            let all: Vec<_> = all.into_iter().flatten().filter_map(|m| m["modelId"].as_str()).collect();
            let m = model(now, &all, want, option(own, "--effort")).ok_or_else(|| format!("起動オプションのモデル {want} が見つかりません"))?;
            if m != now {
                self.call(3, "session/set_model", json!({"sessionId": self.id, "modelId": m})).await?;
            }
        }
        if let Some(mode) = option(own, "--mode") {
            self.call(4, "session/set_mode", json!({"sessionId": self.id, "modeId": mode})).await?;
        }
        Ok(())
    }

    fn show(&self, t: &str) {
        self.s.output(t.replace('\n', "\r\n").as_bytes());
    }

    fn started(&mut self) {
        if let Some(b) = self.began.take() {
            let _ = b.send(Ok(()));
        }
    }

    /// Anything but the answer to a call.
    async fn hear(&mut self, m: &Value) {
        let (u, id) = (&m["params"]["update"], &m["id"]);
        match m["method"].as_str().unwrap_or("") {
            "session/request_permission" => {
                self.started();
                let of = |kind: &str| m["params"]["options"].as_array().and_then(|o| o.iter().find(|o| o["kind"] == kind)).map(|o| o["optionId"].clone());
                self.questions.push(Question { id: id.clone(), text: wanted(&m["params"]["toolCall"]), allow: of("allow_once"), deny: of("reject_once") });
                if self.questions.len() == 1 {
                    self.ask();
                }
            }
            "session/update" if m["params"]["sessionId"] == self.id.as_str() || self.id.is_empty() => match u["sessionUpdate"].as_str().unwrap_or("") {
                "agent_message_chunk" => {
                    self.started();
                    let t = plain(u["content"]["text"].as_str().unwrap_or(""));
                    if self.message != u["messageId"] {
                        self.message = u["messageId"].clone();
                        if !self.said.is_empty() {
                            self.said.push('\n');
                            self.show("\n");
                        }
                    }
                    self.said.push_str(&t);
                    self.show(&t);
                }
                "agent_thought_chunk" => self.started(),
                "tool_call" => {
                    self.started();
                    self.said.clear();
                    let t: String = plain(u["title"].as_str().unwrap_or("")).chars().take(300).collect();
                    self.show(&format!("\n\x1b[2m● {t}\x1b[0m\n"));
                }
                "session_info_update" => {
                    if let Some(t) = u["title"].as_str().filter(|t| !t.is_empty()) {
                        self.s.title(plain(t));
                    }
                }
                _ => {}
            },
            // Something we never said we could do.
            method if !method.is_empty() && !id.is_null() => self.tell(json!({"id": id, "error": {"code": -32601, "message": "method not found"}})).await,
            _ => {}
        }
    }

    /// Puts the first question to the user.
    fn ask(&mut self) {
        let Some(q) = self.questions.first() else { return };
        self.show(&format!("\n\x1b[33m確認: {}\x1b[0m\n  1 許可   2 拒否\n", q.text));
        self.s.asks(q.text.clone(), q.allow.is_some() && q.deny.is_some(), Some(q.id.clone()));
    }

    async fn answer(&mut self, q: Question, allow: Option<bool>) {
        let outcome = match allow.and_then(|a| if a { q.allow } else { q.deny }) {
            Some(o) => json!({"outcome": "selected", "optionId": o}),
            None => json!({"outcome": "cancelled"}),
        };
        self.tell(json!({"id": q.id, "result": {"outcome": outcome}})).await;
    }

    /// To the end of the turn and of what it left running. Returns why it broke off.
    async fn work(&mut self) -> Option<String> {
        let (mut over, mut stop) = (false, None::<Instant>);
        loop {
            tokio::select! {
                l = self.from.next_line() => {
                    let Ok(Some(l)) = l else {
                        return (!over && stop.is_none()).then(|| "Antigravity が途中で終わりました".into());
                    };
                    let Ok(m) = serde_json::from_str::<Value>(&l) else { continue };
                    if m["method"].is_null() && m["id"] == PROMPT {
                        if !m["error"].is_null() && stop.is_none() {
                            let e = why(&m["error"]);
                            if self.began.is_some() {
                                return Some(e);
                            }
                            self.show(&format!("\n\x1b[31m{e}\x1b[0m\n"));
                            self.said = e;
                        }
                        self.started();
                        over = true;
                        // Its Stop hook has told by now what goes on without it.
                        let left = self.s.background();
                        if stop.is_some() || m["result"]["stopReason"] == "cancelled" {
                            self.s.does(Doing::Idle, 0);
                            return None;
                        }
                        self.s.done(left, std::mem::take(&mut self.said));
                        if left == 0 {
                            return None;
                        }
                        self.show("\n\x1b[2m裏の作業が終わるのを待っています（Esc で止める）\x1b[0m\n");
                    } else {
                        self.hear(&m).await;
                    }
                }
                Some(say) = self.heard.recv() => match say {
                    Say::Answer(id, allow) => {
                        if let Some(n) = self.questions.iter().position(|q| q.id == id) {
                            let q = self.questions.remove(n);
                            self.show(if allow { "→ 許可\n\n" } else { "→ 拒否\n\n" });
                            self.answer(q, Some(allow)).await;
                            self.ask();
                        }
                    }
                    Say::Stop if over || stop.is_some() => return None,
                    Say::Stop => {
                        stop = Some(Instant::now());
                        self.show("\n止めています…\n");
                        for q in std::mem::take(&mut self.questions) {
                            self.answer(q, None).await;
                        }
                        self.s.does(Doing::Working, 0);
                        self.tell(json!({"method": "session/cancel", "params": {"sessionId": self.id}})).await;
                    }
                },
                _ = tokio::time::sleep(Duration::from_secs(1)), if over || stop.is_some() => {
                    if stop.is_some_and(|t| t.elapsed().as_secs() > 10) {
                        self.s.does(Doing::Idle, 0);
                        return None;
                    }
                    if over && self.s.background() == 0 && self.questions.is_empty() {
                        if !self.said.is_empty() {
                            self.s.does(Doing::Working, 0);
                            self.s.done(0, std::mem::take(&mut self.said));
                        }
                        return None;
                    }
                }
            }
        }
    }

    /// It ends by itself when nobody talks to it any more.
    async fn close(&mut self) {
        self.to = None;
        if tokio::time::timeout(Duration::from_secs(10), self.child.wait()).await.is_err() {
            self.s.kill();
            let _ = self.child.wait().await;
        }
    }
}

/// All of what it wants to do, for nobody should allow what they cannot read.
fn wanted(call: &Value) -> String {
    let (title, input) = (call["title"].as_str().unwrap_or(""), &call["rawInput"]);
    match input["CommandLine"].as_str() {
        Some(c) => plain(c),
        None if input.as_object().is_some_and(|o| !o.is_empty()) => plain(&format!("{title}\n{input}")),
        None => plain(title),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_shows_all_of_it() {
        assert_eq!(wanted(&json!({"title": "short…", "rawInput": {"CommandLine": "a very\x1b long one"}})), "a very long one");
        assert_eq!(wanted(&json!({"title": "Edit x", "rawInput": {"a": 1}})), "Edit x\n{\"a\":1}");
        assert_eq!(wanted(&json!({"title": "Edit x"})), "Edit x");
    }

    #[test]
    fn the_users_model_by_its_full_name() {
        let all = ["neon-high", "neon-low", "neon-xhigh", "opus-5-low", "opus-5-high"];
        let m = |now: &str, want: &str, e| model(now, &all, want, e);
        assert_eq!(m("neon-low", "neon", None).as_deref(), Some("neon-low"));
        assert_eq!(m("opus-5-low", "neon", None).as_deref(), Some("neon-high"));
        assert_eq!(m("neon-low", "opus-5", Some("low")).as_deref(), Some("opus-5-low"));
        assert_eq!(m("neon-low", "neon-xhigh", None).as_deref(), Some("neon-xhigh"));
        assert_eq!((m("neon-low", "neon", Some("max")), m("neon-low", "opus", None)), (None, None));
        let own: Vec<String> = ["--model=neon", "--effort", "low"].map(String::from).into();
        assert_eq!((option(&own, "--model"), option(&own, "--effort"), option(&own, "--mode")), (Some("neon"), Some("low"), None));
    }
}
