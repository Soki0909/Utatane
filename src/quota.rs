//! What is left of each subscription, and what its tokens would have cost.
//!
//! Nothing here holds a credential: Claude tells its status line, Codex tells every
//! client of its server, and agy has a command for it.
use crate::session::Kind;
use crate::store::App;
use crate::talk::{self, Past};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Window {
    pub name: String,
    /// Percent.
    pub left: f64,
    /// Seconds since 1970, if the window has begun.
    pub reset: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
pub struct Quota {
    /// When it was heard, to the minute.
    pub at: u64,
    pub windows: Vec<Window>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// `2026-12-29T02:36:58Z`, with or without a fraction.
pub fn epoch(t: &str) -> Option<u64> {
    let n = |a: usize, b: usize| t.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    // Days from civil, by Howard Hinnant.
    let y = if m <= 2 { y - 1 } else { y };
    let (era, doy) = (y.div_euclid(400), (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1);
    let yoe = y - era * 400;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    u64::try_from(days * 86400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?).ok()
}

fn span(minutes: u64) -> String {
    match minutes {
        10080 => "週".into(),
        m if m % 1440 == 0 => format!("{}日", m / 1440),
        m => format!("{}時間", m / 60),
    }
}

/// Replaces what is known and leaves the rest: updates may name one window only.
pub fn heard(app: &App, kind: Kind, new: Vec<Window>) {
    if new.is_empty() {
        return;
    }
    let mut all = app.quota.lock().unwrap();
    let q = all.entry(kind).or_default();
    let was = q.clone();
    for w in new {
        match q.windows.iter_mut().find(|o| o.name == w.name) {
            Some(o) => *o = w,
            None => q.windows.push(w),
        }
    }
    q.at = now() / 60 * 60;
    if *q != was {
        app.home.touch();
    }
}

pub fn claude(app: &App, m: &Value) {
    let w = |k: &str, name: &str| {
        let w = &m["rate_limits"][k];
        Some(Window { name: name.into(), left: (100.0 - w["used_percentage"].as_f64()?).max(0.0), reset: w["resets_at"].as_u64() })
    };
    heard(app, Kind::Claude, [w("five_hour", "5時間"), w("seven_day", "週")].into_iter().flatten().collect());
}

pub fn codex(app: &App, r: &Value) {
    let main = &r["rateLimits"];
    let all: Vec<&Value> = r["rateLimitsByLimitId"].as_object().map_or_else(|| vec![main], |m| m.values().collect());
    let mut v = vec![];
    for l in all {
        let label = l["limitName"].as_str().filter(|_| l["limitId"] != "codex").map_or(String::new(), |n| format!("{n} "));
        for w in [&l["primary"], &l["secondary"]] {
            if let Some(used) = w["usedPercent"].as_f64() {
                let name = format!("{label}{}", w["windowDurationMins"].as_u64().map_or("枠".into(), span));
                v.push(Window { name, left: (100.0 - used).max(0.0), reset: w["resetsAt"].as_u64() });
            }
        }
    }
    heard(app, Kind::Codex, v);
}

/// Starts the CLI for a few seconds, so only when someone is looking, and once no agy is
/// at work. However often it is asked for meanwhile, it goes once.
pub async fn agy(app: Arc<App>) {
    let Ok(_wish) = app.wants_agy.try_lock() else { return };
    // The other lock is taken only to start, for messages do not go while it is held.
    let _one = loop {
        if let Some(one) = app.asking_agy.try_lock().ok().filter(|_| !crate::agy::at_work(&app, None)) {
            break one;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let mut c = tokio::process::Command::new("agy.exe");
    c.arg("usage").current_dir(&app.data).stdin(std::process::Stdio::null());
    c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).kill_on_drop(true);
    let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(60), c.output()).await else { return };
    heard(&app, Kind::Agy, agy_lines(&String::from_utf8_lossy(&out.stdout)));
}

/// Asks agy and Codex again when what is known has aged and somebody is looking.
/// Claude tells by itself, whenever one of its sessions does anything.
pub fn keep_fresh(app: &Arc<App>) {
    let old = |k: Kind, minutes: u64| {
        let known = app.quota.lock().unwrap().get(&k).map_or(0, |q| q.at);
        let mut asked = app.asked.lock().unwrap();
        let due = now() - known > minutes * 60 && asked.get(&k).is_none_or(|t| now() - t > minutes * 60);
        if due {
            asked.insert(k, now());
        }
        due
    };
    if old(Kind::Agy, 15) {
        tokio::spawn(agy(app.clone()));
    }
    // Its server may have to start for this, and ends a minute later.
    if old(Kind::Codex, 30) {
        let app = app.clone();
        tokio::spawn(async move {
            if crate::codex::ensure(&app).await.is_ok() {
                app.codex.ask("account/rateLimits/read", Value::Null);
            }
        });
    }
}

fn agy_lines(t: &str) -> Vec<Window> {
    let line = |l: &str| {
        let f: Vec<_> = l.split('\t').collect();
        let [group, what, left, reset] = f[..] else { return None };
        let what = if what.starts_with("Weekly") { "週" } else if what.starts_with("Five Hour") { "5時間" } else { what };
        let group = group.trim_end_matches(" Models").trim_end_matches(" models");
        Some(Window { name: format!("{group} {what}"), left: left.trim_end_matches('%').parse().ok()?, reset: epoch(reset.trim()) })
    };
    t.lines().filter_map(line).collect()
}

/// When a session of this kind can work again, if it cannot now.
pub fn blocked_until(app: &App, kind: Kind) -> Option<u64> {
    let all = app.quota.lock().unwrap();
    // Named groups are for particular models, and which one a session uses is not told.
    let of = |w: &&Window| !w.name.contains(' ') || w.name.starts_with("Gemini");
    all.get(&kind)?.windows.iter().filter(of).filter(|w| w.left < 0.5).filter_map(|w| w.reset).filter(|t| *t > now()).max()
}

/// When the limit lifts: the one in force, or the end of the running short window.
pub fn next_reset(app: &App, kind: Kind) -> Option<u64> {
    blocked_until(app, kind).or_else(|| {
        let all = app.quota.lock().unwrap();
        all.get(&kind)?.windows.iter().filter(|w| w.name.ends_with("5時間")).filter_map(|w| w.reset).find(|t| *t > now())
    })
}

// ---- the estimate

#[derive(Default, Clone, Copy)]
struct Tokens {
    input: u64,
    output: u64,
    read: u64,
    write: u64,
    /// The part of `write` kept for an hour, which Claude counts double.
    long: u64,
}

struct Rate {
    model: String,
    base: [f64; 4],
    over: Option<(f64, [f64; 4])>,
}

fn rates(own: Option<String>) -> Vec<Rate> {
    // The user's own lines come last, so they win.
    let text = include_str!("../assets/prices.txt").to_string() + "\n" + &own.unwrap_or_default();
    let line = |l: &str| {
        let mut f = l.split_whitespace();
        let model = f.next()?.to_string();
        let n: Vec<f64> = f.map_while(|x| x.parse().ok()).collect();
        let four = |a: usize| n.get(a..a + 4)?.try_into().ok();
        Some(Rate { model, base: four(0)?, over: n.get(4).copied().zip(four(5)) })
    };
    text.lines().filter(|l| !l.starts_with('#')).filter_map(line).collect()
}

/// `claude-opus-5-9` is not `claude-opus-5`, but a date or `-high` changes nothing.
fn rate<'a>(all: &'a [Rate], model: &str) -> Option<&'a Rate> {
    let fits = |r: &&Rate| {
        model.strip_prefix(r.model.as_str()).is_some_and(|rest| {
            rest.is_empty()
                || rest.starts_with('[')
                || rest.strip_prefix('-').is_some_and(|r| {
                    let digits = r.bytes().take_while(u8::is_ascii_digit).count();
                    digits == 0 || digits >= 4
                })
        })
    };
    all.iter().filter(fits).max_by_key(|r| r.model.len())
}

fn dollars(r: &Rate, t: Tokens) -> f64 {
    let p = match r.over {
        Some((limit, p)) if (t.input + t.read + t.write) as f64 > limit => p,
        _ => r.base,
    };
    (t.input as f64 * p[0] + t.output as f64 * p[1] + t.read as f64 * p[2] + (t.write - t.long) as f64 * p[3] + t.long as f64 * p[0] * 2.0) / 1e6
}

#[derive(Serialize)]
pub struct Spent {
    pub kind: Kind,
    pub id: String,
    pub cwd: String,
    pub project: Option<u32>,
    pub title: String,
    pub model: String,
    pub tokens: u64,
    /// None where no price is known.
    pub usd: Option<f64>,
}

/// Reads the CLIs' own records written since then. Kept nowhere.
pub fn spent(since: u64, own: Option<String>, mine: &[Past]) -> Vec<Spent> {
    let rates = rates(own);
    let mut seen = HashSet::new();
    let mut all: HashMap<(Kind, String, String), (String, u64, Option<f64>)> = HashMap::new();
    for (kind, id, f) in talk::written(since) {
        let mut cwd = mine.iter().find(|p| p.id == id).map(|p| p.cwd.display().to_string()).unwrap_or_default();
        calls(kind, &f, &mut cwd, |at, key, model, t| {
            // Resuming and forking copy what was already counted.
            if epoch(at).is_none_or(|a| a < since) || key.is_some_and(|k| !seen.insert(k)) {
                return;
            }
            let e = all.entry((kind, id.clone(), model.into())).or_insert_with(|| (String::new(), 0, Some(0.0)));
            e.1 += t.input + t.output + t.read + t.write;
            e.2 = e.2.zip(rate(&rates, model)).map(|(s, r)| s + dollars(r, t));
        });
        for (_, e) in all.iter_mut().filter(|(k, _)| k.0 == kind && k.1 == id) {
            e.0 = cwd.clone();
        }
    }
    let row = |((kind, id, model), (cwd, tokens, usd)): ((Kind, String, String), (String, u64, Option<f64>))| Spent { kind, id, cwd, project: None, title: String::new(), model, tokens, usd };
    let mut v: Vec<_> = all.into_iter().filter(|(_, e)| e.1 > 0).map(row).collect();
    v.sort_by(|a, b| b.usd.unwrap_or(0.0).total_cmp(&a.usd.unwrap_or(0.0)).then(b.tokens.cmp(&a.tokens)));
    for s in v.iter_mut().take(20) {
        s.title = mine.iter().find(|p| p.id == s.id).map(|p| p.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| talk::title(s.kind, &s.id));
    }
    v
}

/// One of Claude's answers: when, its id, the model.
type Answer = (String, String, String, Tokens);

/// Every model call in one file: when, what makes it unique, which model, how much.
fn calls(kind: Kind, f: &Path, cwd: &mut String, mut each: impl FnMut(&str, Option<String>, &str, Tokens)) {
    let Ok(h) = std::fs::File::open(f) else { return };
    let mut r = BufReader::with_capacity(64 << 10, h);
    let mut b = vec![];
    let has = |b: &[u8], w: &str| memchr::memmem::find(b, w.as_bytes()).is_some();
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let (mut model, mut total) = (String::from("?"), Value::Null);
    // Claude writes a line for each block of one answer, the last with the full count.
    let mut held: Option<Answer> = None;
    while r.read_until(b'\n', &mut b).is_ok_and(|n| n > 0) {
        let wanted = match kind {
            Kind::Claude => cwd.is_empty() || has(&b, "\"output_tokens\""),
            Kind::Codex => cwd.is_empty() || has(&b, "\"token_count\"") || has(&b, "\"turn_context\""),
            _ => has(&b, "\"output_tokens\""),
        };
        let l: Value = if wanted { serde_json::from_slice(&b).unwrap_or_default() } else { Value::Null };
        b.clear();
        match kind {
            Kind::Claude => {
                if cwd.is_empty() {
                    *cwd = l["cwd"].as_str().unwrap_or("").into();
                }
                let (m, u) = (&l["message"], &l["message"]["usage"]);
                if l["type"] != "assistant" || !u.is_object() || m["model"] == "<synthetic>" {
                    continue;
                }
                let write = n(&u["cache_creation_input_tokens"]);
                let long = n(&u["cache_creation"]["ephemeral_1h_input_tokens"]).min(write);
                let t = Tokens { input: n(&u["input_tokens"]), output: n(&u["output_tokens"]), read: n(&u["cache_read_input_tokens"]), write, long };
                let id = m["id"].as_str().unwrap_or("").to_string();
                let new = (l["timestamp"].as_str().unwrap_or("").to_string(), id.clone(), m["model"].as_str().unwrap_or("?").to_string(), t);
                if let Some((at, id, model, t)) = held.replace(new).filter(|h| h.1 != id) {
                    each(&at, Some(id), &model, t);
                }
            }
            Kind::Codex => {
                let p = &l["payload"];
                if l["type"] == "session_meta" {
                    *cwd = p["cwd"].as_str().unwrap_or("").into();
                }
                if l["type"] == "turn_context" {
                    model = p["model"].as_str().unwrap_or("?").into();
                }
                let (now, u) = (&p["info"]["total_token_usage"], &p["info"]["last_token_usage"]);
                // The same count is reported again when only the limits moved.
                if p["type"] != "token_count" || !u.is_object() || *now == total {
                    continue;
                }
                total = now.clone();
                let (read, write) = (n(&u["cached_input_tokens"]), n(&u["cache_write_input_tokens"]));
                let t = Tokens { input: n(&u["input_tokens"]).saturating_sub(read + write), output: n(&u["output_tokens"]), read, write, long: 0 };
                each(l["timestamp"].as_str().unwrap_or(""), None, &model, t);
            }
            _ => {
                if l["type"] != "PLANNER_RESPONSE" {
                    continue;
                }
                let t = Tokens { input: n(&l["input_tokens"]), output: n(&l["output_tokens"]), read: n(&l["cache_read_tokens"]), write: 0, long: 0 };
                each(l["created_at"].as_str().unwrap_or(""), None, l["model"].as_str().unwrap_or("?"), t);
            }
        }
    }
    if let Some((at, id, model, t)) = held {
        each(&at, Some(id), &model, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_dates_and_agy() {
        assert_eq!(epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch("2026-12-29T02:36:58.123Z"), Some(1798511818));
        assert_eq!(epoch("2024-02-29T00:00:00Z"), Some(1709164800));
        assert_eq!(epoch(""), None);
        let w = agy_lines("Gemini Models\tWeekly Limit Remaining\t60%\t2026-12-29T02:36:58Z\nClaude and GPT models\tFive Hour Limit Remaining\t100%\t\nnoise");
        assert_eq!((w.len(), w[0].name.as_str(), w[0].left, w[1].name.as_str(), w[1].reset), (2, "Gemini 週", 60.0, "Claude and GPT 5時間", None));
    }

    #[test]
    fn prices() {
        let r = rates(Some("mine-1 1 2 3 4".into()));
        let m = |n: &str| rate(&r, n).map(|r| r.model.as_str());
        assert_eq!((m("claude-opus-5-6"), m("claude-haiku-4-5-20251001"), m("gemini-4-neon-high")), (Some("claude-opus-5-6"), Some("claude-haiku-4-5"), Some("gemini-4-neon")));
        assert_eq!((m("claude-opus-5-9"), m("gpt-5.4-mini"), m("mine-1"), m("gpt-7")), (None, Some("gpt-5.4-mini"), Some("mine-1"), None));
        let t = Tokens { input: 1_000_000, output: 1_000_000, read: 1_000_000, write: 1_000_000, long: 500_000 };
        assert!((dollars(rate(&r, "claude-opus-5-6").unwrap(), t) - (4.0 + 20.0 + 0.2 + 2.5 + 4.0)).abs() < 1e-9);
    }

    #[test]
    fn counts_each_call_once() {
        let f = std::env::temp_dir().join(format!("utatane-calls-{}", std::process::id()));
        let count = |kind, lines: &[Value]| {
            std::fs::write(&f, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
            let (mut v, mut cwd) = (vec![], String::new());
            calls(kind, &f, &mut cwd, |_, _, m, t| v.push((m.to_string(), t.input, t.output, t.read)));
            std::fs::remove_file(&f).unwrap();
            (cwd, v)
        };
        let a = |id: &str, out: u64| json!({"type": "assistant", "cwd": "C:\\w", "message": {"id": id, "model": "m", "usage": {"input_tokens": 5, "output_tokens": out}}});
        assert_eq!(count(Kind::Claude, &[a("1", 1), a("1", 9), a("2", 3)]), ("C:\\w".into(), vec![("m".into(), 5, 9, 0), ("m".into(), 5, 3, 0)]));
        let c = |total: u64| json!({"type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": {"input_tokens": total}, "last_token_usage": {"input_tokens": 100, "cached_input_tokens": 80, "output_tokens": 7}}}});
        let (cwd, v) = count(Kind::Codex, &[json!({"type": "session_meta", "payload": {"cwd": "D:\\x"}}), json!({"type": "turn_context", "payload": {"model": "g"}}), c(1), c(1), c(2)]);
        assert_eq!((cwd.as_str(), v), ("D:\\x", vec![("g".into(), 20, 7, 80), ("g".into(), 20, 7, 80)]));
    }
}
