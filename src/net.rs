//! The only code that talks to the internet. Always HTTPS, no cookies.

use std::ffi::c_void;
use windows::core::{w, Error, Result, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const MAX_BYTES: usize = 8 << 20;

struct Handle(*mut c_void);
impl Handle {
    fn new(h: *mut c_void) -> Result<Self> {
        if h.is_null() { Err(Error::from_thread()) } else { Ok(Self(h)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// None for any failure, including any status other than 200.
pub fn get(host: &str, path: &str) -> Option<String> {
    fetch(host, path).ok().flatten()
}

fn fetch(host: &str, path: &str) -> Result<Option<String>> {
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Holm/0.6 (Windows)"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 8000)?;
        let conn = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        // No redirects or cookies, so the content never reaches another host.
        let off = (WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES).to_ne_bytes();
        WinHttpSetOption(Some(req.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off))?;
        WinHttpSendRequest(req.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut len,
            std::ptr::null_mut(),
        )?;
        if status != 200 {
            return Ok(None);
        }
        let mut body = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n)?;
            if n == 0 {
                return Ok(String::from_utf8(body).ok());
            }
            body.extend_from_slice(&buf[..n as usize]);
            if body.len() > MAX_BYTES {
                return Ok(None);
            }
        }
    }
}
