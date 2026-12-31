//! Keep the system available on AC, while Windows still controls its display.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Once;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::Threading::{REASON_CONTEXT, REASON_CONTEXT_0, POWER_REQUEST_CONTEXT_SIMPLE_STRING};

fn wants_request(awake: bool, ac_line: u8) -> bool {
    awake && ac_line == 1
}

static REPORTED: Once = Once::new();
fn failed(api: &str) {
    let e = std::io::Error::last_os_error();
    REPORTED.call_once(|| crate::log(&format!("{api}: {e}")));
}

struct Request(OwnedHandle);

impl Request {
    fn start() -> Option<Self> {
        let mut reason: Vec<u16> = "Utatane keeps agents and phones connected".encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: reason.as_mut_ptr() },
        };
        unsafe {
            let handle = PowerCreateRequest(&context);
            if handle == INVALID_HANDLE_VALUE {
                failed("PowerCreateRequest");
                return None;
            }
            let handle = OwnedHandle::from_raw_handle(handle);
            if PowerSetRequest(handle.as_raw_handle(), PowerRequestSystemRequired) == 0 {
                failed("PowerSetRequest");
                return None;
            }
            Some(Self(handle))
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if unsafe { PowerClearRequest(self.0.as_raw_handle(), PowerRequestSystemRequired) } == 0 {
            failed("PowerClearRequest");
        }
    }
}

#[derive(Default)]
pub struct Awake(Option<Request>);

impl Awake {
    pub fn refresh(&mut self, enabled: bool, resumed: bool) {
        let ac = if enabled {
            let mut status = SYSTEM_POWER_STATUS::default();
            if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
                failed("GetSystemPowerStatus");
                255
            } else {
                status.ACLineStatus
            }
        } else {
            255
        };
        // Windows can end a request upon user-initiated sleep.
        if resumed || !wants_request(enabled, ac) {
            self.0 = None;
        }
        if wants_request(enabled, ac) && self.0.is_none() {
            self.0 = Request::start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_requested_on_known_ac_when_enabled() {
        for ac in [0, 1, 255] {
            assert!(!wants_request(false, ac));
            assert_eq!(wants_request(true, ac), ac == 1);
        }
    }
}
