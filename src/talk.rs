//! Conversations as the CLIs keep them, read from the end when somebody looks and
//! forgotten again. Only the Claude list keeps its summary in memory. Nothing here writes to the files.
use crate::session::Kind;
use crate::sqlite::{newest, Db};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Antigravity's desktop app keeps its own, apart from the CLI's.
const APP: &str = ".gemini/antigravity";
const CLI: &str = ".gemini/antigravity-cli";

/// Read at a time. One line may still be longer, up to `LINE`.
const PAGE: u64 = 256 << 10;
const LINE: u64 = 16 << 20;

#[derive(Serialize)]
pub struct Item {
    /// `you`, `it` or `tool`
    who: &'static str,
    text: String,
    at: String,
}

#[derive(Serialize)]
pub struct Page {
    items: Vec<Item>,
    /// Exclusive end of this page, to read the same range after new turns arrive.
    end: u64,
    /// Ask with this for what came earlier. Zero at the beginning.
    before: u64,
}

#[derive(Serialize, serde::Deserialize, Clone)]
pub struct Past {
    pub kind: Kind,
    pub id: String,
    pub cwd: PathBuf,
    pub title: String,
    /// When the last answer came, in seconds since 1970. Opening one writes to its
    /// file, so the time of the file says less.
    pub at: u64,
}

fn home(rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(rest)
}

fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map_or_else(|| home(".codex"), PathBuf::from)
}

fn within(d: impl AsRef<Path>) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path())
}

/// Everything the three CLIs write about conversations, for `keep`.
pub fn sources() -> Vec<(&'static str, PathBuf)> {
    vec![
        ("claude", home(".claude/projects")),
        ("codex/sessions", codex_home().join("sessions")),
        ("codex/archived_sessions", codex_home().join("archived_sessions")),
        ("agy/brain", home(".gemini/antigravity-cli/brain")),
        ("agy/conversations", home(".gemini/antigravity-cli/conversations")),
        ("antigravity/brain", home(APP).join("brain")),
        ("antigravity/conversations", home(APP).join("conversations")),
    ]
}

pub fn is_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// What holds one of Antigravity's conversations: the CLI's own first, for it is the
/// one that went on after `adopt`.
fn agy_store(id: &str) -> Option<(&'static str, PathBuf)> {
    let one = |b: &'static str| ["db", "pb"].iter().map(|e| home(b).join("conversations").join(format!("{id}.{e}"))).find(|f| f.is_file()).map(|f| (b, f));
    one(CLI).or_else(|| one(APP))
}

/// Every file of one of Codex's threads. Old ones are compressed, and a long one goes
/// on in a second file whose name has both ids.
fn codex_files(id: &str) -> Vec<PathBuf> {
    let (end, more) = (format!("-{id}.jsonl"), format!("-{id}_"));
    stored().into_iter().filter(|f| f.file_name().is_some_and(|n| { let n = n.to_string_lossy(); n.contains(&end) || n.contains(&more) })).collect()
}

/// Whether it can be gone on with, readable here or not.
pub fn exists(kind: Kind, id: &str) -> bool {
    is_id(id) && match kind {
        Kind::Codex => !codex_files(id).is_empty(),
        Kind::Agy => agy_store(id).is_some(),
        _ => find(kind, id).is_some(),
    }
}

/// Codex refuses to go on with one until it is taken out of its own archive.
pub fn is_shelved(id: &str) -> bool {
    codex_files(id).iter().any(|f| f.parent().is_some_and(|d| d.ends_with("archived_sessions")))
}

/// The threads in Codex's own archive and nowhere else. One that is also among the
/// others may well be in use, so it is not counted.
pub fn shelved() -> std::collections::HashSet<String> {
    // rollout-2026-12-02T00-00-00-<id>
    let id = |f: &PathBuf| f.file_name()?.to_str()?.get(28..64).filter(|i| is_id(i)).map(str::to_string);
    let (away, here): (Vec<_>, Vec<_>) = stored().into_iter().partition(|f| f.parent().is_some_and(|d| d.ends_with("archived_sessions")));
    let mut away: std::collections::HashSet<_> = away.iter().filter_map(id).collect();
    if !away.is_empty() {
        for i in here.iter().filter_map(id) {
            away.remove(&i);
        }
    }
    away
}

/// Gives the CLI its own copy of a conversation held in Antigravity's app, whose
/// files stay as they are. The work files are left out: they are named by full path.
pub fn adopt(id: &str) -> std::io::Result<()> {
    fn tree(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            let t = to.join(e.file_name());
            if !e.file_type()?.is_dir() {
                std::fs::copy(e.path(), t)?;
            } else if !crate::keep::is_workbench(&e.path()) {
                tree(&e.path(), &t)?;
            }
        }
        Ok(())
    }
    let Some((APP, f)) = agy_store(id).filter(|_| is_id(id)) else { return Ok(()) };
    let brain = home(APP).join("brain").join(id);
    if brain.is_dir() {
        tree(&brain, &home(CLI).join("brain").join(id))?;
    }
    let to = home(CLI).join("conversations").join(f.file_name().unwrap());
    std::fs::create_dir_all(to.parent().unwrap())?;
    // What the app has not yet folded into the main file.
    let wal = |f: &Path| PathBuf::from(format!("{}-wal", f.display()));
    if wal(&f).is_file() {
        std::fs::copy(wal(&f), wal(&to))?;
    }
    // Last, and whole at once: its being there is what says that all of it is.
    let new = to.with_extension("new");
    std::fs::copy(&f, &new)?;
    std::fs::rename(new, to)
}

/// The readable file of one conversation. The id is checked, for it becomes part of a path.
pub fn find(kind: Kind, id: &str) -> Option<PathBuf> {
    if !is_id(id) {
        return None;
    }
    match kind {
        Kind::Shell => None,
        Kind::Claude => within(home(".claude/projects")).map(|d| d.join(format!("{id}.jsonl"))).find(|f| f.is_file()),
        // Of several, none is the whole; Codex's database has it.
        Kind::Codex => <[PathBuf; 1]>::try_from(codex_files(id)).ok().map(|[f]| f).filter(|f| f.extension().is_some_and(|e| e == "jsonl")),
        Kind::Agy => [CLI, APP].iter().map(|b| home(b).join("brain").join(id).join(".system_generated/logs/transcript_full.jsonl")).find(|f| f.is_file()),
    }
}

/// Those of Codex's files that can be read as they are.
fn rollouts() -> Vec<PathBuf> {
    stored().into_iter().filter(|f| f.extension().is_some_and(|e| e == "jsonl")).collect()
}

/// Codex's files, newest day first.
fn stored() -> Vec<PathBuf> {
    let mut days: Vec<_> = within(codex_home().join("sessions")).flat_map(within).flat_map(within).collect();
    days.sort();
    days.push(codex_home().join("archived_sessions"));
    let mut all: Vec<_> = days.into_iter().rev().flat_map(within).filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().contains(".jsonl"))).collect();
    all.dedup();
    all
}

/// One page of a conversation, wherever it is kept.
pub fn open(kind: Kind, id: &str, before: Option<u64>) -> Option<Page> {
    match find(kind, id) {
        Some(f) => page(kind, &f, before).ok(),
        None if kind == Kind::Codex && is_id(id) => codex_page(id, before),
        None => None,
    }
}

/// From Codex's own record of what its screens show.
fn codex_page(id: &str, before: Option<u64>) -> Option<Page> {
    const N: usize = 200;
    let db = newest(&codex_home(), "thread_history")?;
    let sql = format!("select rollout_ordinal, created_at_ms, item_json from thread_items where thread_id = ?1 and rollout_ordinal < cast(?2 as integer)
        and item_type in ('userMessage', 'agentMessage', 'commandExecution', 'mcpToolCall', 'fileChange', 'webSearch') order by rollout_ordinal desc limit {N}");
    let (mut items, mut first, mut last, mut n) = (vec![], 0, 0, 0);
    let end = before.unwrap_or(i64::MAX as u64).to_string();
    db.each(&sql, &[id, &end], |r| {
        first = r[0].parse::<u64>().unwrap_or(0);
        if n == 0 { last = first; }
        n += 1;
        let j = serde_json::from_str(&r[2]).unwrap_or_default();
        items.extend(shown(&j).map(|(who, text)| Item { who, text, at: r[1].clone() }));
    })?;
    items.reverse();
    (n > 0 || before.is_some()).then_some(Page { items, end: before.unwrap_or(last + 1), before: if n < N { 0 } else { first } })
}

/// One item of Codex's record.
fn shown(j: &Value) -> Option<(&'static str, String)> {
    let (who, text) = match j["type"].as_str()? {
        "userMessage" => ("you", j["content"].as_array()?.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")),
        "agentMessage" => ("it", j["text"].as_str()?.to_string()),
        "commandExecution" => ("tool", tool(Some("shell"), j)),
        "mcpToolCall" => ("tool", tool(j["tool"].as_str(), &j["arguments"])),
        "fileChange" => ("tool", tool(Some("edit"), &j["changes"][0])),
        "webSearch" => ("tool", tool(Some("web"), j)),
        _ => return None,
    };
    Some((who, text.trim().to_string())).filter(|(_, t)| !t.is_empty())
}

fn page(kind: Kind, file: &Path, before: Option<u64>) -> std::io::Result<Page> {
    let mut f = File::open(file)?;
    let end = before.unwrap_or(u64::MAX).min(f.metadata()?.len());
    let mut size = PAGE;
    loop {
        let start = end.saturating_sub(size);
        let mut b = vec![];
        f.seek(SeekFrom::Start(start))?;
        (&mut f).take(end - start).read_to_end(&mut b)?;
        // The first line is probably cut, so it belongs to the page before.
        let cut = if start == 0 { 0 } else { b.iter().position(|c| *c == b'\n').map_or(b.len(), |i| i + 1) };
        let items: Vec<_> = b[cut..].split(|c| *c == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).flat_map(|l| read(kind, &l)).collect();
        // Long tool results can fill a page with nothing to show.
        if start == 0 || !items.is_empty() || size >= LINE {
            return Ok(Page { items, end, before: if start == 0 { 0 } else { start + cut as u64 } });
        }
        size *= 4;
    }
}

/// The last few messages as text, for another agent. Tool calls are left out.
pub fn latest(kind: Kind, id: &str, n: usize) -> Option<String> {
    let (mut v, mut before) = (vec![], None);
    while v.len() < n {
        let p = open(kind, id, before)?;
        v.extend(p.items.into_iter().rev().filter(|i| i.who != "tool"));
        before = Some(p.before);
        if p.before == 0 {
            break;
        }
    }
    v.truncate(n);
    let line = |i: Item| format!("[{}]\n{}", if i.who == "you" { "user" } else { "agent" }, i.text.chars().take(6000).collect::<String>());
    Some(v.into_iter().rev().map(line).collect::<Vec<_>>().join("\n\n")).filter(|t| !t.is_empty())
}

fn read(kind: Kind, l: &Value) -> Vec<Item> {
    let mut v = vec![];
    let at = l["timestamp"].as_str().or(l["created_at"].as_str()).unwrap_or("").to_string();
    let mut say = |who, text: &str| {
        let text = text.trim();
        if !text.is_empty() {
            v.push(Item { who, text: text.into(), at: at.clone() });
        }
    };
    match kind {
        Kind::Claude if l["isSidechain"] != true && l["isMeta"] != true => {
            // What came while it worked is kept in another form.
            let more = &l["attachment"];
            let taken = more["type"] == "queued_command" && more["origin"]["kind"] == "human";
            let c = if taken { &more["prompt"] } else { &l["message"]["content"] };
            let who = match l["type"].as_str() {
                Some("attachment") if taken => "you",
                Some("user") => "you",
                Some("assistant") => "it",
                _ => return v,
            };
            if let Some(t) = c.as_str().map(unwrapped).filter(|t| !t.starts_with('<')) {
                say(who, &t);
            }
            for b in c.as_array().into_iter().flatten() {
                match b["type"].as_str() {
                    Some("text") => match b["text"].as_str() {
                        Some(t) if who == "it" => say(who, t),
                        Some(t) => match unwrapped(t) {
                            t if t.starts_with('<') => {}
                            t => say(who, &t),
                        },
                        _ => {}
                    },
                    Some("tool_use") => say("tool", &tool(b["name"].as_str(), &b["input"])),
                    _ => {}
                }
            }
        }
        Kind::Codex if l["type"] == "response_item" => {
            let p = &l["payload"];
            match (p["type"].as_str(), p["role"].as_str()) {
                (Some("message"), Some(role @ ("user" | "assistant"))) => {
                    for t in p["content"].as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()) {
                        // What Codex adds of its own reads as if the user had said it.
                        if role == "assistant" {
                            say("it", t);
                        } else if !t.starts_with('<') && !t.starts_with("# AGENTS.md") {
                            say("you", t);
                        }
                    }
                }
                (Some("function_call" | "custom_tool_call"), _) => {
                    let a = p["arguments"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_else(|| p["input"].clone());
                    say("tool", &tool(p["name"].as_str(), &a));
                }
                _ => {}
            }
        }
        Kind::Agy => {
            let c = l["content"].as_str().unwrap_or("");
            match l["type"].as_str() {
                Some("USER_INPUT") => {
                    let t = c.split_once("<USER_REQUEST>").and_then(|(_, r)| r.split_once("</USER_REQUEST>")).map_or(c, |(t, _)| t);
                    say("you", t)
                }
                Some("PLANNER_RESPONSE") => {
                    say("it", c);
                    for t in l["tool_calls"].as_array().into_iter().flatten() {
                        say("tool", &tool(t["name"].as_str(), &t["args"]));
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
    v
}

/// Without the marks Claude puts around a long paste, as every long message of ours is.
fn unwrapped(t: &str) -> String {
    let mark = |l: &&str| l.starts_with("<pasted_content id=") || l.starts_with("</pasted_content id=");
    if t.contains("<pasted_content id=") { t.lines().filter(|l| !mark(l)).collect::<Vec<_>>().join("\n") } else { t.into() }
}

fn tool(name: Option<&str>, input: &Value) -> String {
    let known = ["command", "cmd", "CommandLine", "file_path", "AbsolutePath", "Path", "path", "pattern", "url", "query", "description"];
    let detail = known.iter().find_map(|k| match &input[*k] {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" ")),
        _ => None,
    });
    let line: String = detail.or(input.as_str().map(str::to_string)).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    format!("{} {line}", name.unwrap_or("tool"))
}

fn part(f: &Path, from_end: bool) -> Vec<Value> {
    piece(f, from_end, PAGE / 4)
}

fn piece(f: &Path, from_end: bool, size: u64) -> Vec<Value> {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = File::open(f)?;
        let n = f.metadata()?.len();
        if from_end {
            f.seek(SeekFrom::Start(n.saturating_sub(size)))?;
        }
        let mut b = vec![];
        f.take(size).read_to_end(&mut b)?;
        Ok(b)
    };
    read().unwrap_or_default().split(|c| *c == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).collect()
}

/// The whole of a command agy shortened, if its latest step holds exactly one that
/// begins the same.
pub fn asked(id: &str, short: &str) -> Option<String> {
    let l = part(&find(Kind::Agy, id)?, true);
    whole(l.iter().rev().find(|l| l["type"] == "PLANNER_RESPONSE")?, short)
}

fn whole(step: &Value, short: &str) -> Option<String> {
    let flat = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let (what, start) = short.trim_end_matches('…').split_once(": ")?;
    let start = flat(start);
    let known = ["CommandLine", "command", "AbsolutePath", "TargetFile", "Path", "Url"];
    let mut fits = step["tool_calls"].as_array()?.iter().filter_map(|c| known.iter().find_map(|k| c["args"][*k].as_str())).filter(|t| start.len() >= 8 && flat(t).starts_with(&start));
    let one = fits.next()?;
    fits.next().is_none().then(|| format!("{what}: {one}"))
}

fn modified(f: &Path) -> u64 {
    f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// When the last answer in this conversation came.
pub fn answered_at(kind: Kind, id: &str) -> Option<u64> {
    if kind == Kind::Codex {
        if let Some(t) = newest(&codex_home(), "thread_history").and_then(|db| codex_answered(&db, id)) {
            return Some(t);
        }
    }
    find(kind, id).map(|f| answered(kind, &f, &part(&f, true)))
}

fn codex_answered(said: &Db, id: &str) -> Option<u64> {
    let mut at = None;
    said.each("select created_at_ms / 1000 from thread_items where thread_id = ?1 and item_type = 'agentMessage' order by rollout_ordinal desc limit 1", &[id], |r| at = r[0].parse().ok())?;
    at
}

/// When the last answer came, given the end of the file.
fn answered(kind: Kind, f: &Path, end: &[Value]) -> u64 {
    let last = |l: &[Value], all: bool| l.iter().rev().flat_map(|l| read(kind, l)).find(|i| all || i.who == "it").and_then(|i| crate::quota::epoch(&i.at));
    last(end, false)
        .or_else(|| {
            // Behind a long run of tools, or never.
            let more = piece(f, true, PAGE * 4);
            last(&more, false).or_else(|| last(&more, true))
        })
        .unwrap_or_else(|| modified(f))
}

fn short(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()
}

/// Claude's own title, near the end of the file.
fn named(l: &[Value]) -> Option<String> {
    let last = |k: &str| l.iter().rev().find_map(|l| l[k].as_str().map(short));
    last("customTitle").or_else(|| last("aiTitle"))
}

fn codex_names() -> std::collections::HashMap<String, String> {
    let Ok(f) = File::open(codex_home().join("session_index.jsonl")) else { return Default::default() };
    let line = |l: String| {
        let l: Value = serde_json::from_str(&l).ok()?;
        Some((l["id"].as_str()?.to_string(), short(l["thread_name"].as_str()?)))
    };
    BufReader::new(f).lines().map_while(Result::ok).filter_map(line).collect()
}

pub fn title(kind: Kind, id: &str) -> String {
    let t = match kind {
        Kind::Claude => find(kind, id).and_then(|f| named(&part(&f, true))),
        Kind::Codex => codex_names().remove(id),
        _ => None,
    };
    t.or_else(|| Some(opening(kind, &find(kind, id)?))).unwrap_or_default()
}

/// Every record written since then, helpers' included, with the conversation it is of.
pub fn written(since: u64) -> Vec<(Kind, String, PathBuf)> {
    let mut v = vec![];
    let id = |f: &Path| Some(f.file_name()?.to_str()?.strip_suffix(".jsonl")?.to_string());
    for f in within(home(".claude/projects")).flat_map(within) {
        match id(&f) {
            Some(i) if is_id(&i) => v.push((Kind::Claude, i, f)),
            // What its subagents did lies in a folder of the conversation's name.
            _ => {
                let i = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if is_id(&i) {
                    v.extend(within(f.join("subagents")).filter(|f| f.extension().is_some_and(|e| e == "jsonl")).map(|f| (Kind::Claude, i.clone(), f)));
                }
            }
        }
    }
    // After `rollout-` and the time. Another id may follow, of the file itself.
    let tail = |f: &Path| id(f).and_then(|i| i.get(28..64).map(str::to_string)).filter(|i| is_id(i));
    v.extend(rollouts().into_iter().filter_map(|f| Some((Kind::Codex, tail(&f)?, f))));
    v.extend(within(home(".gemini/antigravity-cli/brain")).filter_map(|d| {
        let i = d.file_name()?.to_str().filter(|i| is_id(i))?.to_string();
        Some((Kind::Agy, i.clone(), find(Kind::Agy, &i)?))
    }));
    v.retain(|(_, _, f)| modified(f) >= since);
    v
}

fn first_words(kind: Kind, head: &[Value]) -> String {
    head.iter().flat_map(|l| read(kind, l)).find(|i| i.who == "you").map(|i| short(&i.text)).unwrap_or_default()
}

/// What the user said first. Long instructions may come before it.
fn opening(kind: Kind, f: &Path) -> String {
    Some(first_words(kind, &part(f, false))).filter(|t| !t.is_empty()).unwrap_or_else(|| first_words(kind, &piece(f, false, PAGE * 4)))
}

fn key(p: &str) -> String {
    p.trim_start_matches(r"\\?\").trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase()
}

pub fn inside(cwd: &str, root: &str) -> bool {
    let (c, r) = (key(cwd), key(root));
    c == r || c.starts_with(&(r + "\\"))
}

/// Where agy was started for each conversation. It tells in three places, none of
/// which has them all: its own overview, the last one of each folder, and the prompts.
fn agy_folders() -> std::collections::HashMap<String, PathBuf> {
    let at = |f: &str| home(".gemini/antigravity-cli").join(f);
    let json = |f: &str| std::fs::read(at(f)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
    let mut all = std::collections::HashMap::new();
    for (id, c) in json("cache/conversation_metadata.json")["conversations"].as_object().into_iter().flatten() {
        if let Some(d) = c["summary"]["WorkspaceURIs"][0].as_str().and_then(from_uri) {
            all.insert(id.clone(), d);
        }
    }
    for (d, id) in json("cache/last_conversations.json").as_object().into_iter().flatten() {
        all.insert(id.as_str().unwrap_or_default().into(), d.into());
    }
    let line = |l: String| {
        let l: Value = serde_json::from_str(&l).ok()?;
        Some((l["conversationId"].as_str()?.to_string(), l["workspace"].as_str()?.into()))
    };
    if let Ok(f) = File::open(at("history.jsonl")) {
        all.extend(BufReader::new(f).lines().map_while(Result::ok).filter_map(line));
    }
    all
}

/// `file:///C:/a%20b` as a path.
fn from_uri(u: &str) -> Option<PathBuf> {
    let (b, mut v) = (u.strip_prefix("file:///")?.as_bytes(), vec![]);
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| std::str::from_utf8(b.get(i + 1..i + 3)?).ok()).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        v.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    Some(String::from_utf8(v).ok()?.replace('/', "\\").into())
}

/// Another program has this conversation open, as far as can be told. Claude keeps
/// a list of its processes. For the others: written to lately, and not by us.
pub fn elsewhere(kind: Kind, id: &str, closed: Option<u64>) -> bool {
    match kind {
        Kind::Shell => false,
        Kind::Claude => within(home(".claude/sessions")).filter_map(|f| serde_json::from_slice::<Value>(&std::fs::read(f).ok()?).ok()).any(|s| s["sessionId"] == id && s["pid"].as_u64().is_some_and(|p| crate::session::private_mb(p as u32) > 0)),
        _ => find(kind, id).into_iter().chain(if kind == Kind::Codex { codex_files(id) } else { vec![] }).map(|f| modified(&f)).max().is_some_and(|at| {
            crate::quota::now() < at + 300 && closed.is_none_or(|c| c + 10 < at)
        }),
    }
}

#[derive(Clone, Default)]
struct ClaudeSummary {
    cwd: Option<PathBuf>,
    // Only read the rest once the conversation belongs to a Project.
    title_and_answer: Option<(String, u64)>,
}

type ClaudeCache = HashMap<PathBuf, ((SystemTime, u64), ClaudeSummary)>;
static CLAUDE_PAST: LazyLock<Mutex<ClaudeCache>> = LazyLock::new(Mutex::default);

fn claude_past(cache: &Mutex<ClaudeCache>, root: &Path, holds: impl Fn(&str, &Path) -> Option<u32>, v: &mut Vec<(u32, Past, Option<PathBuf>)>) {
    let files: Vec<_> = within(root).flat_map(within).filter_map(|f| {
        let id = f.file_name()?.to_str()?.strip_suffix(".jsonl").filter(|i| is_id(i))?.to_string();
        Some((f, id))
    }).collect();
    {
        let seen: HashSet<_> = files.iter().map(|(f, _)| f).collect();
        cache.lock().unwrap().retain(|f, _| seen.contains(f));
    }
    for (f, id) in files {
        // Windows can give an old size or time in the directory listing.
        let stamp = std::fs::metadata(&f).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        let saved = stamp.and_then(|key| {
            cache.lock().unwrap().get(&f).filter(|(k, _)| *k == key).map(|(_, s)| s.clone())
        });
        let missing = saved.is_none();
        let mut summary = saved.unwrap_or_else(|| ClaudeSummary {
            cwd: part(&f, false).iter().find_map(|l| l["cwd"].as_str()).map(PathBuf::from),
            title_and_answer: None,
        });
        let project = summary.cwd.as_deref().and_then(|cwd| holds(&id, cwd));
        let fill = project.is_some() && summary.title_and_answer.is_none();
        if fill {
            let end = part(&f, true);
            let title = named(&end).unwrap_or_else(|| opening(Kind::Claude, &f));
            let at = if title.is_empty() { 0 } else { answered(Kind::Claude, &f, &end) };
            summary.title_and_answer = Some((title, at));
        }
        if let Some(key) = stamp.filter(|_| missing || fill) {
            let mut all = cache.lock().unwrap();
            // A simultaneous listing may already have filled this entry.
            if !all.get(&f).is_some_and(|(k, s)| *k == key && s.title_and_answer.is_some()) {
                all.insert(f.clone(), (key, summary.clone()));
            }
        }
        if let (Some(project), Some(cwd), Some((title, at))) = (project, summary.cwd, summary.title_and_answer) {
            if !title.is_empty() {
                v.push((project, Past { kind: Kind::Claude, id, cwd, title, at }, Some(f)));
            }
        }
    }
}

/// What was ever said to the three CLIs in the user's Projects, whoever started it,
/// newest first. `holds` finds the Project of a conversation and its folder; `names` are the user's own.
pub fn past(closed: &[Past], names: &std::collections::BTreeMap<String, String>, words: &str, holds: impl Fn(&str, &Path) -> Option<u32>) -> Vec<(u32, Past)> {
    let words = words.to_lowercase();
    let mut v: Vec<(u32, Past, Option<PathBuf>)> = vec![];
    claude_past(&CLAUDE_PAST, &home(".claude/projects"), &holds, &mut v);
    for (id, cwd) in agy_folders() {
        let (Some(project), Some(f)) = (holds(&id, &cwd), find(Kind::Agy, &id)) else { continue };
        let title = opening(Kind::Agy, &f);
        if !title.is_empty() {
            v.push((project, Past { kind: Kind::Agy, id, cwd, title, at: answered(Kind::Agy, &f, &part(&f, true)) }, Some(f)));
        }
    }
    for (id, cwd, title, at) in app_conversations() {
        let (Some(project), Some((by, f))) = (holds(&id, &cwd), agy_store(&id)) else { continue };
        if !v.iter().any(|(_, p, _)| p.id == id) {
            let text = find(Kind::Agy, &id);
            // An update of the app rewrote its old files all on one day.
            let at = match &text {
                Some(t) => answered(Kind::Agy, t, &part(t, true)),
                None if by == APP && at > 0 => at,
                None => modified(&f),
            };
            v.push((project, Past { kind: Kind::Agy, id, cwd, title, at }, text));
        }
    }
    let threads = codex_names();
    let listed = codex_threads(&threads);
    // The files themselves only where Codex keeps no list, or one we cannot read.
    let files = if listed.is_none() { rollouts() } else { vec![] };
    for p in listed.into_iter().flatten() {
        if let Some(project) = holds(&p.id, &p.cwd) {
            v.push((project, p, None));
        }
    }
    for f in files {
        // The first line can carry all of Codex's instructions; the ids come early.
        let mut first = String::new();
        let Ok(h) = File::open(&f) else { continue };
        if BufReader::new(h.take(PAGE * 4)).read_line(&mut first).is_err() {
            continue;
        }
        let Ok(l) = serde_json::from_str::<Value>(&first) else { continue };
        let p = &l["payload"];
        let (Some(id), Some(cwd)) = (p["id"].as_str(), p["cwd"].as_str()) else { continue };
        let Some(project) = holds(id, Path::new(cwd)) else { continue };
        // A helper's thread, not a conversation with the user.
        if p["source"].is_object() || !p["parent_thread_id"].is_null() {
            continue;
        }
        let title = threads.get(id).cloned().unwrap_or_else(|| opening(Kind::Codex, &f));
        if !title.is_empty() {
            v.push((project, Past { kind: Kind::Codex, id: id.into(), cwd: cwd.into(), title, at: answered(Kind::Codex, &f, &part(&f, true)) }, Some(f)));
        }
    }
    // agy may not have listed one that we did.
    for c in closed.iter().filter(|c| c.kind == Kind::Agy) {
        if v.iter().any(|(_, p, _)| p.id == c.id) {
            continue;
        }
        let Some((project, f)) = holds(&c.id, &c.cwd).zip(find(c.kind, &c.id)) else { continue };
        let title = opening(c.kind, &f);
        if !title.is_empty() {
            v.push((project, Past { title, at: answered(c.kind, &f, &part(&f, true)), ..c.clone() }, Some(f)));
        }
    }
    for (_, p, _) in &mut v {
        if let Some(n) = names.get(&p.id) {
            p.title = n.clone();
        }
    }
    v.sort_by_key(|(_, p, _)| std::cmp::Reverse(p.at));
    // Codex can hold one thread in two files. The later is the one it goes on with.
    let mut seen = std::collections::HashSet::new();
    v.retain(|(_, p, _)| seen.insert(p.id.clone()));
    let look = Look::new(&words);
    if !words.is_empty() {
        // Codex's database takes a second by itself, so it is read beside the files.
        let (codex, files) = std::thread::scope(|s| {
            let codex = s.spawn(|| codex_said(&words, &look));
            let files: Vec<bool> = v.iter().map(|(_, p, f)| p.title.to_lowercase().contains(&words) || f.as_ref().is_some_and(|f| said(p.kind, f, &words, &look))).collect();
            (codex.join().unwrap_or_default(), files)
        });
        let mut files = files.into_iter();
        v.retain(|(_, p, _)| files.next() == Some(true) || codex.contains(&p.id));
    }
    v.into_iter().map(|(n, p, _)| (n, p)).collect()
}

/// The conversations of Antigravity's app, without what its agents asked each other.
/// One without a folder counts as held in the user's own.
fn app_conversations() -> Vec<(String, PathBuf, String, u64)> {
    let mut v = vec![];
    let Some(db) = Db::open(&home(APP).join("conversation_summaries.db")) else { return v };
    let sql = "select conversation_id, title, preview, workspace_uris, strftime('%s', last_modified_time) from conversation_summaries where parent_conversation_id = '' and agent_name = '' and app_data_dir in ('', 'antigravity')";
    db.each(sql, &[], |r| {
        let dir = serde_json::from_str::<Value>(&r[3]).ok().and_then(|u| from_uri(u[0].as_str()?));
        let title = short(if r[1].is_empty() { &r[2] } else { &r[1] });
        if !title.is_empty() && is_id(&r[0]) {
            v.push((r[0].clone(), dir.unwrap_or_else(|| home("")), title, r[4].parse().unwrap_or(0)));
        }
    });
    v
}

/// The threads Codex lists itself, those of its app included, without its helpers'.
fn codex_threads(names: &std::collections::HashMap<String, String>) -> Option<Vec<Past>> {
    let mut v = vec![];
    let said = newest(&codex_home(), "thread_history");
    let last = |id: &str| codex_answered(said.as_ref()?, id);
    newest(&codex_home(), "state")?.each("select id, cwd, coalesce(name, ''), title, preview, updated_at from threads where source not like '{%'", &[], |r| {
        let named = Some(short(&r[2])).filter(|t| !t.is_empty()).or_else(|| names.get(&r[0]).cloned());
        let title = named.or_else(|| Some(short(&r[3])).filter(|t| !t.is_empty())).unwrap_or_else(|| short(&r[4]));
        if !title.is_empty() {
            v.push(Past { kind: Kind::Codex, id: r[0].clone(), cwd: r[1].trim_start_matches(r"\\?\").into(), title, at: last(&r[0]).or_else(|| r[5].parse().ok()).unwrap_or(0) });
        }
    })?;
    Some(v)
}

/// The threads in which somebody said this.
fn codex_said(words: &str, look: &Look) -> std::collections::HashSet<String> {
    let mut found = std::collections::HashSet::new();
    let Some(db) = newest(&codex_home(), "thread_history") else { return found };
    let raw = String::from_utf8_lossy(&look.needle).to_ascii_lowercase();
    db.each("select thread_id, item_json from thread_items where item_type in ('userMessage', 'agentMessage') and instr(lower(item_json), ?1)", &[&raw], |r| {
        // The words may be in the form of the record and not in what was said.
        if !found.contains(&r[0]) && serde_json::from_str(&r[1]).ok().and_then(|j| shown(&j)).is_some_and(|(_, t)| t.to_lowercase().contains(words)) {
            found.insert(r[0].clone());
        }
    });
    found
}

/// Finds words in raw JSON, whatever the case of the letters A to Z.
struct Look {
    needle: Vec<u8>,
    /// Without such letters there is only one way to write it, and a faster search.
    exact: Option<memchr::memmem::Finder<'static>>,
}

impl Look {
    fn new(words: &str) -> Self {
        let json = serde_json::to_string(words).unwrap();
        let needle = json.as_bytes()[1..json.len() - 1].to_vec();
        let exact = (!needle.iter().any(u8::is_ascii_alphabetic)).then(|| memchr::memmem::Finder::new(&needle).into_owned());
        Self { needle, exact }
    }

    fn is_in(&self, b: &[u8]) -> bool {
        if let Some(f) = &self.exact {
            return f.find(b).is_some();
        }
        let (n, first) = (self.needle.len(), self.needle[0]);
        memchr::memchr2_iter(first.to_ascii_lowercase(), first.to_ascii_uppercase(), b).any(|i| b.get(i..i + n).is_some_and(|w| w.eq_ignore_ascii_case(&self.needle)))
    }
}

/// Looks through one file a line at a time.
fn said(kind: Kind, f: &Path, words: &str, look: &Look) -> bool {
    let Ok(f) = File::open(f) else { return false };
    let mut r = BufReader::with_capacity(64 << 10, f);
    let mut b = vec![];
    while r.read_until(b'\n', &mut b).is_ok_and(|n| n > 0) {
        // Cheap first: only a line that has the words somewhere is worth parsing.
        if look.is_in(&b) {
            if let Ok(l) = serde_json::from_slice(&b) {
                if read(kind, &l).iter().any(|i| i.who != "tool" && i.text.to_lowercase().contains(words)) {
                    return true;
                }
            }
        }
        b.clear();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_list_follows_files_and_projects() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("utatane-claude-list-{}", std::process::id()));
        let dir = root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("00000000-0000-4000-8000-000000000001.jsonl");
        let no_cwd = dir.join("00000000-0000-4000-8000-000000000002.jsonl");
        std::fs::write(&no_cwd, "{}\n").unwrap();
        let user = serde_json::json!({"type": "user", "cwd": dir, "message": {"content": "opening words"}});
        std::fs::write(&f, format!("{user}\n")).unwrap();
        let cache = Mutex::default();
        let list = |project| {
            let mut v = vec![];
            claude_past(&cache, &root, |_, cwd| if cwd == dir { project } else { None }, &mut v);
            v.into_iter().map(|(p, past, _)| (p, past.title, past.at)).collect::<Vec<_>>()
        };
        assert!(list(None).is_empty());
        assert!(cache.lock().unwrap()[&f].1.title_and_answer.is_none());
        assert!(cache.lock().unwrap()[&no_cwd].1.cwd.is_none());
        let first = list(Some(2));
        assert_eq!((&first[0].1[..], first[0].2), ("opening words", modified(&f)));

        let mut file = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
        let reply = serde_json::json!({"type": "assistant", "timestamp": "2026-12-27T00:00:00Z", "message": {"content": [{"type": "text", "text": "it answered"}]}});
        writeln!(file, "{reply}").unwrap();
        writeln!(file, "{{\"customTitle\":\"new title\"}}").unwrap();
        drop(file);
        let at = crate::quota::epoch("2026-12-27T00:00:00Z").unwrap();
        assert_eq!(list(Some(2)), [(2, "new title".into(), at)]);

        let old_time = std::fs::metadata(&f).unwrap().modified().unwrap();
        let record = std::fs::read_to_string(&f).unwrap().replace("new title", "own title");
        std::fs::write(&f, record).unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&f).unwrap();
        // A same-size edit within one second still changes the cache key on NTFS.
        let second = old_time.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let next_time = UNIX_EPOCH + std::time::Duration::new(second, if old_time.duration_since(UNIX_EPOCH).unwrap().subsec_nanos() == 0 { 100 } else { 0 });
        file.set_modified(next_time).unwrap();
        drop(file);
        assert_eq!(list(Some(3)), [(3, "own title".into(), at)]);

        std::fs::remove_file(&f).unwrap();
        assert!(list(Some(3)).is_empty());
        assert!(!cache.lock().unwrap().contains_key(&f));
        std::fs::remove_dir_all(root).unwrap();
    }

    // As Claude Code 2.1.352 writes them.
    #[test]
    fn what_was_sent_at_work_and_long_pastes_are_shown() {
        let of = |l: Value| read(Kind::Claude, &l).into_iter().map(|i| format!("{} {}", i.who, i.text)).collect::<Vec<_>>();
        let queued = |kind: &str| serde_json::json!({"type": "attachment", "attachment": {"type": "queued_command", "prompt": "急ぎ", "commandMode": "prompt", "origin": {"kind": kind}}});
        assert_eq!(of(queued("human")), ["you 急ぎ"]);
        assert!(of(queued("task-notification")).is_empty());
        let long = "<pasted_content id=\"5f\">\n一\n二\n</pasted_content id=\"5f\">";
        assert_eq!(of(serde_json::json!({"type": "user", "message": {"content": long}})), ["you 一\n二"]);
        assert!(of(serde_json::json!({"type": "user", "message": {"content": "<command-name>x</command-name>"}})).is_empty());
    }

    #[test]
    fn pages_backwards_without_losing_or_repeating() {
        let f = std::env::temp_dir().join(format!("utatane-talk-{}", std::process::id()));
        let mut s = String::new();
        for i in 0..5000 {
            s += &format!("{}\n", serde_json::json!({"type": "user", "message": {"content": format!("言葉 {i}")}}));
            s += &format!("{}\n", serde_json::json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "x".repeat(if i % 1000 == 7 { 700_000 } else { 90 })}]}}));
        }
        std::fs::write(&f, s).unwrap();
        let (mut all, mut before, mut pages) = (vec![], None, 0);
        loop {
            let p = page(Kind::Claude, &f, before).unwrap();
            all.splice(0..0, p.items.into_iter().map(|i| i.text));
            pages += 1;
            if p.before == 0 {
                break;
            }
            before = Some(p.before);
        }
        std::fs::remove_file(&f).unwrap();
        assert!(pages > 3);
        assert_eq!(all, (0..5000).map(|i| format!("言葉 {i}")).collect::<Vec<_>>());
    }

    #[test]
    fn a_page_end_stays_fixed_after_an_answer() {
        let f = std::env::temp_dir().join(format!("utatane-talk-end-{}", std::process::id()));
        let line = |text| format!("{}\n", serde_json::json!({"type": "user", "message": {"content": text}}));
        let mut transcript = line("the first message");
        std::fs::write(&f, &transcript).unwrap();
        let last = page(Kind::Claude, &f, None).unwrap();
        transcript += &line("the new message");
        std::fs::write(&f, transcript).unwrap();

        let fixed = page(Kind::Claude, &f, Some(last.end)).unwrap();
        let now = page(Kind::Claude, &f, None).unwrap();
        std::fs::remove_file(&f).unwrap();
        assert_eq!(fixed.end, last.end);
        assert_eq!(fixed.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["the first message"]);
        assert_eq!(now.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["the first message", "the new message"]);
    }

    #[test]
    fn reads_each_cli() {
        let r = |k, v| read(k, &v).into_iter().map(|i| format!("{}:{}", i.who, i.text)).collect::<Vec<_>>();
        use serde_json::json;
        assert_eq!(r(Kind::Claude, json!({"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": "h"}, {"type": "text", "text": "a"}, {"type": "tool_use", "name": "Bash", "input": {"command": "ls\n -l"}}]}})), ["it:a", "tool:Bash ls -l"]);
        assert!(r(Kind::Claude, json!({"type": "user", "message": {"content": "<command-name>/clear</command-name>"}})).is_empty());
        assert!(r(Kind::Claude, json!({"type": "user", "isSidechain": true, "message": {"content": "x"}})).is_empty());
        assert_eq!(r(Kind::Codex, json!({"type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"text": "<environment_context>"}, {"text": "do"}]}})), ["you:do"]);
        assert_eq!(r(Kind::Codex, json!({"type": "response_item", "payload": {"type": "function_call", "name": "shell", "arguments": "{\"command\":[\"a\",\"b\"]}"}})), ["tool:shell a b"]);
        assert_eq!(r(Kind::Agy, json!({"type": "USER_INPUT", "content": "<USER_REQUEST>\nhi\n</USER_REQUEST><X>"})), ["you:hi"]);
    }

    #[test]
    fn completes_only_what_is_certain() {
        use serde_json::json;
        let step = |c: &[&str]| json!({"tool_calls": c.iter().map(|c| json!({"name": "run_command", "args": {"CommandLine": c}})).collect::<Vec<_>>()});
        assert_eq!(whole(&step(&["npm run  build -- --all"]), "Approve Bash: npm run build…").as_deref(), Some("Approve Bash: npm run  build -- --all"));
        assert_eq!(whole(&step(&["npm run build a", "npm run build b"]), "Approve Bash: npm run build…"), None);
        assert_eq!(whole(&step(&["rm -rf /"]), "Approve Bash: npm run build…"), None);
    }

    #[test]
    fn finds_words_in_raw_json() {
        let is_in = |w: &str, t: &str| Look::new(w).is_in(serde_json::to_string(t).unwrap().as_bytes());
        assert!(is_in("marmalade", "a MarMalade b") && is_in("ママ", "xママレード") && is_in("say \"x\"", "Say \"X\"") && is_in("レードx", "ママレードX"));
        assert!(!is_in("marmalade", "marmalad") && !is_in("ママ", "マ"));
    }

    #[test]
    fn an_id_cannot_leave_its_folder() {
        assert!(find(Kind::Agy, "../../../../../../../Windows/System32").is_none());
        assert!(!inside(r"C:\work-two", r"C:\work"));
        assert!(inside(r"c:/Work/a", r"C:\work\"));
        assert_eq!(from_uri("file:///C:/a%20b/%E3%81%82%"), Some(r"C:\a b\あ%".into()));
    }
}
