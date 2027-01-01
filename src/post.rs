//! News from background threads to the window thread.

use crate::{bt, camera, lyrics, media, online, sysmon};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_NEWS: u32 = WM_APP + 1;

pub enum News {
    Media(media::Media),
    Lyrics(String, Option<lyrics::Lyrics>),
    Place(Result<(f64, f64), &'static str>),
    Bluetooth(bt::Change),
    System(sysmon::Info),
    Phone(engine::phonedrop::Event),
    Folder(std::path::PathBuf),
    Weather(Option<online::Weather>),
    Agenda(Result<Vec<online::Event>, &'static str>),
    Camera(Result<camera::Frame, String>),
    /// The wallpaper was changed by hand in Windows.
    WallpaperTaken,
    LockFailed,
}

#[derive(Clone)]
pub struct Post {
    hwnd: isize,
    queue: Arc<Mutex<Vec<News>>>,
}

impl Post {
    pub fn new(hwnd: HWND) -> Self {
        Self { hwnd: hwnd.0 as isize, queue: Default::default() }
    }
    pub fn send(&self, n: News) {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).push(n);
        let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_NEWS, WPARAM(0), LPARAM(0)) };
    }
    pub fn take(&self) -> Vec<News> {
        std::mem::take(&mut *self.queue.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
