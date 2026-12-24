//! One door to the user's stdio MCP servers, shared by every agent.
//!
//! Tools are listed from a catalog on disk, so listing them starts nothing. A
//! server starts at its first tool call and stops after a while without one.
use crate::session::{Job, Res};
use axum::body::Body;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const START: Duration = Duration::from_secs(60);

fn five() -> f64 {
    5.0
}

/// The entry format every MCP client already uses, plus `idleMinutes`.
#[derive(Deserialize)]
struct Spec {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: HashMap<String, String>,
    #[serde(default = "five", rename = "idleMinutes")]
    idle_minutes: f64,
}

#[derive(Deserialize)]
struct File {
    #[serde(rename = "mcpServers")]
    servers: BTreeMap<String, Spec>,
}

struct Call {
    out: UnboundedSender<Value>,
    /// The caller's own progress token, restored on the way back.
    token: Option<Value>,
}

struct Running {
    to: UnboundedSender<Value>,
    calls: Mutex<HashMap<u64, Call>>,
    next: Mutex<u64>,
    used: Mutex<Instant>,
    job: Job,
}

struct Server {
    spec: Spec,
    /// What `initialize` and `tools/list` answer.
    catalog: Mutex<Option<Value>>,
    file: PathBuf,
    run: tokio::sync::Mutex<Option<Arc<Running>>>,
}

pub struct Door(BTreeMap<String, Arc<Server>>);

/// Ends a call when its caller goes away, whatever the reason.
struct Pending {
    run: Arc<Running>,
    id: u64,
    got: UnboundedReceiver<Value>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        *self.run.used.lock().unwrap() = Instant::now();
        if self.run.calls.lock().unwrap().remove(&self.id).is_some() {
            let _ = self.run.to.send(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": self.id}}));
        }
    }
}

impl Running {
    fn call(self: &Arc<Self>, method: &str, mut params: Value) -> Pending {
        let id = {
            let mut n = self.next.lock().unwrap();
            *n += 1;
            *n
        };
        // Two agents may pick the same token; ours is unique.
        let token = params.pointer_mut("/_meta/progressToken").map(|t| std::mem::replace(t, json!(id)));
        let (out, got) = unbounded_channel();
        self.calls.lock().unwrap().insert(id, Call { out, token });
        if self.to.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).is_err() {
            self.calls.lock().unwrap().remove(&id);
        }
        Pending { run: self.clone(), id, got }
    }

    fn receive(&self, mut m: Value) {
        let mut calls = self.calls.lock().unwrap();
        if m.get("method").is_none() {
            if let Some(c) = m["id"].as_u64().and_then(|i| calls.remove(&i)) {
                let _ = c.out.send(m);
            }
        } else if m["method"] == "notifications/progress" {
            let c = m["params"]["progressToken"].as_u64().and_then(|i| calls.get(&i));
            if let Some((c, t)) = c.and_then(|c| Some((c, c.token.clone()?))) {
                m["params"]["progressToken"] = t;
                let _ = c.out.send(m);
            }
        } else if let Some(id) = m.get("id") {
            // No client capability was offered, so nothing but a ping is due an answer.
            let a = if m["method"] == "ping" {
                json!({"jsonrpc": "2.0", "id": id, "result": {}})
            } else {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not supported"}})
            };
            let _ = self.to.send(a);
        }
    }
}

pub fn version(want: &str) -> &'static str {
    VERSIONS.iter().find(|v| **v == want).unwrap_or(&VERSIONS[1])
}

/// `npx` is a script on Windows, which CreateProcess does not find by itself.
pub fn resolve(command: &str) -> PathBuf {
    let c = Path::new(command);
    if c.extension().is_some() || c.components().count() > 1 {
        return c.into();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .flat_map(|d| ["exe", "cmd", "bat"].map(|e| d.join(command).with_extension(e)))
        .find(|p| p.is_file())
        .unwrap_or_else(|| c.into())
}

async fn answer(p: &mut Pending, within: Duration) -> Res<Value> {
    let m = tokio::time::timeout(within, p.got.recv()).await.map_err(|_| "no answer in time")?.ok_or("it exited")?;
    match m.get("error") {
        Some(e) => Err(e["message"].as_str().unwrap_or("error").into()),
        None => Ok(m["result"].clone()),
    }
}

impl Server {
    async fn running(self: &Arc<Self>) -> Res<Arc<Running>> {
        let mut slot = self.run.lock().await;
        if let Some(r) = slot.as_ref().filter(|r| !r.to.is_closed()) {
            *r.used.lock().unwrap() = Instant::now();
            return Ok(r.clone());
        }
        *slot = None;
        let mut child = tokio::process::Command::new(resolve(&self.spec.command))
            .args(&self.spec.args)
            .envs(&self.spec.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("{}: {e}", self.spec.command))?;
        let job = Job::holding(child.id().ok_or("it exited at once")?)?;
        let (mut stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (to, mut rx) = unbounded_channel::<Value>();
        let r = Arc::new(Running {
            to,
            calls: Default::default(),
            next: Default::default(),
            used: Mutex::new(Instant::now()),
            job,
        });
        // The reader decides when this server is over; closing `rx` marks it so.
        let me = r.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            loop {
                tokio::select! {
                    l = lines.next_line() => match l {
                        Ok(Some(l)) => if let Ok(m) = serde_json::from_str(&l) { me.receive(m) },
                        _ => break,
                    },
                    Some(m) = rx.recv() => {
                        let line = format!("{m}\n");
                        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() { break }
                    }
                }
            }
            rx.close();
            me.job.kill();
            me.calls.lock().unwrap().clear();
            let _ = child.wait().await;
        });
        let hello = json!({"protocolVersion": VERSIONS[1], "capabilities": {}, "clientInfo": {"name": "utatane", "version": "0"}});
        let ready = async {
            let first = answer(&mut r.call("initialize", hello), START).await?;
            let _ = r.to.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
            let (mut tools, mut cursor) = (vec![], Value::Null);
            loop {
                let p = if cursor.is_null() { json!({}) } else { json!({"cursor": cursor}) };
                let mut page = answer(&mut r.call("tools/list", p), START).await?;
                tools.extend(page["tools"].as_array_mut().map(std::mem::take).unwrap_or_default());
                cursor = page["nextCursor"].take();
                if cursor.is_null() {
                    break;
                }
            }
            Ok::<_, String>(json!({"info": first["serverInfo"], "instructions": first["instructions"], "tools": tools}))
        };
        match ready.await {
            Ok(c) => {
                let mut old = self.catalog.lock().unwrap();
                if old.as_ref() != Some(&c) {
                    let _ = std::fs::write(&self.file, c.to_string());
                    *old = Some(c);
                }
            }
            Err(e) => {
                r.job.kill();
                return Err(e);
            }
        }
        let (me, idle) = (Arc::downgrade(&r), Duration::from_secs_f64(self.spec.idle_minutes.clamp(0.05, 1e4) * 60.0));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(idle.min(Duration::from_secs(15))).await;
                let Some(r) = me.upgrade().filter(|r| !r.to.is_closed()) else { return };
                if r.calls.lock().unwrap().is_empty() && r.used.lock().unwrap().elapsed() >= idle {
                    r.job.kill();
                    return;
                }
            }
        });
        *slot = Some(r.clone());
        Ok(r)
    }

    /// Only a server never seen before has to start to say what it offers.
    async fn catalog(self: &Arc<Self>) -> Res<Value> {
        if self.catalog.lock().unwrap().is_none() {
            self.running().await?;
        }
        Ok(self.catalog.lock().unwrap().clone().unwrap_or_default())
    }
}

impl Door {
    /// Reads `mcp.json` in `dir`; catalogs are kept beside it.
    pub fn open(dir: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(dir.join("mcp.json")) else { return Self(BTreeMap::new()) };
        let f: File = serde_json::from_str(&text).expect("mcp.json");
        let cache = dir.join("mcp-tools");
        std::fs::create_dir_all(&cache).expect("mcp-tools");
        let server = |(name, spec): (String, Spec)| {
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)), "mcp.json: bad name {name}");
            assert!(name != "utatane", "mcp.json: the name utatane is taken");
            let file = cache.join(format!("{name}.json"));
            let catalog = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok());
            (name, Arc::new(Server { spec, catalog: Mutex::new(catalog), file, run: Default::default() }))
        };
        Self(f.servers.into_iter().map(server).collect())
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    pub async fn post(&self, name: &str, m: Value) -> Response {
        let Some(s) = self.0.get(name) else { return StatusCode::NOT_FOUND.into_response() };
        let Some(id) = m.get("id").cloned() else { return StatusCode::ACCEPTED.into_response() };
        let r = match m["method"].as_str().unwrap_or("") {
            "ping" => Ok(json!({})),
            "initialize" => s.catalog().await.map(|c| {
                let v = version(m["params"]["protocolVersion"].as_str().unwrap_or(""));
                let mut a = json!({"protocolVersion": v, "capabilities": {"tools": {}}, "serverInfo": c["info"]});
                if c["instructions"].is_string() {
                    a["instructions"] = c["instructions"].clone();
                }
                a
            }),
            "tools/list" => s.catalog().await.map(|c| json!({"tools": c["tools"]})),
            "tools/call" => match s.running().await {
                Ok(r) => return stream(r.call("tools/call", m["params"].clone()), id),
                Err(e) => Ok(json!({"isError": true, "content": [{"type": "text", "text": format!("{name} did not start: {e}")}]})),
            },
            _ => return Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}})).into_response(),
        };
        Json(match r {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": format!("{name}: {e}")}}),
        })
        .into_response()
    }
}

/// Progress as it comes, then the result. The comment lines keep a long call
/// from looking dead to the client.
fn stream(p: Pending, id: Value) -> Response {
    let body = futures_util::stream::unfold(Some((p, id)), |s| async {
        let (mut p, id) = s?;
        let m = match tokio::time::timeout(Duration::from_secs(20), p.got.recv()).await {
            Err(_) => return Some((Ok::<_, std::convert::Infallible>(": waiting\n\n".to_string()), Some((p, id)))),
            Ok(m) => m,
        };
        let mut m = m.unwrap_or_else(|| json!({"jsonrpc": "2.0", "id": 0, "error": {"code": -32603, "message": "the server exited"}}));
        let last = m.get("method").is_none();
        if last {
            m["id"] = id.clone();
        }
        Some((Ok(format!("event: message\ndata: {m}\n\n")), (!last).then_some((p, id))))
    });
    ([(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-store")], Body::from_stream(body)).into_response()
}
