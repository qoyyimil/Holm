//! Small things from Windows. The only thing written to the registry is the "Holm" value in
//! the user's Run key, when "Start with Windows" is turned on.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("Holm");
const OLD_NAMES: [PCWSTR; 2] = [w!("Nangkring"), w!("Pulau")];

pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

/// Windows' app mode is light. Without the value in the registry, Windows takes it as light.
pub fn light() -> bool {
    let (mut on, mut size) = (1u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut on).cast()), Some(&mut size)) };
    on != 0
}

/// Autostart under the old names: move it, so two apps don't start.
pub fn adopt_autostart() {
    for old in OLD_NAMES {
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, RUN, old, RRF_RT_REG_SZ, None, None, None).is_ok() {
                set_autostart(true);
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, old);
            }
        }
    }
}

pub fn set_autostart(on: bool) {
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        } else if let Ok(exe) = std::env::current_exe() {
            let v = HSTRING::from(format!("\"{}\" --quiet", exe.display()));
            let bytes = (v.len() as u32 + 1) * 2;
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(v.as_ptr().cast()), bytes);
        }
    }
}

/// (percent, charging); None on a PC without a battery.
pub fn battery() -> Option<(u8, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    (s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100).then_some((s.BatteryLifePercent, s.ACLineStatus == 1))
}

/// Memory in use, 0..1.
pub fn memory() -> f32 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    m.dwMemoryLoad as f32 / 100.0
}

/// (idle, total) CPU time since boot, for taking the difference.
pub fn cpu_times() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = Default::default();
    let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
    (ticks(idle), ticks(kernel) + ticks(user))
}

pub fn ticks(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

pub fn beep() {
    let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
}

/// Seconds since 1970, UTC.
pub fn unix() -> i64 {
    let now = (utc_ticks() - 116_444_736_000_000_000) / 10_000_000;
    // The demo can be viewed at another hour: HOLM_SHIFT = this many minutes.
    #[cfg(feature = "demo")]
    let now = now + std::env::var("HOLM_SHIFT").ok().and_then(|m| m.parse::<i64>().ok()).unwrap_or(0) * 60;
    now
}

/// Open the file's folder in Explorer with the file selected. The file itself is not run.
pub fn reveal(path: &std::path::Path) {
    unsafe {
        let mut id = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(path), None, &mut id, 0, None).is_ok() {
            let _ = SHOpenFolderAndSelectItems(id, None, 0);
            CoTaskMemFree(Some(id.cast()));
        }
    }
}

/// Folder picker dialog. None when cancelled. Waits for the user, so call it on its own thread.
pub fn pick_folder(owner: HWND) -> Option<std::path::PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        d.Show(Some(owner)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s.map(Into::into)
    }
}

pub fn clipboard_text() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        // 13 = CF_UNICODETEXT
        let text = GetClipboardData(13).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h) as *const u16;
            if p.is_null() {
                return None;
            }
            // SAFETY: the length comes from GlobalSize, and the memory stays locked until copied.
            let all = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
            let text = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or_default());
            let _ = GlobalUnlock(h);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Copy text to the clipboard. false when another app is holding it.
pub fn copy_text(owner: HWND, text: &str) -> bool {
    let mut units: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().filter(|c| *c != 0).collect();
    units.push(0);
    unsafe {
        // Clipboard managers often hold it for a moment.
        if !(0..5).any(|i| {
            std::thread::sleep(std::time::Duration::from_millis(i * 10));
            OpenClipboard(Some(owner)).is_ok()
        }) {
            return false;
        }
        let put = || -> windows::core::Result<()> {
            EmptyClipboard()?;
            let h = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2)?;
            let p = GlobalLock(h) as *mut u16;
            if p.is_null() {
                let _ = GlobalFree(Some(h));
                return Err(windows::core::Error::from_thread());
            }
            // SAFETY: the memory was just created with exactly this size.
            std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
            let _ = GlobalUnlock(h);
            // 13 = CF_UNICODETEXT. On success the memory belongs to Windows.
            if let Err(e) = SetClipboardData(13, Some(HANDLE(h.0))) {
                let _ = GlobalFree(Some(h));
                return Err(e);
            }
            Ok(())
        };
        let done = put().is_ok();
        let _ = CloseClipboard();
        done
    }
}

/// Seconds since the mouse or keyboard was last touched.
pub fn untouched_secs() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetLastInputInfo(&mut i) };
    unsafe { GetTickCount() }.wrapping_sub(i.dwTime) / 1000
}

/// The PC clock's offset from UTC in seconds, rounded to 15 minutes.
pub fn utc_offset() -> i64 {
    let t = crate::now_local();
    let days = engine::datetime::days_from_civil(t.wYear as i32, t.wMonth as u8, t.wDay as u8);
    let local = days * 86_400 + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64;
    (local - unix() + 450).div_euclid(900) * 900
}

/// UTC time in 100 ns ticks, the same scale as GSMTC.
pub fn utc_ticks() -> i64 {
    let f = unsafe { GetSystemTimeAsFileTime() };
    (f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64
}

pub fn is_desktop(h: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut name) } as usize;
    ["WorkerW", "Progman"].contains(&String::from_utf16_lossy(&name[..n]).as_str())
}

/// A full-screen game, video, or presentation is in front.
pub fn fullscreen() -> bool {
    // The desktop, Task View, and touchpad gestures also fill the screen for a moment.
    let owner = |h| unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid
    };
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() || owner(front) == owner(unsafe { GetShellWindow() }) {
        return false;
    }
    unsafe { SHQueryUserNotificationState() }
        .is_ok_and(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
}

/// The frontmost app window on the main monitor is maximized. false when that is a smaller window or the desktop.
pub fn maximized() -> bool {
    unsafe {
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut next = GetTopWindow(None);
        while let Ok(h) = next {
            next = GetWindow(h, GW_HWNDNEXT);
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || MonitorFromWindow(h, MONITOR_DEFAULTTONULL) != main {
                continue;
            }
            // Win+D raises the desktop above the other windows.
            if is_desktop(h) {
                return false;
            }
            // Not app windows: panels and overlays, and dialogs, which belong to the window below them.
            let style = GetWindowLongW(h, GWL_STYLE) as u32;
            let over = GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE).0 != 0;
            if over || style & (WS_CAPTION | WS_MINIMIZEBOX).0 == 0 || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                continue;
            }
            // Cloaked: on another virtual desktop, or an app that Windows has suspended.
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            if cloaked == 0 {
                return IsZoomed(h).as_bool();
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    /// Puts fully transparent windows in front for a moment, without taking the focus.
    #[test]
    #[ignore]
    fn sees_maximized_windows() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let open = |style, ex, owner| unsafe {
            let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | ex, windows::core::w!("STATIC"), None, style | WS_VISIBLE, 50, 50, 300, 200, owner, None, None, None).unwrap();
            SetLayeredWindowAttributes(h, Default::default(), 0, LWA_ALPHA).unwrap();
            // A background process can't use HWND_TOP; this way the window ends up in front of the normal ones.
            for z in [HWND_TOPMOST, HWND_NOTOPMOST] {
                SetWindowPos(h, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap();
            }
            h
        };
        let big = open(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, Default::default(), None);
        assert!(super::maximized());
        let dialog = open(WS_OVERLAPPEDWINDOW, Default::default(), Some(big));
        let tool = open(WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW, None);
        assert!(super::maximized(), "a dialog or panel in front changes nothing");
        let small = open(WS_OVERLAPPEDWINDOW, Default::default(), None);
        assert!(!super::maximized(), "a smaller window is in front");
        let _ = unsafe { ShowWindow(small, SW_SHOWMINNOACTIVE) };
        assert!(super::maximized(), "the smaller window is minimized");
        let t = std::time::Instant::now();
        for _ in 0..100 { super::maximized(); }
        println!("{:?} per look", t.elapsed() / 100);
        for h in [small, tool, dialog, big] {
            let _ = unsafe { DestroyWindow(h) };
        }
    }

    #[test]
    fn offset_is_whole_quarters() {
        assert_eq!(super::utc_offset() % 900, 0);
    }

    /// Uses the real clipboard, then puts its text back. Skipped when it holds something other than text.
    #[test]
    #[ignore]
    fn copies_text() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let Some(old) = super::clipboard_text() else { return println!("clipboard is not text, skipped") };
        let hwnd = unsafe { CreateWindowExW(Default::default(), windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None) }.unwrap();
        let ok = super::copy_text(hwnd, "one\ntwo\r\n\u{1F319}\0x");
        let got = super::clipboard_text();
        assert!(super::copy_text(hwnd, &old));
        assert_eq!((ok, got.as_deref()), (true, Some("one\r\ntwo\r\n\u{1F319}x")));
        println!("clipboard ok");
    }
}