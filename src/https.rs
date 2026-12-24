//! Outgoing HTTPS through WinHTTP: no TLS library to carry, nothing kept between
//! requests, and the system's own certificates and proxy.
use crate::session::Res;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn opened(h: *mut c_void) -> Res<Handle> {
    if h.is_null() { Err(failed()) } else { Ok(Handle(h)) }
}

fn failed() -> String {
    format!("network error {}", unsafe { GetLastError() })
}

/// Blocks for at most about 40 s. `headers` are joined by CR LF.
pub fn request(method: &str, host: &str, path: &str, headers: &str, body: &[u8]) -> Res<(u32, Vec<u8>)> {
    let ok = |r: i32| if r == 0 { Err(failed()) } else { Ok(()) };
    unsafe {
        let s = opened(WinHttpOpen(wide("utatane").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0))?;
        ok(WinHttpSetTimeouts(s.0, 10_000, 10_000, 10_000, 10_000))?;
        let c = opened(WinHttpConnect(s.0, wide(host).as_ptr(), 443, 0))?;
        let r = opened(WinHttpOpenRequest(c.0, wide(method).as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        // A redirect would carry the authorization elsewhere.
        let never = WINHTTP_DISABLE_REDIRECTS;
        ok(WinHttpSetOption(r.0, WINHTTP_OPTION_DISABLE_FEATURE, &never as *const _ as *const _, 4))?;
        let h = wide(headers);
        ok(WinHttpSendRequest(r.0, h.as_ptr(), h.len() as u32 - 1, body.as_ptr() as *const _, body.len() as u32, body.len() as u32, 0))?;
        ok(WinHttpReceiveResponse(r.0, std::ptr::null_mut()))?;
        let (mut status, mut n) = (0u32, 4u32);
        ok(WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut status as *mut _ as *mut _, &mut n, std::ptr::null_mut()))?;
        let mut out = vec![];
        loop {
            let (mut b, mut got) = ([0u8; 4096], 0);
            ok(WinHttpReadData(r.0, b.as_mut_ptr() as *mut _, 4096, &mut got))?;
            if got == 0 || out.len() > 4 << 20 {
                return Ok((status, out));
            }
            out.extend_from_slice(&b[..got as usize]);
        }
    }
}
