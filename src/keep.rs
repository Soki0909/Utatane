//! Conversations are the user's record of their work and must outlast the CLIs' own
//! clean-up: Claude Code deletes its files after 30 days unless told otherwise.
//!
//! Every file gets a second name (a hard link) under `conversations`. That takes no
//! space, follows what is appended, and stays when the first name is deleted.
//! Nothing here ever deletes.
use std::fs;
use std::path::{Path, PathBuf};

/// Links what is new and returns how many files that were, and how many failed.
pub fn all(sources: &[(&str, PathBuf)], to: &Path) -> (u32, u32) {
    let mut n = (0, 0);
    for (name, from) in sources {
        tree(from, &to.join(name), &mut n);
    }
    n
}

fn tree(from: &Path, to: &Path, n: &mut (u32, u32)) {
    for e in fs::read_dir(from).into_iter().flatten().flatten() {
        let (Ok(kind), f, t) = (e.file_type(), e.path(), to.join(e.file_name())) else { continue };
        if kind.is_dir() && is_workbench(&f) {
            continue;
        }
        if kind.is_dir() {
            tree(&f, &t, n);
        } else if kind.is_file() && !scratch(&f) {
            match file(&f, &t) {
                Ok(new) => n.0 += new as u32,
                // It may have been deleted since it was listed.
                Err(_) if !f.exists() => {}
                Err(_) => n.1 += 1,
            }
        }
    }
}

/// Where Antigravity's app does its work: checkouts and downloads by the ten thousand,
/// and nothing that was said.
pub fn is_workbench(f: &Path) -> bool {
    let up = |n: usize| f.ancestors().nth(n).and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().into_owned();
    ["scratch", ".tempmediaStorage", "browser_sandbox"].contains(&up(0).as_str()) && up(2) == "brain" && up(3) == "antigravity"
}

/// What a database or an editor holds only while it is open.
fn scratch(f: &Path) -> bool {
    let n = f.file_name().unwrap_or_default().to_string_lossy();
    ["-wal", "-shm", "-journal", ".lock", ".tmp"].iter().any(|e| n.ends_with(e))
}

fn same(a: &Path, b: &Path) -> std::io::Result<bool> {
    let look = |f: &Path| fs::metadata(f).and_then(|m| Ok((m.len(), m.modified()?)));
    Ok(look(a)? == look(b)?)
}

fn file(from: &Path, to: &Path) -> std::io::Result<bool> {
    if to.exists() {
        // Twice, for it may be written to between the two looks.
        if same(from, to)? || same(from, to)? {
            return Ok(false);
        }
        // The CLI put another file in its place. Both are kept.
        let old = (1..).map(|i| to.with_file_name(format!("{}.{i}", to.file_name().unwrap().to_string_lossy()))).find(|p| !p.exists()).unwrap();
        fs::rename(to, old)?;
    }
    fs::create_dir_all(to.parent().unwrap())?;
    // A copy only where a link cannot be, such as on another drive.
    fs::hard_link(from, to).or_else(|_| fs::copy(from, to).and_then(|_| {
        fs::File::options().write(true).open(to)?.set_modified(fs::metadata(from)?.modified()?)
    }))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_files_are_no_conversation() {
        assert!(is_workbench(Path::new(r"C:\u\.gemini\antigravity\brain\id\scratch")));
        assert!(!is_workbench(Path::new(r"C:\u\.gemini\antigravity\brain\id\.system_generated")));
        assert!(!is_workbench(Path::new(r"C:\u\.claude\projects\scratch")));
    }

    #[test]
    fn a_conversation_outlives_its_file() {
        let d = std::env::temp_dir().join(format!("utatane-keep-{}", std::process::id()));
        let (from, to) = (d.join("from"), d.join("to"));
        fs::create_dir_all(from.join("p/sub")).unwrap();
        let (f, kept) = (from.join("p/a.jsonl"), to.join("claude/p/a.jsonl"));
        fs::write(&f, "one\n").unwrap();
        fs::write(from.join("p/sub/b.jsonl"), "b").unwrap();
        fs::write(from.join("p/c.db-wal"), "x").unwrap();
        let run = || all(&[("claude", from.clone())], &to);
        assert_eq!(run(), (2, 0));
        // What is appended is in both, without another round.
        use std::io::Write;
        fs::File::options().append(true).open(&f).unwrap().write_all(b"two\n").unwrap();
        assert_eq!(fs::read_to_string(&kept).unwrap(), "one\ntwo\n");
        assert_eq!(run(), (0, 0));
        // Deleted by the CLI, and then the same name again with something else.
        fs::remove_file(&f).unwrap();
        assert_eq!(run(), (0, 0));
        assert_eq!(fs::read_to_string(&kept).unwrap(), "one\ntwo\n");
        fs::write(&f, "another").unwrap();
        assert_eq!(run(), (1, 0));
        assert_eq!(fs::read_to_string(&kept).unwrap(), "another");
        assert_eq!(fs::read_to_string(to.join("claude/p/a.jsonl.1")).unwrap(), "one\ntwo\n");
        fs::remove_dir_all(&d).unwrap();
    }
}
