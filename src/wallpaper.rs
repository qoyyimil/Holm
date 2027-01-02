//! A wallpaper that follows the clock. The old wallpaper is noted first so it can be put back.

use crate::scene::{self, Sun};
use crate::post::{News, Post};
use crate::store::{self, OldWallpaper};
use crate::wait::{settle, wait};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;
use windows::core::{Result, HSTRING, PCWSTR, PWSTR};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DESKTOP_WALLPAPER_POSITION, DWPOS_FILL};

/// Windows' default, used when the noted one turns out to be a picture made by Holm.
const DEFAULT_DESK: &str = r"C:\Windows\Web\Wallpaper\Windows\img0.jpg";
const DEFAULT_LOCK: &str = r"C:\Windows\Web\Screen\img100.jpg";

pub enum Job {
    Paint { sun: Sun, w: u32, h: u32, desk: bool, lock: bool },
    Restore(OldWallpaper),
    RestoreLock(String),
}

/// One thread, so putting it back never gets ahead of a picture still being made.
pub fn run(rx: Receiver<Job>, post: Post) {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut turn = 0;
    while let Ok(job) = rx.recv() {
        match job {
            Job::Restore(old) => {
                let _ = restore(&old);
            }
            Job::RestoreLock(old) => {
                if let Some(file) = local_file(if ours(&old) { DEFAULT_LOCK } else { &old }) {
                    let _ = set_lock(&file);
                }
            }
            Job::Paint { sun, w, h, desk, lock } => {
                turn ^= 1;
                let Some(file) = draw(sun, w, h, turn) else { continue };
                if desk {
                    let _ = set_desk(&file);
                }
                if lock && set_lock(&file).is_err() {
                    post.send(News::LockFailed);
                }
            }
        }
    }
}

fn draw(sun: Sun, w: u32, h: u32, turn: u8) -> Option<PathBuf> {
    let file = store::path()?.with_file_name(format!("sky-{turn}.bmp"));
    std::fs::write(&file, scene::bmp(w, h, &scene::render(w, h, sun))).ok()?;
    Some(file)
}

fn set_lock(file: &Path) -> Result<()> {
    let limit = Duration::from_secs(10);
    let file = wait(StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?, limit)?;
    let op = LockScreen::SetImageFileAsync(&file)?;
    settle(&op, limit)?;
    op.GetResults()
}

/// Address of the current lock screen picture, or empty when Windows doesn't tell.
pub fn lock_image() -> String {
    LockScreen::OriginalImageFile().and_then(|u| u.RawUri()).map_or(String::new(), |u| u.to_string())
}

/// `file:///C:/a%20b.jpg` becomes `C:\a b.jpg`, if the file still exists.
fn local_file(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file:///").unwrap_or(uri).as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let hex = raw.get(i + 1..i + 3).filter(|_| raw[i] == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(match (hex, raw[i]) {
            (Some(b), _) => b,
            (None, b'/') => b'\\',
            (None, b) => b,
        });
        i += if hex.is_some() { 3 } else { 1 };
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?)).filter(|p| p.is_file())
}

fn set_desk(file: &Path) -> Result<()> {
    unsafe {
        let d = desktop()?;
        d.SetWallpaper(PCWSTR::null(), &HSTRING::from(file))?;
        d.SetPosition(DWPOS_FILL)
    }
}

fn ours(path: &str) -> bool {
    let p = Path::new(path);
    let is = |s: Option<&std::ffi::OsStr>, start: &str| s.is_some_and(|s| s.to_string_lossy().starts_with(start));
    // Versions before 0.6 wrote `langit-N.bmp`.
    let folder = p.parent().and_then(Path::file_name);
    // ASUS laptops with an OLED screen keep replacing the wallpaper with their own copy of it, so that file holds Holm's picture too.
    (is(p.file_name(), "sky-") || is(p.file_name(), "langit-")) && is(folder, "Holm") || is(folder, "AsusOLEDShifter")
}

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

unsafe fn take(s: PWSTR) -> String {
    let out = s.to_string().unwrap_or_default();
    CoTaskMemFree(Some(s.0.cast()));
    out
}

/// Each monitor's current wallpaper.
pub fn current() -> Result<OldWallpaper> {
    unsafe {
        let d = desktop()?;
        let mut files = Vec::new();
        for i in 0..d.GetMonitorDevicePathCount()? {
            let id = take(d.GetMonitorDevicePathAt(i)?);
            if let Ok(file) = d.GetWallpaper(&HSTRING::from(&id)) {
                files.push((id, take(file)));
            }
        }
        Ok(OldWallpaper { position: d.GetPosition()?.0, files })
    }
}

fn restore(old: &OldWallpaper) -> Result<()> {
    unsafe {
        let d = desktop()?;
        for (id, file) in &old.files {
            let file = if ours(file) { DEFAULT_DESK } else { file };
            let _ = d.SetWallpaper(&HSTRING::from(id), &HSTRING::from(file));
        }
        d.SetPosition(DESKTOP_WALLPAPER_POSITION(old.position))
    }
}

#[cfg(test)]
mod tests {
    /// Reads this PC's wallpaper without changing it.
    #[test]
    #[ignore]
    fn reads_the_current_one() {
        let _ = unsafe { super::CoInitializeEx(None, super::COINIT_APARTMENTTHREADED) };
        let now = super::current().unwrap();
        println!("{} monitors, all set: {}", now.files.len(), now.files.iter().all(|f| !f.1.is_empty()));
        assert!(!now.files.is_empty());
    }

    /// Replaces the real wallpaper and lock screen, then puts the wallpaper back.
    #[test]
    #[ignore]
    fn swaps_for_real() {
        let _ = unsafe { super::CoInitializeEx(None, super::COINIT_APARTMENTTHREADED) };
        let (old, old_lock) = (super::current().unwrap(), super::lock_image());
        let file = super::draw(super::scene::sun(crate::sys::unix(), -6.2, 106.8), 1920, 1200, 0).unwrap();
        super::set_desk(&file).unwrap();
        // Coming from a slideshow or Spotlight, Windows needs a moment to switch.
        std::thread::sleep(super::Duration::from_secs(2));
        assert!(super::current().unwrap().files.iter().all(|f| super::ours(&f.1)));
        super::restore(&old).unwrap();
        std::thread::sleep(super::Duration::from_secs(2));
        assert!(super::current().unwrap().files.iter().all(|f| !super::ours(&f.1)));
        super::set_lock(&file).unwrap();
        println!("lock before: {old_lock:?}, after: {:?}", super::lock_image());
    }

    #[test]
    fn reads_file_addresses() {
        let file = std::env::temp_dir().join(format!("holm test {}.txt", std::process::id()));
        std::fs::write(&file, "x").unwrap();
        let uri = format!("file:///{}", file.display()).replace('\\', "/").replace(' ', "%20");
        assert_eq!(super::local_file(&uri), Some(file.clone()));
        std::fs::remove_file(&file).unwrap();
        assert_eq!((super::local_file(&uri), super::local_file("")), (None, None));
    }

    #[test]
    fn knows_its_own_files() {
        for name in ["sky-1.bmp", "langit-1.bmp"] {
            assert!(super::ours(&format!(r"C:\Users\a\AppData\Roaming\Holm\{name}")));
            assert!(!super::ours(&format!(r"C:\Users\a\Pictures\{name}")));
        }
        assert!(super::ours(r"C:\Users\a\AppData\Local\Packages\x\LocalState\AsusOLEDShifter\Shift-SDC41A0#4&58d#{e6f0}-0.jpg"));
        assert!(!super::ours(""));
    }
}
