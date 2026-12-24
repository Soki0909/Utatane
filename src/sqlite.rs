//! Reads the databases Codex and Antigravity keep, with the SQLite that comes with
//! Windows. Read-only: nothing here can change them.
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "system" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut c_void) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, len: c_int, s: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_bind_text(s: *mut c_void, i: c_int, t: *const c_char, len: c_int, free: isize) -> c_int;
    fn sqlite3_step(s: *mut c_void) -> c_int;
    fn sqlite3_column_count(s: *mut c_void) -> c_int;
    fn sqlite3_column_text(s: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(s: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_finalize(s: *mut c_void) -> c_int;
}

const READ_ONLY: c_int = 1;
const ROW: c_int = 100;
/// Tells SQLite to take a copy.
const TRANSIENT: isize = -1;

pub struct Db(*mut c_void);

impl Db {
    pub fn open(file: &Path) -> Option<Self> {
        // Without this check a missing one is a harder error to tell apart.
        let name = CString::new(file.is_file().then(|| file.to_str())??).ok()?;
        let mut db = null_mut();
        unsafe {
            let ok = sqlite3_open_v2(name.as_ptr(), &mut db, READ_ONLY, std::ptr::null()) == 0;
            let db = Self(db);
            sqlite3_busy_timeout(db.0, 2000);
            ok.then_some(db)
        }
    }

    /// Hands each row to `f` as text. None if the question does not fit this database,
    /// as when a new version of the CLI has rearranged it.
    pub fn each(&self, sql: &str, args: &[&str], mut f: impl FnMut(&[String])) -> Option<()> {
        let sql = CString::new(sql).ok()?;
        let mut s = null_mut();
        unsafe {
            if sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut s, null_mut()) != 0 {
                return None;
            }
            for (i, a) in args.iter().enumerate() {
                sqlite3_bind_text(s, i as c_int + 1, a.as_ptr().cast(), a.len() as c_int, TRANSIENT);
            }
            let mut row = vec![];
            let end = loop {
                let r = sqlite3_step(s);
                if r != ROW {
                    break r;
                }
                row.clear();
                for i in 0..sqlite3_column_count(s) {
                    let t = sqlite3_column_text(s, i);
                    let n = sqlite3_column_bytes(s, i) as usize;
                    row.push(if t.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(t, n)).into_owned() });
                }
                f(&row);
            };
            sqlite3_finalize(s);
            // 101: it came to the end.
            (end == 101).then_some(())
        }
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { sqlite3_close_v2(self.0) };
    }
}

/// `name_N.sqlite` with the highest N, for the number grows with the format.
pub fn newest(dir: &Path, name: &str) -> Option<Db> {
    let n = |f: &PathBuf| f.file_name()?.to_str()?.strip_prefix(name)?.strip_suffix(".sqlite")?.strip_prefix('_')?.parse::<u32>().ok();
    let all = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path());
    Db::open(&all.filter_map(|f| Some((n(&f)?, f))).max()?.1)
}
