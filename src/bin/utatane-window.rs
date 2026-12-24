//! The window on the PC. It is a process of its own, so closing it gives back all
//! the memory a browser takes, while the core and the agents go on.
#![windows_subsystem = "windows"]
use std::path::PathBuf;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "../window_class.rs"]
mod window_class;

thread_local!(static VIEW: std::cell::RefCell<Option<ICoreWebView2Controller>> = const { std::cell::RefCell::new(None) });

fn fit(h: HWND) {
    VIEW.with_borrow(|v| unsafe {
        if let Some(v) = v {
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let _ = v.SetBounds(r);
            // A minimised window draws nothing and lets the page rest.
            let _ = v.SetIsVisible(!IsIconic(h).as_bool());
        }
    })
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_SIZE => fit(h),
        WM_SETFOCUS => VIEW.with_borrow(|v| {
            if let Some(v) = v {
                let _ = v.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }),
        // A second start asks this one to show a session.
        WM_COPYDATA => {
            let id = (*(l.0 as *const COPYDATASTRUCT)).dwData;
            VIEW.with_borrow(|v| {
                if let Some(c) = v.as_ref().and_then(|v| v.CoreWebView2().ok()) {
                    let _ = c.PostWebMessageAsJson(&HSTRING::from(id.to_string()));
                }
            });
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

fn main() -> windows::core::Result<()> {
    let id: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(0);
    let data = std::env::var_os("UTATANE_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("utatane"));
    let port = std::env::var("UTATANE_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(18800);
    let name = HSTRING::from(window_class::name(port));
    let class_name = PCWSTR(name.as_ptr());
    unsafe {
        if let Ok(h) = FindWindowW(class_name, None) {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
            let c = COPYDATASTRUCT { dwData: id, ..Default::default() };
            SendMessageW(h, WM_COPYDATA, None, Some(LPARAM(&c as *const _ as isize)));
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let me = GetModuleHandleW(None)?.into();
        let png = include_bytes!("../../assets/icon-win.png");
        let icon = CreateIconFromResourceEx(png, true, 0x30000, 64, 64, LR_DEFAULTCOLOR).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: class_name, hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW)?, hbrBackground: CreateSolidBrush(COLORREF(0x0e0c0b)), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), class_name, w!("Utatane"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 1200, 800, None, None, Some(me), None)?;
        let dark = 1i32;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let _ = ShowWindow(h, SW_SHOWMAXIMIZED);

        let options: ICoreWebView2EnvironmentOptions = CoreWebView2EnvironmentOptions::default().into();
        // Only what we never use: no protection is switched off here. Without the GPU
        // it takes 55 MB less, and typing and heavy output measured no slower.
        options.SetAdditionalBrowserArguments(w!("--disable-extensions --disable-component-update --disable-background-networking --renderer-process-limit=1 --no-proxy-server --disable-gpu"))?;
        let folder = HSTRING::from(data.join("webview").as_os_str());
        let (tx, rx) = std::sync::mpsc::channel();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |done| CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &done).map_err(webview2_com::Error::WindowsError)),
            Box::new(move |r, e| {
                r?;
                let _ = tx.send(e);
                Ok(())
            }),
        )
        .map_err(plain)?;
        let env = rx.recv().ok().flatten().ok_or(E_FAIL)?;
        let (tx, rx) = std::sync::mpsc::channel();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |done| env.CreateCoreWebView2Controller(h, &done).map_err(webview2_com::Error::WindowsError)),
            Box::new(move |r, c| {
                r?;
                let _ = tx.send(c);
                Ok(())
            }),
        )
        .map_err(plain)?;
        let control = rx.recv().ok().flatten().ok_or(E_FAIL)?;
        if let Ok(c) = control.cast::<ICoreWebView2Controller2>() {
            let _ = c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 11, G: 12, B: 14 });
        }
        let view = control.CoreWebView2()?;
        let s = view.Settings()?;
        s.SetAreDefaultContextMenusEnabled(false)?;
        s.SetIsStatusBarEnabled(false)?;
        s.SetIsZoomControlEnabled(true)?;
        if let Ok(s) = s.cast::<ICoreWebView2Settings3>() {
            // Ctrl+P, Ctrl+F and the like belong to the terminal.
            s.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        if let Ok(s) = s.cast::<ICoreWebView2Settings4>() {
            s.SetIsPasswordAutosaveEnabled(false)?;
            s.SetIsGeneralAutofillEnabled(false)?;
        }
        let home = format!("http://127.0.0.1:{port}/");
        let mut t = 0i64;
        let ours = home.clone();
        view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, a| {
                let Some(a) = a else { return Ok(()) };
                let (mut kind, mut uri) = (COREWEBVIEW2_PERMISSION_KIND::default(), PWSTR::null());
                a.PermissionKind(&mut kind)?;
                a.Uri(&mut uri)?;
                if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ && take_pwstr(uri).starts_with(&ours) {
                    a.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                }
                Ok(())
            })),
            &mut t,
        )?;
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, a| {
                let Some(a) = a else { return Ok(()) };
                let mut uri = PWSTR::null();
                a.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                a.SetHandled(true)?;
                if uri.starts_with("https://") || uri.starts_with("http://") {
                    ShellExecuteW(None, w!("open"), &HSTRING::from(uri), None, None, SW_SHOWNORMAL);
                }
                Ok(())
            })),
            &mut t,
        )?;
        VIEW.set(Some(control));
        fit(h);
        let token = std::fs::read_to_string(data.join("token")).unwrap_or_default();
        view.Navigate(&HSTRING::from(format!("{home}?t={token}#{id}")))?;
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Some(c) = VIEW.take() {
            let _ = c.Close();
        }
    }
    Ok(())
}

fn plain(e: webview2_com::Error) -> windows::core::Error {
    match e {
        webview2_com::Error::WindowsError(e) => e,
        _ => E_FAIL.into(),
    }
}
