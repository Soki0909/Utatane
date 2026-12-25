//! The notification-area icon: opens the window, and tells of things with
//! Windows' own notification and sound, whether or not a window is open.
use std::sync::{mpsc, Mutex, OnceLock};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const EVENT: u32 = WM_APP;
const TELL: u32 = WM_APP + 1;

struct Note {
    id: u32,
    title: String,
    body: String,
}

struct Tray {
    window: isize,
    notes: mpsc::Sender<Note>,
    data: std::path::PathBuf,
    port: u16,
}

static TRAY: OnceLock<Tray> = OnceLock::new();
static NOTES: OnceLock<Mutex<mpsc::Receiver<Note>>> = OnceLock::new();
/// The session the last notification was about.
static ABOUT: Mutex<u32> = Mutex::new(0);

fn fill<const N: usize>(to: &mut [u16; N], s: &str) {
    let mut n = 0;
    for c in s.chars() {
        let mut b = [0; 2];
        let u = c.encode_utf16(&mut b);
        if n + u.len() >= N {
            break;
        }
        to[n..n + u.len()].copy_from_slice(u);
        n += u.len();
    }
    to[n] = 0;
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of_val(&d) as u32;
    d.hWnd = window;
    d.uID = 1;
    d
}

pub fn icon(size: i32) -> HICON {
    let b = include_bytes!("../assets/icon-win.png");
    unsafe { CreateIconFromResourceEx(b.as_ptr(), b.len() as u32, 1, 0x30000, size, size, 0) }
}

fn add(window: HWND) {
    let mut d = data(window);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = EVENT;
    d.hIcon = icon(32);
    fill(&mut d.szTip, "Utatane");
    unsafe { Shell_NotifyIconW(NIM_ADD, &d) };
}

/// Shows the window, starting it if there is none. `id` is the session to show.
fn open(id: u32) {
    let Some(tray) = TRAY.get() else { return };
    let Some(exe) = std::env::current_exe().ok().map(|e| e.with_file_name("utatane-window.exe")) else { return };
    if let Err(e) = std::process::Command::new(exe).arg(id.to_string()).env("UTATANE_DATA", &tray.data).env("UTATANE_PORT", tray.port.to_string()).spawn() {
        crate::log(&format!("window: {e}"));
    }
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        EVENT => match lp as u32 {
            WM_LBUTTONUP => open(0),
            NIN_BALLOONUSERCLICK => open(*ABOUT.lock().unwrap()),
            WM_RBUTTONUP => {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, w!("開く"));
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(menu, MF_STRING, 2, w!("Utatane を終了（作業中のエージェントも止まります）"));
                let mut p = POINT { x: 0, y: 0 };
                GetCursorPos(&mut p);
                SetForegroundWindow(w);
                match TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, w, std::ptr::null()) {
                    1 => open(0),
                    2 => {
                        Shell_NotifyIconW(NIM_DELETE, &data(w));
                        // The jobs end with us, and with them every process tree.
                        std::process::exit(0);
                    }
                    _ => {}
                }
                DestroyMenu(menu);
            }
            _ => {}
        },
        TELL => {
            if let Ok(n) = NOTES.get().unwrap().lock().unwrap().try_recv() {
                *ABOUT.lock().unwrap() = n.id;
                let mut d = data(w);
                d.uFlags = NIF_INFO;
                d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME;
                d.hBalloonIcon = icon(64);
                fill(&mut d.szInfoTitle, &n.title);
                fill(&mut d.szInfo, if n.body.is_empty() { " " } else { &n.body });
                if Shell_NotifyIconW(NIM_MODIFY, &d) == 0 {
                    crate::log("tray: the notification was refused");
                }
                DestroyIcon(d.hBalloonIcon);
            }
        }
        // Explorer restarted and forgot every icon.
        _ if m == RegisterWindowMessageW(w!("TaskbarCreated")) => add(w),
        _ => return DefWindowProcW(w, m, wp, lp),
    }
    0
}

pub fn start(data: std::path::PathBuf, port: u16) {
    std::thread::Builder::new().stack_size(256 * 1024).spawn(move || unsafe {
        let mut c: WNDCLASSW = std::mem::zeroed();
        c.lpfnWndProc = Some(proc);
        c.hInstance = GetModuleHandleW(std::ptr::null());
        c.lpszClassName = w!("utatane-tray");
        RegisterClassW(&c);
        let null = std::ptr::null_mut();
        let window = CreateWindowExW(0, c.lpszClassName, w!("Utatane"), 0, 0, 0, 0, 0, null, null, c.hInstance, std::ptr::null());
        let (notes, rx) = mpsc::channel();
        NOTES.set(Mutex::new(rx)).ok();
        TRAY.set(Tray { window: window as isize, notes, data, port }).ok();
        add(window);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null, 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }).expect("thread");
}

/// Whether this PC is told of things too.
pub fn running() -> bool {
    TRAY.get().is_some()
}

pub fn tell(id: u32, title: &str, body: &str) {
    if let Some(t) = TRAY.get() {
        let _ = t.notes.send(Note { id, title: title.into(), body: body.into() });
        unsafe { PostMessageW(t.window as HWND, TELL, 0, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_is_told_once_the_icon_runs() {
        tell(1, "nobody", "hears this");
        assert!(!running());
        // No such window, so nothing is shown.
        let (notes, rx) = mpsc::channel();
        TRAY.set(Tray { window: 1, notes, data: "".into(), port: 0 }).ok();
        tell(2, "title", "body");
        assert!(running() && rx.try_recv().unwrap().id == 2 && rx.try_recv().is_err());
    }
}
