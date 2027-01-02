//! Looking at a Project: its Git state, its files, its note, and pictures handed to
//! an agent. Nothing here changes the user's files; the agents do that.
use crate::store::{self, App};
use axum::body::Bytes;
use axum::extract::{Path as UrlPath, Query, State as Ax};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

type S = Ax<Arc<App>>;

fn err(c: StatusCode, m: impl Into<String>) -> Response {
    (c, m.into()).into_response()
}

/// Without locks, so an agent's own Git command never fails because of a look, and
/// without the programs a repository's configuration could name.
async fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = tokio::process::Command::new("git");
    c.args(["--no-optional-locks", "--no-pager", "-c", "core.quotepath=off", "-c", "core.fsmonitor=false"]).args(args);
    c.current_dir(dir).stdin(std::process::Stdio::null()).creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW).kill_on_drop(true);
    let o = tokio::time::timeout(Duration::from_secs(20), c.output()).await.map_err(|_| "Gitの応答がありません")?.map_err(|e| format!("git: {e}"))?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().chars().take(400).collect());
    }
    let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
    if t.len() > 1 << 20 {
        let cut = (0..=1 << 20).rev().find(|i| t.is_char_boundary(*i)).unwrap();
        t.truncate(cut);
        t += "\n…（長いため省略）";
    }
    Ok(t)
}

#[derive(Deserialize)]
pub struct Look {
    project: u32,
    dir: Option<PathBuf>,
    read: Option<PathBuf>,
    /// A file to compare, or a commit to show. Neither gives the overview.
    file: Option<String>,
    commit: Option<String>,
    #[serde(default)]
    staged: bool,
}

/// Check Git's registration without reloading the list on every panel read.
async fn registered(root: &Path, dir: &Path) -> Option<PathBuf> {
    if !dir.is_absolute() || !dir.is_dir() {
        return None;
    }
    let dir_path = std::fs::canonicalize(dir).ok()?;
    let git_path = |p: &str| std::fs::canonicalize(p.trim_end_matches(['\r', '\n'])).ok();
    let common = git_path(&git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).await.ok()?)?;
    let info = git(dir, &["rev-parse", "--path-format=absolute", "--git-common-dir", "--absolute-git-dir", "--show-toplevel"]).await.ok()?;
    let mut paths = info.lines();
    let selected_common = git_path(paths.next()?)?;
    let admin = git_path(paths.next()?)?;
    if selected_common != common || git_path(paths.next()?)? != dir_path {
        return None;
    }
    if admin == common {
        if common == dir_path.join(".git") {
            return Some(dir_path);
        }
        // A Project using a separate Git directory still knows its own root.
        let top = git(root, &["rev-parse", "--show-toplevel"]).await.ok()?;
        return (git_path(&top)? == dir_path).then_some(dir_path);
    }
    if admin.parent() != Some(common.join("worktrees").as_path()) {
        return None;
    }
    let backlink = std::fs::read_to_string(admin.join("gitdir")).ok()?;
    let link = Path::new(backlink.trim_end_matches(['\r', '\n']));
    let link = if link.is_absolute() { link.to_path_buf() } else { admin.join(link) };
    (std::fs::canonicalize(link).ok()? == dir_path.join(".git")).then_some(dir_path)
}

pub async fn changes(Ax(app): S, Query(q): Query<Look>) -> Response {
    let root = app.projects.lock().unwrap().iter().find(|p| p.id == q.project).map(|p| p.root.clone());
    let Some(root) = root else { return err(StatusCode::NOT_FOUND, "Projectが見つかりません") };
    let Some(dir) = q.dir else {
        return git_response(git(&root, &["worktree", "list", "--porcelain", "-z"]).await.map(|s| {
            let trees: Vec<_> = s.split_terminator("\0\0").filter_map(|record| {
                let mut fields = record.split('\0');
                let path = fields.next()?.strip_prefix("worktree ")?;
                let branch = fields.find_map(|field| field.strip_prefix("branch refs/heads/"));
                let available = Path::new(path).is_dir()
                    && !record.split('\0').any(|f| f == "bare" || f.starts_with("prunable"));
                Some(json!({"path": path, "branch": branch, "available": available}))
            }).collect();
            json!(trees)
        }));
    };
    let Some(worktree) = registered(&root, &dir).await else {
        return err(StatusCode::NOT_FOUND, "登録されたWorktreeが見つかりません");
    };
    if let Some(relative) = q.read {
        let safe = |p: &Path| p.components().all(|c| matches!(c, std::path::Component::Normal(n) if !n.to_string_lossy().eq_ignore_ascii_case(".git")));
        if relative.as_os_str().is_empty() || !safe(&relative) {
            return err(StatusCode::NOT_FOUND, "ファイルが見つかりません");
        }
        let Ok(path) = std::fs::canonicalize(worktree.join(relative)) else {
            return err(StatusCode::NOT_FOUND, "ファイルが見つかりません");
        };
        if !path.strip_prefix(&worktree).is_ok_and(safe) || path == worktree {
            return err(StatusCode::NOT_FOUND, "ファイルが見つかりません");
        }
        return read_file(path).await;
    }
    const PLAIN: [&str; 2] = ["--no-ext-diff", "--no-textconv"];
    let r = if let Some(c) = &q.commit {
        if !(4..=64).contains(&c.len()) || !c.bytes().all(|b| b.is_ascii_hexdigit()) {
            return err(StatusCode::BAD_REQUEST, "commit");
        }
        git(&dir, &["show", "--stat", "-p", PLAIN[0], PLAIN[1], c]).await.map(Value::from)
    } else if let Some(f) = &q.file {
        // Paths come from `status`, which counts from the top of the repository.
        let f = format!(":(top,literal){f}");
        let mut args = vec!["diff", PLAIN[0], PLAIN[1]];
        if q.staged {
            args.push("--cached");
        }
        args.extend(["--", &f]);
        git(&dir, &args).await.map(Value::from)
    } else {
        let (status, log) = tokio::join!(
            git(&dir, &["status", "--porcelain=v1", "--branch", "-z", "--untracked-files=normal"]),
            git(&dir, &["log", "-30", "--format=%h%x1f%s%x1f%ct%x1f%D"])
        );
        status.map(|s| {
            let mut parts = s.split('\0').filter(|p| !p.is_empty());
            let branch = parts.next().unwrap_or("").trim_start_matches("## ").to_string();
            let mut files = vec![];
            while let Some(p) = parts.next() {
                let (Some(how), Some(name)) = (p.get(..2), p.get(3..)) else { continue };
                // A rename is followed by its old name.
                if how.contains(['R', 'C']) {
                    parts.next();
                }
                files.push(json!({"how": how, "name": name}));
            }
            let commits: Vec<_> = log.unwrap_or_default().lines().map(|l| l.split('\x1f').map(str::to_string).collect::<Vec<_>>()).collect();
            json!({"branch": branch, "files": files, "commits": commits})
        })
    };
    git_response(r)
}

fn git_response(r: Result<Value, String>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(m) if m.contains("not a git repository") => err(StatusCode::NOT_FOUND, "Gitリポジトリではありません"),
        Err(m) => err(StatusCode::CONFLICT, m),
    }
}

#[derive(Deserialize)]
pub struct At {
    path: PathBuf,
}

/// A folder's entries, a picture, or the text of a file.
pub async fn file(Query(q): Query<At>) -> Response {
    read_file(q.path).await
}

async fn read_file(p: PathBuf) -> Response {
    let read = move || -> Result<Response, String> {
        let m = p.metadata().map_err(|_| "見つかりません")?;
        if m.is_dir() {
            let mut v: Vec<_> = std::fs::read_dir(&p).map_err(|e| e.to_string())?.flatten().map(|e| (!e.path().is_dir(), e.file_name().to_string_lossy().into_owned())).filter(|(_, n)| n != ".git").collect();
            v.sort_by_key(|(f, n)| (*f, n.to_lowercase()));
            v.truncate(2000);
            return Ok(Json(json!({"path": p, "names": v.into_iter().map(|(f, n)| if f { n } else { n + "\\" }).collect::<Vec<_>>()})).into_response());
        }
        let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let picture = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "",
        };
        if m.len() > if picture.is_empty() { 2 << 20 } else { 20 << 20 } {
            return Err("大きすぎて表示できません".into());
        }
        let b = std::fs::read(&p).map_err(|e| e.to_string())?;
        // Never as HTML or SVG, which could run as this page.
        if !picture.is_empty() {
            return Ok(([(header::CONTENT_TYPE, picture), (header::X_CONTENT_TYPE_OPTIONS, "nosniff"), (header::CACHE_CONTROL, "no-store")], b).into_response());
        }
        if b[..b.len().min(8000)].contains(&0) {
            return Err("文字のファイルではありません".into());
        }
        Ok(Json(json!({"path": p, "text": String::from_utf8_lossy(&b)})).into_response())
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(r)) => r,
        Ok(Err(m)) => err(StatusCode::NOT_FOUND, m),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn note(app: &App, project: u32) -> PathBuf {
    app.data.join("notes").join(format!("{project}.md"))
}

pub async fn note_get(Ax(app): S, UrlPath(id): UrlPath<u32>) -> Response {
    Json(std::fs::read_to_string(note(&app, id)).unwrap_or_default()).into_response()
}

#[derive(Deserialize)]
pub struct Note {
    text: String,
    /// What the page had read, so that two screens do not overwrite each other.
    was: String,
}

pub async fn note_put(Ax(app): S, UrlPath(id): UrlPath<u32>, Json(n): Json<Note>) -> Response {
    let f = note(&app, id);
    if std::fs::read_to_string(&f).unwrap_or_default() != n.was {
        return err(StatusCode::CONFLICT, "別の画面で書き換えられています。開き直してください");
    }
    match std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| store::replace(&f, n.text.as_bytes())) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// Keeps a picture for an agent to open and returns its path.
pub async fn picture(Ax(app): S, b: Bytes) -> Response {
    let ext = match &b[..] {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => return err(StatusCode::UNSUPPORTED_MEDIA_TYPE, "PNG、JPEG、GIF、WebPの画像を送れます"),
    };
    let dir = app.data.join("pictures");
    let f = dir.join(format!("{}.{ext}", crate::session::hex(&crate::session::random::<8>())));
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&f, &b)) {
        Ok(()) => Json(f).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn options_get(Ax(app): S) -> Response {
    let mut o = serde_json::to_value(&*app.home.options.lock().unwrap()).unwrap();
    o["codex"] = serde_json::to_value(crate::codex::updated(&app)).unwrap();
    o["folders"] = crate::codex::trustable(&app).into();
    Json(o).into_response()
}

/// Used from each CLI's next start on.
pub async fn options_put(Ax(app): S, Json(o): Json<crate::session::Options>) -> Response {
    let b = serde_json::to_vec_pretty(&o).unwrap();
    *app.home.options.lock().unwrap() = o;
    app.refresh_awake(false);
    match store::replace(&app.data.join("settings.json"), &b).and_then(|_| app.home.prepare()) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
