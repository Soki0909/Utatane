//! Measure the native window only when it exists and somebody is reading.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

#[derive(Default)]
pub struct Memory {
    exe: OnceLock<Option<String>>,
    sample: Mutex<Option<Sample>>,
}

struct Sample {
    pid: u32,
    at: Instant,
    mb: u64,
}

impl Memory {
    pub fn mb(&self, port: u16) -> u64 {
        let name: Vec<u16> = crate::window_class::name(port).encode_utf16().chain([0]).collect();
        let mut pid = 0;
        unsafe {
            let window = FindWindowW(name.as_ptr(), std::ptr::null());
            if !window.is_null() { GetWindowThreadProcessId(window, &mut pid); }
        }
        let mut sample = self.sample.lock().unwrap();
        if pid == 0 {
            *sample = None;
            return 0;
        }
        if let Some(s) = sample.as_ref().filter(|s| s.pid == pid && s.at.elapsed() < Duration::from_secs(5)) {
            return s.mb;
        }

        let expected = self.exe.get_or_init(|| std::env::current_exe().ok()?.with_file_name("utatane-window.exe").into_os_string().into_string().ok());
        let mb = expected.as_deref().map_or(0, |exe| window_bytes(pid, exe) >> 20);
        *sample = Some(Sample { pid, at: Instant::now(), mb });
        mb
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}

fn process(pid: u32) -> Option<Handle> {
    let p = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!p.is_null()).then(|| Handle(p))
}

fn started(p: &Handle) -> Option<u64> {
    let (mut created, mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let ok = unsafe { GetProcessTimes(p.0, &mut created, &mut exit, &mut kernel, &mut user) };
    (ok != 0).then(|| u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

fn same_exe(p: &Handle, expected: &str) -> bool {
    let mut name = [0u16; 1024];
    let mut len = name.len() as u32;
    (unsafe { QueryFullProcessImageNameW(p.0, 0, name.as_mut_ptr(), &mut len) != 0 })
        && String::from_utf16_lossy(&name[..len as usize]).eq_ignore_ascii_case(expected)
}

fn window_bytes(pid: u32, expected: &str) -> u64 {
    let Some(window) = process(pid).filter(|p| same_exe(p, expected)) else { return 0 };
    let Some(born) = started(&window) else { return 0 };
    let mut total = crate::session::private_bytes(window.0);
    // Only follow WebView2 children of this window and their own WebView2
    // children. Non-WebView child processes cannot lead to a match.
    let mut children = snapshot();
    let mut owned = vec![(pid, born)];
    let mut i = 0;
    while let Some(&(id, born)) = owned.get(i) {
        children.retain(|&(pid, parent)| {
            if parent != id { return true; }
            if let Some(p) = process(pid) {
                if let Some(time) = started(&p).filter(|&time| time >= born) {
                    total += crate::session::private_bytes(p.0);
                    owned.push((pid, time));
                }
            }
            false
        });
        i += 1;
    }
    total
}

fn snapshot() -> Vec<(u32, u32)> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE { return vec![]; }
        let snapshot = Handle(snapshot);
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = Process32FirstW(snapshot.0, &mut entry);
        let mut children = vec![];
        let name = "msedgewebview2.exe".encode_utf16().chain([0]);
        while found != 0 {
            if entry.szExeFile.iter().copied().zip(name.clone()).all(|(a, b)| a == b) {
                children.push((entry.th32ProcessID, entry.th32ParentProcessID));
            }
            found = Process32NextW(snapshot.0, &mut entry);
        }
        children
    }
}
