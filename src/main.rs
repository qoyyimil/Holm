//! Holm: a dynamic island for Windows.
#![windows_subsystem = "windows"]

mod sky;
mod bt;
mod camera;
mod drop;
mod gfx;
mod today;
mod glass;
mod scene;
mod logic;
mod lyrics;
mod eyes;
mod media;
mod net;
mod online;
mod pages;
mod panel;
mod phone;
mod post;
mod prayer;
mod store;
mod sys;
mod sysmon;
mod wait;
mod wallpaper;
mod widget;

use engine::lang::{self, tr};
use gfx::*;
use engine::phonedrop::Event;
use engine::prayer::Prayer;
use logic::*;
use media::{Cmd, Media};
use post::{News, Post, WM_NEWS};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use store::{Data, Idle, Page, Speed, Task, Theme};
use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The app was opened again while already running: show the settings.
const WM_SETTINGS: u32 = WM_APP + 2;
/// Redder than Ember, so a warning is never mistaken for the accent.
pub const RED: Rgb = (0.94, 0.24, 0.36);
const RELOCATE: Duration = Duration::from_secs(3 * 3600);

#[derive(Clone, Copy)]
pub enum Act {
    Go(Page),
    Settings,
    SettingsPrayer,
    Pin,
    Toggle,
    Next,
    Prev,
    Seek(Rect),
    FocusToggle,
    FocusReset,
    FocusLess,
    FocusMore,
    TaskField,
    TaskDone(usize),
    TaskDrop(usize),
    TasksClear,
    ShelfItem(usize),
    ShelfDrop(usize),
    ShelfClear,
    /// true: send the shelf to the phone. false: receive files from the phone.
    PhoneStart(bool),
    PhoneStop,
    Answer(u64, bool),
    StopAdhan,
    NoteField,
    /// Turn the camera mirror on or off.
    Mirror,
}

pub enum Notice {
    Power(u8, bool),
    Bluetooth(bt::Change),
    Prayer { prayer: Prayer, time: String, adhan: bool },
    /// `text`: a snippet of the text about to be sent, when it isn't files.
    Ask { id: u64, from: String, count: usize, size: u64, text: Option<String> },
    Info(&'static str, String),
    /// (event title, when)
    Event(String, String),
}

impl Notice {
    /// It has buttons, so don't open the island when the cursor comes near.
    fn buttons(&self) -> bool {
        matches!(self, Notice::Ask { .. } | Notice::Prayer { adhan: true, .. })
    }
}

struct Press {
    at: POINT,
    x: f32,
    moved: bool,
    shelf: Option<usize>,
    /// Pressed below the clock row while open, so not meant to drag the island.
    fixed: bool,
    /// Pressed while the content was already fully open.
    was_open: bool,
}

pub struct App {
    hwnd: HWND,
    post: Post,
    /// None only while a frame is being drawn.
    gfx: Option<Gfx>,
    pub data: Data,
    file: Option<PathBuf>,
    media: Media,
    cmd: Sender<Cmd>,
    lyrics: Option<lyrics::Lyrics>,
    lyrics_key: String,
    lyrics_job: Sender<lyrics::Job>,
    pub prayer: prayer::Schedule,
    pub locating: bool,
    located: Option<Instant>,
    system: sysmon::Info,
    system_open: Sender<bool>,
    system_was: bool,
    bluetooth: bt::Bluetooth,
    phone: Option<phone::Phone>,
    page: Page,
    open: bool,
    /// When to open or close after the cursor enters or leaves.
    change_at: Option<Instant>,
    mouse: Option<(f32, f32)>,
    press: Option<Press>,
    pinned: bool,
    /// Files from outside are being dragged over the island.
    incoming: bool,
    /// A file from the shelf is being dragged out.
    outgoing: bool,
    typing: bool,
    /// Typed text goes to the note, not to a new task.
    on_note: bool,
    note_dirty: bool,
    input: String,
    /// First half of an emoji from WM_CHAR.
    half: Option<u16>,
    scroll: usize,
    w: Spring,
    h: Spring,
    /// 0 = pill, 1 = open.
    p: Spring,
    fade: Spring,
    hits: Vec<(Rect, Act)>,
    notice: Option<(Notice, Instant)>,
    focus: Focus,
    battery: Option<(u8, bool)>,
    /// The theme in use; never Auto.
    pub theme: Theme,
    /// Windows is in light mode.
    pub light: bool,
    glass: bool,
    blur: Option<glass::Blur>,
    blur_id: u64,
    last_grab: Instant,
    /// What was drawn last; the screen is only redrawn when this changes.
    shown: (u64, u64),
    hidden: bool,
    /// A maximized app is in front, so the closed island slips behind the top edge. News still shows.
    pub covered: bool,
    /// None: check at the next wake-up.
    last_cover: Option<Instant>,
    animate: bool,
    start: Instant,
    last_frame: Instant,
    last_tick: Instant,
    ticks: u32,
    dirty: bool,
    want_panel: Option<panel::Section>,
    panel_dirty: bool,
    online: Sender<online::Want>,
    pub weather: Option<online::Weather>,
    /// None until a calendar has been read.
    pub agenda: Option<std::result::Result<Vec<online::Event>, &'static str>>,
    /// Start time of the event last announced.
    reminded: i64,
    camera: Option<camera::Camera>,
    /// The latest camera frame and its number.
    selfie: Option<(u64, camera::Frame)>,
    camera_note: String,
    /// The lyric line at the centre, moving smoothly; -1 = before the first line.
    verse: Spring,
    /// 0 = one pill, 1 = the timer has split off into a bubble.
    twin: Spring,
    eyes: eyes::Eyes,
    painter: Sender<wallpaper::Job>,
    /// When the wallpaper was last drawn, in steps of 10 minutes.
    painted: Option<i64>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn now_local() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

fn screen() -> (RECT, f32) {
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (i.rcMonitor, x as f32 / 96.0)
    }
}

/// Width of the outward curve at the top corners when the island is fully open.
const EAR: f32 = 21.0;
/// The bubble's radius, and how far its centre sits from the pill's right edge.
const DROP: f32 = 18.0;
const DROP_AT: f32 = 29.0;
/// The eyes close after the mouse and keyboard go untouched for this many seconds.
const AWAY: u32 = 180;
/// How often to check whether a maximized app is in front.
const COVER: Duration = Duration::from_millis(250);
/// Ms at the top edge before the island opens over a maximized app, so aiming at a browser tab doesn't open it.
const COVERED_OPEN: u64 = 200;

fn maximized() -> bool {
    if cfg!(feature = "demo") {
        return std::env::var("HOLM_DEMO").is_ok_and(|v| v.split(',').any(|w| w == "covered"));
    }
    sys::maximized()
}

fn light_now() -> bool {
    if cfg!(feature = "demo") {
        return std::env::var("HOLM_DEMO").is_ok_and(|v| v.split(',').any(|w| w == "light"));
    }
    sys::light()
}

fn indonesian() -> bool {
    if cfg!(feature = "demo") {
        return std::env::var("HOLM_DEMO").is_ok_and(|v| v.split(',').any(|w| w == "indonesian"));
    }
    lang::is_indonesian(unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() })
}

impl App {
    fn new(hwnd: HWND, post: Post, cmd: Sender<Cmd>, lyrics_job: Sender<lyrics::Job>, system_open: Sender<bool>, online: Sender<online::Want>, painter: Sender<wallpaper::Job>) -> Result<Self> {
        let bluetooth = bt::Bluetooth::start(post.clone());
        let now = Instant::now();
        let mut on = BOOL(1);
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default());
        }
        let file = if cfg!(feature = "demo") { None } else { store::path() };
        let mut app = Self {
            hwnd,
            post,
            gfx: Some(Gfx::new()?),
            data: file.as_deref().map(store::load_or_adopt).unwrap_or_default(),
            file,
            media: Media::default(),
            cmd,
            lyrics: None,
            lyrics_key: String::new(),
            lyrics_job,
            prayer: prayer::Schedule::new(),
            locating: false,
            located: None,
            system: Default::default(),
            system_open,
            system_was: false,
            bluetooth,
            phone: None,
            page: Page::Today,
            open: false,
            change_at: None,
            mouse: None,
            press: None,
            pinned: false,
            incoming: false,
            outgoing: false,
            typing: false,
            on_note: false,
            note_dirty: false,
            input: String::new(),
            half: None,
            scroll: 0,
            w: Spring::new(60.0),
            h: Spring::new(36.0),
            p: Spring::new(0.0),
            fade: Spring::new(1.0),
            hits: Vec::new(),
            notice: None,
            focus: Focus::new(),
            battery: sys::battery(),
            theme: Theme::Solid,
            light: false,
            glass: false,
            blur: None,
            blur_id: 0,
            last_grab: now,
            shown: (0, 0),
            hidden: false,
            covered: false,
            last_cover: None,
            animate: on.as_bool(),
            start: now,
            last_frame: now,
            last_tick: now,
            ticks: 0,
            dirty: true,
            want_panel: None,
            panel_dirty: false,
            online,
            weather: None,
            agenda: None,
            reminded: 0,
            camera: None,
            selfie: None,
            camera_note: String::new(),
            verse: Spring::new(-1.0),
            twin: Spring::new(0.0),
            eyes: eyes::Eyes::new(),
            painter,
            painted: None,
        };
        app.apply();
        Ok(app)
    }

    /// Settings or lists changed: save, then apply.
    pub fn changed(&mut self) {
        if let Some(f) = &self.file {
            if store::save(f, &self.data).is_err() {
                self.show(Notice::Info(tr("Pengaturannya gagal disimpan", "Couldn't save your settings"), String::new()), 5.0);
            }
        }
        self.apply();
    }

    fn sync(&mut self) {
        if cfg!(feature = "demo") {
            return;
        }
        let place = self.prayer.place.as_ref().filter(|_| self.data.weather).map(|p| (p.lat, p.lng));
        if place.is_none() {
            self.weather = None;
        }
        if self.data.calendar.is_none() {
            self.agenda = None;
        }
        let _ = self.online.send(online::Want { place, calendar: self.data.calendar.clone() });
    }

    pub fn apply(&mut self) {
        if !self.data.on(self.page) {
            self.page = self.data.tabs().next().unwrap_or(Page::Today);
        }
        self.bluetooth.switch(self.data.notify_bluetooth && cfg!(not(feature = "demo")));
        self.prayer.refresh(&self.data, sys::unix());
        self.theme = self.theme_now();
        self.light = light_now();
        let want = self.theme == Theme::Glass;
        self.glass = glass::exclude(self.hwnd, want) && want || want && cfg!(feature = "demo");
        self.blur = None;
        if !self.data.on(Page::Prayer) || self.data.sound != store::Sound::Adhan {
            self.prayer.stop();
        }
        if !self.data.on(Page::Shelf) {
            self.stop_phone();
        }
        if let Some(p) = self.phone.as_ref().filter(|p| p.send) {
            p.server.set_offer(self.data.shelf.clone());
        }
        self.look_up_lyrics();
        self.sync();
        self.scroll = self.scroll.min(self.max_scroll());
        self.dirty = true;
        self.panel_dirty = true;
    }

    /// No city chosen yet: a guess from the PC's time zone, on the equator.
    fn sun(&self) -> scene::Sun {
        let (lat, lng) = self.prayer.place.as_ref().map_or((0.0, sys::utc_offset() as f64 / 240.0), |p| (p.lat, p.lng));
        scene::sun(sys::unix(), lat, lng)
    }

    fn theme_now(&self) -> Theme {
        match self.data.theme {
            Theme::Auto if self.sun().is_dusk() => Theme::Sunset,
            Theme::Auto => Theme::Solid,
            t => t,
        }
    }

    pub fn toggle_lock(&mut self) {
        match self.data.lock.take() {
            Some(old) => {
                let _ = self.painter.send(wallpaper::Job::RestoreLock(old));
            }
            None => {
                self.data.lock = Some(wallpaper::lock_image());
                self.painted = None;
                self.paint(false);
            }
        }
    }

    /// The old wallpaper is noted before it is replaced, then put back when this is turned off.
    pub fn toggle_wallpaper(&mut self) {
        match self.data.wallpaper.take() {
            Some(old) => {
                let _ = self.painter.send(wallpaper::Job::Restore(old));
            }
            None => {
                self.data.wallpaper = wallpaper::current().ok();
                self.painted = None;
                self.paint(true);
            }
        }
    }

    fn paint(&mut self, first: bool) {
        let turn = sys::unix().div_euclid(600);
        let (desk, lock) = (self.data.wallpaper.is_some(), self.data.lock.is_some());
        if !desk && !lock || self.painted == Some(turn) || cfg!(feature = "demo") {
            return;
        }
        self.painted = Some(turn);
        let m = screen().0;
        let (w, h) = ((m.right - m.left).max(1) as u32, (m.bottom - m.top).max(1) as u32);
        let _ = self.painter.send(wallpaper::Job::Paint { sun: self.sun(), w, h, first, desk, lock });
    }

    fn save_note(&mut self) {
        if std::mem::take(&mut self.note_dirty) {
            if let Some(f) = &self.file {
                let _ = store::save(f, &self.data);
            }
        }
    }

    fn look_up_lyrics(&mut self) {
        let on = self.data.lyrics && self.data.on(Page::Music) && self.media.present;
        let key = if on { self.media.key() } else { String::new() };
        if key == self.lyrics_key {
            return;
        }
        self.lyrics = None;
        self.lyrics_key = key.clone();
        if on {
            let m = &self.media;
            let track = engine::lrclib::TrackQuery {
                title: m.title.clone(),
                artist: m.artist.clone(),
                album: m.album.clone(),
                duration_s: (m.end / 10_000_000) as u32,
            };
            let _ = self.lyrics_job.send(lyrics::Job { key, track, browser: m.browser() });
        }
    }

    pub fn locate(&mut self) {
        if self.locating || cfg!(feature = "demo") {
            return;
        }
        self.locating = true;
        self.located = Some(Instant::now());
        let post = self.post.clone();
        std::thread::spawn(move || post.send(News::Place(prayer::ask_location())));
    }

    pub fn song_pos(&self) -> f64 {
        let m = &self.media;
        position(m.pos, m.updated, sys::utc_ticks(), m.playing, m.end)
    }

    fn show(&mut self, n: Notice, secs: f32) {
        // A request from the phone is waiting for an answer; other news must not cover it.
        if matches!(self.notice, Some((Notice::Ask { .. }, _))) && !matches!(n, Notice::Ask { .. }) {
            return;
        }
        if n.buttons() {
            self.open = false;
            self.change_at = None;
        }
        self.notice = Some((n, Instant::now() + Duration::from_secs_f32(secs)));
        self.dirty = true;
    }

    fn set_open(&mut self, open: bool) {
        self.change_at = None;
        // A cursor that returns while the island is still closing stays on the same tab.
        if open && !self.open && self.phone.is_none() && self.p.x < 0.5 {
            let first = self.data.tabs().next();
            if let Some(first) = first {
                self.go(first);
                self.fade.snap();
            }
        }
        if open && !self.open {
            // Glass needs a copy as large as its new size before the animation starts. When closing, the old copy is large enough.
            self.blur = None;
            self.sync();
        }
        self.open = open;
        self.dirty = true;
    }

    /// (open delay ms, close delay ms, spring stiffness when growing, when closing)
    fn pace(&self) -> (u64, u64, f32, f32) {
        match self.data.speed {
            Speed::Instant => (0, 0, f32::INFINITY, f32::INFINITY),
            Speed::Fast => (30, 60, 700.0, 1600.0),
            Speed::Relaxed => (150, 300, 260.0, 500.0),
        }
    }

    fn soon(&self, ms: u64) -> Option<Instant> {
        Some(Instant::now() + Duration::from_millis(ms))
    }

    /// Close shortly, unless there is a reason to stay open.
    fn close_soon(&mut self) {
        self.change_at = if self.open && !self.stays() { self.soon(self.pace().1) } else { None };
    }

    /// Stays open even when the cursor leaves: pinned, typing, a QR being scanned, or files being dragged.
    fn stays(&self) -> bool {
        self.typing || self.pinned || self.incoming || self.outgoing || self.phone.is_some() && self.page == Page::Shelf
    }

    fn go(&mut self, p: Page) {
        if p != self.page {
            self.page = p;
            self.scroll = 0;
            self.fade = Spring::new(0.0);
            self.fade.to = 1.0;
        }
    }

    fn news(&mut self, n: News) {
        match n {
            News::Media(m) => {
                self.media = m;
                self.look_up_lyrics();
            }
            News::Lyrics(key, found) => {
                if key == self.lyrics_key {
                    self.lyrics = found;
                }
            }
            News::Place(found) => {
                self.locating = false;
                // A city picked by hand while Windows was still searching is kept.
                if self.data.auto_place {
                    self.prayer.locate(&mut self.data, found);
                    self.changed();
                }
            }
            News::Bluetooth(c) => self.show(Notice::Bluetooth(c), 4.0),
            News::System(i) => self.system = i,
            News::Phone(e) => self.phone_event(e),
            News::Folder(p) => {
                self.data.inbox = Some(p);
                // An open QR still uses the old folder. Let a running transfer finish.
                if self.phone.as_ref().is_some_and(|p| !p.send && !p.server.busy()) {
                    self.stop_phone();
                }
                self.changed();
            }
            // A brief failure: keep the last numbers.
            News::Weather(w) => {
                if w.is_some() && self.data.weather {
                    self.weather = w;
                }
            }
            News::Agenda(a) => {
                if self.data.calendar.is_some() && (a.is_ok() || !matches!(self.agenda, Some(Ok(_)))) {
                    self.agenda = Some(a);
                }
            }
            News::Camera(found) => {
                match found {
                    Ok(f) if self.camera.is_some() => self.selfie = Some((self.selfie.as_ref().map_or(0, |s| s.0 + 1), f)),
                    Ok(_) => {}
                    Err(why) => (self.camera, self.selfie, self.camera_note) = (None, None, why),
                }
                // Thirty times per second, and the settings window doesn't use it.
                self.dirty = true;
                return;
            }
            News::LockFailed => {
                self.data.lock = None;
                self.changed();
                self.show(Notice::Info(tr("Layar kunci nggak bisa diganti di PC ini", "This PC doesn't allow changing the lock screen"), String::new()), 5.0);
            }
            News::WallpaperTaken => {
                self.data.wallpaper = None;
                self.changed();
            }
        }
        self.dirty = true;
        self.panel_dirty = true;
    }

    fn phone_event(&mut self, e: Event) {
        match e {
            Event::Ask(a) => {
                let size = a.total();
                self.show(Notice::Ask { id: a.id, from: a.from, count: a.files.len(), size, text: a.text.as_deref().map(phone::preview) }, 50.0);
                sys::beep();
            }
            Event::AskEnded { id } => {
                if matches!(&self.notice, Some((Notice::Ask { id: i, .. }, _)) if *i == id) {
                    self.notice = None;
                }
            }
            Event::Received { paths, .. } => {
                let n = paths.len();
                self.data.shelve(paths);
                self.changed();
                self.show(Notice::Info(tr("File dari HP udah masuk rak", "Phone files are on the shelf"), lang::files(n)), 4.0);
            }
            Event::Text { text, .. } => {
                let n = if sys::copy_text(self.hwnd, &text) {
                    Notice::Info(tr("Teks dari HP tersalin", "Phone text copied"), phone::preview(&text))
                } else {
                    Notice::Info(tr("Teksnya gagal disalin", "Couldn't copy the text"), tr("Kirim lagi", "Send it again").into())
                };
                self.show(n, 5.0);
            }
            Event::Failed { .. } => self.show(Notice::Info(tr("Gagal nerima file dari HP", "Couldn't receive the files"), tr("Coba lagi", "Try again").into()), 5.0),
            Event::Sent => {
                if let Some(p) = &mut self.phone {
                    p.sent += 1;
                }
            }
            Event::Visit { .. } | Event::Progress { .. } => {}
        }
    }

    fn stop_phone(&mut self) {
        if let Some(p) = self.phone.take() {
            // Closing the server can take a moment, so not on the window thread.
            std::thread::spawn(move || p.server.stop());
            if matches!(self.notice, Some((Notice::Ask { .. }, _))) {
                self.notice = None;
            }
        }
    }

    /// Once per second: prayers and full screen.
    fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        let pray = self.data.on(Page::Prayer);
        if pray || self.data.on(Page::Sky) {
            if self.data.auto_place && self.located.is_none_or(|t| t.elapsed() > RELOCATE) {
                self.locate();
            }
            if let Some((prayer, loud)) = self.prayer.tick(&self.data, sys::unix()).filter(|_| pray) {
                let adhan = loud && self.prayer.ring(self.data.sound, prayer);
                let time = self.prayer.today.map_or(String::new(), |t| self.prayer.hhmm(t.prayer(prayer)));
                // The adhan recording is 86 seconds long.
                self.show(Notice::Prayer { prayer, time, adhan }, if adhan { 88.0 } else { 20.0 });
            }
        }
        if self.phone.as_ref().is_some_and(|p| !p.server.busy() && p.server.idle_secs() > phone::IDLE_SECS) {
            self.stop_phone();
        }
        self.eyes.away = sys::untouched_secs() >= AWAY;
        self.save_note();
        if self.theme != self.theme_now() || self.light != light_now() {
            self.apply();
        }
        let now = sys::unix();
        let soon = self.agenda.iter().flatten().flatten().find(|e| !e.all_day && e.start > now && e.start - now <= 600 && e.start != self.reminded);
        if let Some(e) = soon {
            self.reminded = e.start;
            let n = Notice::Event(e.title.clone(), online::when(e, now, sys::utc_offset()));
            self.show(n, 8.0);
        }
        let hide = self.data.hide_fullscreen && sys::fullscreen();
        if hide != self.hidden {
            self.hidden = hide;
            self.open = false;
            self.dirty = true;
            unsafe {
                let _ = ShowWindow(self.hwnd, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
        }
        if !hide {
            self.paint(false);
        }
        widget::sync(self, self.data.widget && !hide);
        if !hide && self.ticks % 5 == 0 {
            // Another topmost window may cover the island.
            unsafe {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    /// Windows reports that the charger or the battery changed.
    fn power(&mut self) {
        let b = sys::battery();
        if let (Some(old), Some(new), true) = (self.battery, b, self.data.notify_power) {
            if old.1 != new.1 {
                self.show(Notice::Power(new.0, new.1), 3.0);
            }
        }
        self.battery = b;
        self.dirty = true;
    }

    /// A fingerprint of every visible number that changes on its own over time.
    fn visible(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        now_local().wMinute.hash(&mut h);
        if self.focus.running() {
            self.focus.left_secs(Instant::now()).hash(&mut h);
        }
        self.countdown().map(|c| c.1).hash(&mut h);
        if self.media.playing {
            if self.open && matches!(self.page, Page::Music | Page::Today) {
                (self.song_pos() as u64).hash(&mut h);
            }
            self.lyrics.as_ref().map(|l| l.line_index_at(self.song_pos())).hash(&mut h);
        }
        h.finish()
    }

    /// Run the animation, draw if needed, and return the ms until the next call (0 = next frame).
    fn update(&mut self) -> u32 {
        let now = Instant::now();
        if now - self.last_tick >= Duration::from_secs(1) {
            self.last_tick = now;
            self.tick();
        }
        // A finished timer and news are checked on every wake-up, not at the next second.
        if let Some(work) = self.focus.tick(now) {
            let n = if work { (tr("Fokus kelar", "Focus session done"), tr("Istirahat 5 menit", "5-minute break")) } else { (tr("Istirahat kelar", "Break's over"), tr("Lanjut lagi, yuk", "Ready to go again?")) };
            self.show(Notice::Info(n.0, n.1.into()), 6.0);
            if work { self.eyes.cheer() }
            sys::beep();
        }
        if self.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.notice = None;
            self.dirty = true;
        }
        let watching = self.open && self.page == Page::System && !self.hidden;
        if watching != self.system_was {
            self.system_was = watching;
            let _ = self.system_open.send(watching);
        }
        if self.camera.is_some() && (!self.open || self.page != Page::Today || self.hidden) {
            (self.camera, self.selfie) = (None, None);
        }
        if self.hidden {
            return 1000;
        }
        if self.change_at.is_some_and(|t| now >= t) {
            self.set_open(!self.open);
        }
        if self.last_cover.is_none_or(|t| now - t >= COVER) {
            self.last_cover = Some(now);
            let covered = self.data.hide_maximized && maximized();
            self.dirty |= std::mem::replace(&mut self.covered, covered) != covered;
        }
        self.follow();
        let (w, h) = if self.open { self.open_size() } else { self.rest_size() };
        (self.w.to, self.h.to, self.p.to) = (w, h, if self.open { 1.0 } else { 0.0 });
        let twin = if self.twin() { 1.0 } else { 0.0 };
        if self.twin.to != twin {
            // The old glass copy doesn't cover the bubble yet.
            (self.twin.to, self.blur) = (twin, None);
        }
        let eyes = self.look(now);
        // Start slightly early, so the line reaches the centre right on time.
        self.verse.to = self.lyrics.as_ref().and_then(|l| l.line_index_at(self.song_pos() + 0.2)).map_or(-1.0, |i| i as f32);
        if !self.open || self.page != Page::Music || (self.verse.to - self.verse.x).abs() > 3.0 {
            self.dirty |= self.open && self.verse.moving();
            self.verse.snap();
        }
        let moving = self.moving();
        let dt = (now - self.last_frame).as_secs_f32();
        let bars = self.bars_move() && dt >= 0.066;
        let seen = self.visible();
        let changed = std::mem::replace(&mut self.shown.0, seen) != seen;
        // Glass: whatever is behind the island can change at any time. During an animation the old copy stays in use.
        let stale = Duration::from_millis(if self.open { 500 } else { 1000 });
        let behind = self.glass && (self.blur.is_none() || !moving && now - self.last_grab >= stale) && self.regrab();
        if moving || self.dirty || bars || changed || behind {
            self.last_frame = now;
            let dt = dt.min(0.034);
            // As on a Mac: a slight bounce when growing, straight to rest when closing.
            let grows = self.open || self.notice.is_some();
            let (k, calm) = if grows { (self.pace().2, 0.75) } else { (self.pace().3, 1.0) };
            let still = !self.animate || k.is_infinite();
            for (s, k, calm, eps) in [
                (&mut self.w, k, calm, 0.3), (&mut self.h, k, calm, 0.3), (&mut self.p, k, 1.0, 0.004), (&mut self.fade, k, 1.0, 0.02),
                (&mut self.verse, 110.0, 0.9, 0.004), (&mut self.twin, 190.0, 0.62, 0.004),
            ] {
                if still { s.snap() } else { s.step(dt, k, calm, eps) }
            }
            self.dirty = false;
            self.render();
        }
        if self.moving() || self.press.as_ref().is_some_and(|p| p.moved) {
            return 0;
        }
        let mut next = 1000 - (now - self.last_tick).as_millis().min(999) as u32;
        next = next.min(eyes);
        if self.data.hide_maximized {
            next = next.min(COVER.as_millis() as u32);
        }
        if self.focus.running() {
            next = next.min((self.focus.left(now).as_millis() % 1000) as u32 + 1);
        }
        if self.media.playing && self.lyrics.is_some() && !self.covered {
            next = next.min(200);
        }
        if self.glass {
            next = next.min(stale.as_millis() as u32);
        }
        if self.bars_move() {
            next = next.min(66);
        }
        for t in [self.change_at, self.notice.as_ref().map(|n| n.1)].into_iter().flatten() {
            next = next.min(t.saturating_duration_since(now).as_millis() as u32 + 1);
        }
        next
    }

    fn moving(&self) -> bool {
        [&self.w, &self.h, &self.p, &self.fade, &self.verse, &self.twin].iter().any(|s| s.moving())
    }

    fn bars_move(&self) -> bool {
        self.data.bars && self.animate && !self.open && !self.covered && self.music_on() && self.notice.is_none()
    }

    /// (screen point, width, height, scale, content offset) of the window at the current size.
    fn place(&self) -> (POINT, i32, i32, f32, f32) {
        self.place_at(self.w.x.max(20.0), self.h.x.max(6.0), self.split())
    }

    /// The main monitor and the island's scale on it: never so large that an open page is wider than the screen.
    fn canvas(&self) -> (RECT, f32) {
        let (mon, dpi) = screen();
        (mon, (dpi * self.data.size.scale() * pages::DENSE).min((mon.right - mon.left) as f32 / (pages::CARD * pages::PAGE + 2.0 * EAR)))
    }

    /// How far the bubble has come off. It melts back as soon as the island opens.
    fn split(&self) -> f32 {
        self.twin.x.max(0.0) * (1.0 - self.p.x * 2.5).clamp(0.0, 1.0)
    }

    fn place_at(&self, w: f32, h: f32, split: f32) -> (POINT, i32, i32, f32, f32) {
        let (mon, scale) = self.canvas();
        // An even pixel width keeps the island centred without jitter.
        let cap = (((w / 2.0 + EAR) * scale).ceil() as i32 + 1) * 2;
        let more = if split > 0.0 { ((DROP_AT * split + DROP + 2.0 - EAR).max(0.0) * scale).ceil() as i32 } else { 0 };
        let pw = cap + more;
        let ph = (h * scale).ceil() as i32 + 2;
        let centre = mon.left + ((mon.right - mon.left) as f32 * self.data.x) as i32;
        let x = (centre - cap / 2).clamp(mon.left, (mon.right - pw).max(mon.left));
        let at = POINT { x, y: mon.top };
        (at, pw, ph, scale, (cap as f32 / scale - w) / 2.0)
    }

    /// Hidden: only an invisible line at the top edge that catches the cursor.
    fn strip(&self) -> bool {
        // Behind a maximized app the island first slides up, then disappears.
        let tucked = self.covered && self.notice.is_none() && self.h.x < 12.0;
        !self.open && (tucked || self.data.idle == Idle::Hidden && self.resting())
    }

    /// Copy what is behind the island, as large as its target size. true when it changed.
    fn regrab(&mut self) -> bool {
        self.last_grab = Instant::now();
        let (at, w, h, ..) = self.place_at(self.w.to.max(self.w.x), self.h.to.max(self.h.x), if self.twin.to > 0.0 { 1.2 } else { self.split() });
        // Wine can't exclude a window from the copy, so the demo copies the area below it.
        let dy = if cfg!(feature = "demo") { 300 } else { 0 };
        let Some(b) = glass::grab((at.x, at.y + dy, w, h)) else { return false };
        if self.blur.as_ref().is_some_and(|o| o.px == b.px && o.at.0 == at.x && (o.at.2, o.at.3) == (w, h)) {
            return false;
        }
        self.blur = Some(glass::Blur { at: (at.x, at.y, w, h), ..b });
        self.blur_id += 1;
        true
    }

    /// Fill one shape with the background of the theme in use.
    fn surface(&self, g: &mut Gfx, r: Rect, at: POINT, scale: f32, shape: &Shape) {
        match (&self.blur, self.glass) {
            (Some(b), true) => {
                let to = |v: i32| v as f32 / scale;
                let all = Rect::new(to(b.at.0 - at.x), to(b.at.1 - at.y), to(b.at.2), to(b.at.3));
                g.glass(Image { slot: Slot::Glass, id: self.blur_id, w: b.w, h: b.h, px: &b.px }, all, shape);
                // Dark text needs a light base, because there may be a night wallpaper behind it.
                let least = if self.light { 72 } else { 0 };
                g.wash(shape, g.paper(), self.data.opacity.max(least) as f32 / 100.0);
            }
            _ if self.theme == Theme::Glass => g.wash(shape, g.paper(), 0.85),
            _ => g.back(r, shape),
        }
        // The dark island has no outline, as on a Mac. The white one needs an edge above white windows.
        if self.glass || self.light {
            g.edge(shape, FOAM, if self.glass { 0.28 } else { 0.09 });
        }
    }

    /// The timer bubble that comes off the right side of the pill `r`, drawn before the pill.
    fn drop_off(&self, g: &mut Gfx, r: Rect, at: POINT, scale: f32, t: f32) {
        let edge = r.x + r.w;
        let (x, y, radius) = (edge - DROP + (DROP_AT + DROP) * t, 18.0, DROP * (0.6 + 0.4 * t.min(1.0)));
        let round: Vec<_> = (0..64).map(|i| (i as f32 / 64.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| (x + s * radius, y - c * radius)).collect();
        // A liquid neck that thins and then breaks. On glass and in light mode the outline would cut through it.
        let thin = 1.0 - t / 0.97;
        if thin > 0.0 && !self.glass && !self.light {
            let half = |u: f32| 13.0 * (thin + (1.0 - thin) * (u * 2.0 - 1.0).powi(2)) * (thin * 2.5).min(1.0);
            let from = edge - 6.0;
            let top = (0..=12).map(|i| i as f32 / 12.0).map(|u| (from + (x - from) * u, y - half(u)));
            let low = (0..=12).rev().map(|i| i as f32 / 12.0).map(|u| (from + (x - from) * u, y + half(u)));
            if let Some(s) = g.shape(&top.chain(low).collect::<Vec<_>>()) {
                self.surface(g, r, at, scale, &s);
            }
        }
        if let Some(s) = g.shape(&round) {
            self.surface(g, r, at, scale, &s);
        }
        // The gap above it also catches a cursor pressed against the screen edge.
        g.fill(Rect::new(x - radius, 0.0, radius * 2.0, 6.0), 0.0, INK, 0.012);
        let whole = g.alpha;
        g.alpha = ((t - 0.6) / 0.4).clamp(0.0, 1.0);
        self.draw_twin(g, x, y);
        g.alpha = whole;
    }

    fn render(&mut self) {
        let (at, pw, ph, scale, ox) = self.place();
        let (w, h) = (self.w.x.max(20.0), self.h.x.max(6.0));
        let r = Rect::new(ox, 0.0, w, h);
        let mut hits = Vec::new();
        let Some(mut gfx) = self.gfx.take() else { return };
        gfx.sunset = self.theme == Theme::Sunset;
        gfx.light = self.light;
        gfx.dim = if self.light {
            if gfx.sunset { (0.4, 0.29, 0.25) } else if self.glass { SLATE } else { (0.36, 0.38, 0.43) }
        } else if self.glass { (0.88, 0.88, 0.9) } else if gfx.sunset { (0.74, 0.65, 0.58) } else { (0.63, 0.63, 0.66) };
        let _ = gfx.frame(Target::Layer(self.hwnd, at), pw, ph, scale, |g| {
            if self.strip() {
                // Alpha 3 of 255: invisible, but still catches the cursor.
                // Thinner above a maximized app, so its tabs and title bar stay within reach.
                return g.fill(if self.covered { Rect { h: 2.0, ..r } } else { r }, 0.0, INK, 0.012);
            }
            let p = self.p.x.clamp(0.0, 1.0);
            let Some(shape) = g.outline(r, 6.5 + (EAR - 6.5) * p, 15.5 + 11.0 * p) else { return };
            let split = self.split();
            if split > 0.02 {
                self.drop_off(g, r, at, scale, split);
            }
            self.surface(g, r, at, scale, &shape);
            g.clip(r);
            if p < 0.45 {
                g.alpha = 1.0 - p / 0.45;
                self.draw_rest(g, r, &mut hits);
            }
            if p > 0.35 {
                if self.open {
                    hits.clear();
                }
                g.alpha = (p - 0.35) / 0.65;
                // The content is laid out at its final size, then grows from the top edge together with the shape.
                let mut inner = Vec::new();
                let mid = r.x + r.w / 2.0;
                g.zoom((0.85 + 0.15 * p) * pages::PAGE, (mid, r.y), |g| self.draw_open(g, mid - pages::CARD / 2.0, r.y, &mut inner));
                if self.open {
                    hits = inner;
                }
            }
            g.unclip();
        });
        self.gfx = Some(gfx);
        self.hits = hits;
    }

    fn max_scroll(&self) -> usize {
        match self.page {
            Page::Tasks => self.data.tasks.len().saturating_sub(pages::TASK_ROWS),
            Page::Shelf => self.data.shelf.len().div_ceil(pages::SHELF_COLS).saturating_sub(2),
            _ => 0,
        }
    }

    /// The cursor in the units of what is shown: an open page is drawn at `PAGE` around the island's middle.
    fn at(&self) -> Option<(f32, f32)> {
        let (x, y) = self.mouse?;
        if !self.open {
            return Some((x, y));
        }
        let mid = self.place().4 + self.w.x.max(20.0) / 2.0;
        Some((mid + (x - mid) / pages::PAGE, y / pages::PAGE))
    }

    fn hit(&self) -> Option<Act> {
        let at = self.at()?;
        self.hits.iter().find(|(r, _)| r.has(at)).map(|h| h.1)
    }

    fn click(&mut self) {
        let act = self.hit();
        if !matches!(act, Some(Act::TaskField | Act::NoteField)) {
            self.typing = false;
        }
        let Some(act) = act else {
            if !self.open {
                self.set_open(true);
            }
            return;
        };
        let at = self.at().unwrap_or_default();
        let now = Instant::now();
        let send = |c| {
            let _ = self.cmd.send(c);
        };
        match act {
            Act::Go(p) => self.go(p),
            Act::Pin => self.pinned ^= true,
            Act::Settings => self.want_panel = Some(panel::Section::Features),
            Act::SettingsPrayer => self.want_panel = Some(panel::Section::Prayer),
            Act::Toggle => send(Cmd::Toggle),
            Act::Next => send(Cmd::Next),
            Act::Prev => send(Cmd::Prev),
            Act::Seek(bar) => {
                let part = ((at.0 - bar.x) / bar.w).clamp(0.0, 1.0);
                send(Cmd::Seek(part as f64 * self.media.end as f64 / 1e7));
            }
            Act::FocusToggle => self.focus.toggle(now),
            Act::FocusReset => self.focus.reset(),
            Act::FocusLess => self.focus.adjust(false),
            Act::FocusMore => self.focus.adjust(true),
            Act::TaskField => (self.typing, self.on_note) = (true, false),
            Act::NoteField => (self.typing, self.on_note) = (true, true),
            Act::Mirror => {
                let start = self.camera.take().is_none();
                (self.selfie, self.camera_note) = (None, String::new());
                self.camera = start.then(|| camera::Camera::start(self.post.clone()));
            }
            Act::TaskDone(i) => {
                if let Some(t) = self.data.tasks.get_mut(i) {
                    t.done = !t.done;
                    if t.done { self.eyes.cheer() }
                    self.changed();
                }
            }
            Act::TaskDrop(i) if i < self.data.tasks.len() => {
                self.data.tasks.remove(i);
                self.changed();
            }
            Act::TasksClear => {
                self.data.tasks.retain(|t| !t.done);
                self.changed();
            }
            Act::ShelfItem(i) => {
                if let Some(p) = self.data.shelf.get(i).cloned() {
                    std::thread::spawn(move || {
                        let _ = unsafe { OleInitialize(None) };
                        sys::reveal(&p)
                    });
                }
            }
            Act::ShelfDrop(i) if i < self.data.shelf.len() => {
                self.data.shelf.remove(i);
                self.changed();
            }
            Act::TaskDrop(_) | Act::ShelfDrop(_) => {}
            Act::ShelfClear => {
                self.data.shelf.clear();
                self.changed();
            }
            Act::PhoneStart(true) if !self.data.shelf.iter().any(|p| p.is_file()) => {
                self.want_note(tr("Nggak ada file yang bisa dikirim. Folder harus di-zip dulu.", "No files to send. Zip folders first."))
            }
            Act::PhoneStart(send) => match phone::start(self.post.clone(), &self.data, send) {
                Ok(p) => self.phone = Some(p),
                Err(why) => self.want_note(why),
            },
            Act::PhoneStop => self.stop_phone(),
            Act::Answer(id, yes) => {
                if let Some(p) = &self.phone {
                    p.server.answer(id, yes);
                }
                self.notice = None;
            }
            Act::StopAdhan => {
                self.prayer.stop();
                self.notice = None;
            }
        }
        self.dirty = true;
    }

    fn want_note(&mut self, why: &'static str) {
        self.set_open(false);
        self.show(Notice::Info(why, String::new()), 6.0);
    }

    /// The cursor moved. Returns the shelf file that starts being dragged out.
    fn moved(&mut self, at: (f32, f32)) -> Option<PathBuf> {
        let entered = self.mouse.is_none();
        self.mouse = Some(at);
        let p = cursor();
        let mon = screen().0;
        let wide = (mon.right - mon.left) as f32;
        if let Some(press) = &mut self.press {
            let (dx, dy) = (p.x - press.at.x, p.y - press.at.y);
            if let Some(i) = press.shelf {
                if dx.abs().max(dy.abs()) > 6 {
                    self.press = None;
                    self.outgoing = true;
                    return self.data.shelf.get(i).cloned();
                }
                return None;
            }
            if !press.moved && !press.fixed && dx.abs() > 8 {
                press.moved = true;
                if self.open {
                    // Shrinks to a pill right at the cursor, so it feels like holding the pill.
                    press.at = p;
                    press.x = (p.x - mon.left) as f32 / wide;
                    (self.open, self.pinned, self.typing) = (false, false, false);
                    self.blur = None;
                }
            }
            return None;
        }
        let buttons = self.notice.as_ref().is_some_and(|n| n.0.buttons());
        if entered {
            // A short delay, so a cursor just passing by doesn't open it.
            let opens = !self.open && !buttons && !self.data.click_open;
            self.change_at = if opens { self.soon(if self.covered { COVERED_OPEN } else { self.pace().0 }) } else { None };
        }
        // Redraw only when the button pointed at changes.
        let at = self.at().unwrap_or(at);
        let over = self.hits.iter().enumerate().filter(|(_, h)| h.0.has(at)).fold(0u64, |s, (i, _)| s | 1 << (i % 64));
        if std::mem::replace(&mut self.shown.1, over) != over {
            self.dirty = true;
        }
        None
    }

    /// The pill follows the cursor. Read directly every frame, because mouse messages may
    /// stop arriving once the window shrinks under the cursor.
    fn follow(&mut self) {
        let Some(press) = self.press.as_ref().filter(|p| p.moved) else { return };
        let p = cursor();
        let mon = screen().0;
        let x = (press.x + (p.x - press.at.x) as f32 / (mon.right - mon.left) as f32).clamp(0.0, 1.0);
        if x != self.data.x {
            self.data.x = x;
            self.dirty = true;
        }
        // GetAsyncKeyState reads the physical button, so mind left-handed mice.
        let button = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
        if unsafe { GetAsyncKeyState(button.0 as i32) } >= 0 {
            self.released();
        }
    }

    fn pressed(&mut self) {
        let at = cursor();
        self.change_at = None;
        let shelf = match self.hit() {
            Some(Act::ShelfItem(i)) if self.open => Some(i),
            _ => None,
        };
        let fixed = self.open && self.at().is_some_and(|m| m.1 > pages::HEAD);
        self.press = Some(Press { at, x: self.data.x, moved: false, shelf, fixed, was_open: self.open && self.p.x > 0.8 });
    }

    fn released(&mut self) {
        match self.press.take() {
            Some(p) if p.moved => {
                if (self.data.x - 0.5).abs() < 0.02 {
                    self.data.x = 0.5;
                }
                let mut at = POINT::default();
                let inside = unsafe { GetCursorPos(&mut at).is_ok() && WindowFromPoint(at) == self.hwnd };
                if !inside {
                    // WM_MOUSELEAVE doesn't arrive during a drag; without this the island wouldn't open again.
                    self.mouse = None;
                }
                self.changed();
            }
            // The island opened while the button was still down: don't press a tab by accident.
            Some(p) if self.open && !p.was_open => {}
            Some(_) => self.click(),
            // The press started elsewhere, or ended as a drag out.
            None => {}
        }
    }

    /// Files from outside entered or left the island. true when the shelf accepts them.
    pub fn drag_over(&mut self, over: bool) -> bool {
        self.incoming = over && self.data.on(Page::Shelf) && !self.outgoing;
        if self.incoming {
            self.set_open(true);
            self.go(Page::Shelf);
        } else {
            self.close_soon();
        }
        self.dirty = true;
        self.incoming
    }

    fn typed(&mut self, c: u16) {
        if !self.typing {
            return;
        }
        if self.on_note {
            let note = &mut self.data.note;
            match c {
                8 => {
                    note.pop();
                }
                13 if note.lines().count() < 8 && note.chars().count() < store::MAX_NOTE => note.push('\n'),
                13 => {}
                27 => self.typing = false,
                _ => add_char(note, &mut self.half, c, store::MAX_NOTE),
            }
            (self.note_dirty, self.dirty) = (true, true);
            return;
        }
        match c {
            8 => {
                self.input.pop();
            }
            13 => {
                let text = std::mem::take(&mut self.input).trim().to_string();
                if !text.is_empty() {
                    self.data.tasks.insert(0, Task { text, done: false });
                    self.data.tasks.truncate(store::MAX_TASKS);
                    self.changed();
                }
            }
            27 => self.typing = false,
            _ => add_char(&mut self.input, &mut self.half, c, 120),
        }
        self.dirty = true;
    }

    pub fn dropped(&mut self, paths: Vec<PathBuf>) {
        self.incoming = false;
        if !paths.is_empty() {
            self.scroll = 0;
            self.data.shelve(paths);
            self.changed();
        }
        // Leave time to see the file go in; the cursor may not count as over the island.
        self.change_at = if self.mouse.is_none() && !self.stays() { self.soon(1500) } else { None };
        self.dirty = true;
    }
}

/// Add one UTF-16 unit from WM_CHAR; emoji arrive in two halves.
pub fn add_char(to: &mut String, half: &mut Option<u16>, c: u16, most: usize) {
    let units: Vec<u16> = half.take().into_iter().chain([c]).collect();
    if (0xD800..0xDC00).contains(&c) {
        *half = Some(c);
        return;
    }
    let text = String::from_utf16(&units).unwrap_or_default();
    to.extend(text.chars().filter(|c| !c.is_control()));
    if let Some((i, _)) = to.char_indices().nth(most) {
        to.truncate(i);
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, &windows::core::HSTRING::from(tr("Pengaturan", "Settings")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, 2, &windows::core::HSTRING::from(tr("Keluar", "Quit")));
        let p = cursor();
        // Without this the menu doesn't close when the user clicks outside it.
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, None, hwnd, None);
        let _ = DestroyMenu(m);
        match id.0 {
            1 => with_app(|a| a.want_panel = Some(panel::Section::Features)),
            2 => PostQuitMessage(0),
            _ => {}
        }
    }
}

pub fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|a| {
        // Windows may call wndproc again while we are inside it; just skip.
        if let Ok(mut a) = a.try_borrow_mut() {
            if let Some(app) = a.as_mut() {
                f(app)
            }
        }
    })
}

fn point(a: &App, lp: LPARAM) -> (f32, f32) {
    let scale = a.canvas().1;
    ((lp.0 as i16) as f32 / scale, ((lp.0 >> 16) as i16) as f32 / scale)
}

/// Ask for WM_MOUSELEAVE once the cursor leaves the window.
fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    let _ = unsafe { TrackMouseEvent(&mut t) };
}

/// A layered window of Holm's own: no taskbar button, never takes focus.
fn popup(class: PCWSTR, proc: WNDPROC, extra: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let c = WNDCLASSW { lpfnWndProc: proc, hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: class, ..Default::default() };
        RegisterClassW(&c);
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | extra;
        let hwnd = CreateWindowExW(style, class, w!("Holm"), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None)?;
        // Stays visible while Windows previews the desktop.
        let on = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_EXCLUDED_FROM_PEEK, (&raw const on).cast(), 4);
        Ok(hwnd)
    }
}

/// Another window came to the front, or the order of the windows changed.
extern "system" fn reordered(_: HWINEVENTHOOK, event: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if event == EVENT_SYSTEM_FOREGROUND || hwnd == unsafe { GetDesktopWindow() } {
        widget::keep();
        with_app(|a| a.last_cover = None);
    }
}

/// The cursor's place on the screen.
fn cursor() -> POINT {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let mut out = None;
            with_app(|a| out = a.moved(point(a, lp)));
            if let Some(path) = out {
                let _ = unsafe { ReleaseCapture() };
                let sent = drop::drag_out(hwnd, &path);
                with_app(|a| {
                    if sent.is_err() {
                        a.show(Notice::Info(tr("File ini udah nggak ada di tempatnya", "That file isn't where it used to be"), String::new()), 3.0);
                    }
                    a.outgoing = false;
                    a.mouse = None;
                    a.close_soon();
                });
            }
        }
        WM_MOUSELEAVE => with_app(|a| {
            if a.press.is_none() {
                a.mouse = None;
                a.close_soon();
                a.dirty = true;
            }
        }),
        WM_LBUTTONDOWN => {
            with_app(|a| {
                a.mouse = Some(point(a, lp));
                a.pressed();
            });
            unsafe { SetCapture(hwnd) };
        }
        WM_LBUTTONUP => {
            let mut typing = false;
            with_app(|a| {
                a.mouse = Some(point(a, lp));
                a.released();
                typing = a.typing;
            });
            // After released(), so WM_CAPTURECHANGED doesn't clear the press first.
            let _ = unsafe { ReleaseCapture() };
            if typing {
                unsafe {
                    let _ = SetForegroundWindow(hwnd);
                    let _ = SetFocus(Some(hwnd));
                }
            }
        }
        WM_MOUSEWHEEL => with_app(|a| {
            let up = (wp.0 >> 16) as i16 > 0;
            a.scroll = if up { a.scroll.saturating_sub(1) } else { (a.scroll + 1).min(a.max_scroll()) };
            a.dirty = true;
        }),
        WM_CHAR => with_app(|a| a.typed(wp.0 as u16)),
        WM_KILLFOCUS => with_app(|a| {
            a.typing = false;
            if a.mouse.is_none() {
                a.close_soon();
            }
            a.dirty = true;
        }),
        WM_POWERBROADCAST => {
            with_app(|a| a.power());
            return LRESULT(1);
        }
        // Another window took the press: don't treat it as a click. follow() handles the drag.
        WM_CAPTURECHANGED => with_app(|a| {
            a.press.take_if(|p| !p.moved);
        }),
        WM_RBUTTONUP => menu(hwnd),
        WM_NEWS => with_app(|a| {
            for n in a.post.take() {
                a.news(n);
            }
        }),
        WM_SETTINGS => with_app(|a| a.want_panel = Some(panel::Section::Features)),
        WM_DISPLAYCHANGE => with_app(|a| a.dirty = true),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn run() -> Result<()> {
    unsafe {
        // `--diam` is in the autostart entry of installs from before version 0.6.
        let quiet = std::env::args().any(|a| a == "--quiet" || a == "--diam");
        // The demo may run next to the real Holm. The name stays as older versions have it, so two never run at once.
        let _once = CreateMutexW(None, false, if cfg!(feature = "demo") { w!("Local\\Holm.Demo") } else { w!("Local\\Holm.SatuSaja") })?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !quiet {
                if let Ok(h) = FindWindowW(w!("Holm"), None) {
                    // Let the running one bring its window to the front.
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    let _ = PostMessageW(Some(h), WM_SETTINGS, WPARAM(0), LPARAM(0));
                }
            }
            return Ok(());
        }
        if cfg!(not(feature = "demo")) {
            // A version under the old name: close it if it is still running, so two don't show up.
            for name in [w!("Nangkring"), w!("Pulau")] {
                if let Ok(old) = FindWindowW(name, None) {
                    let _ = PostMessageW(Some(old), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            sys::adopt_autostart();
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        let hwnd = popup(w!("Holm"), Some(wndproc), WS_EX_TOPMOST)?;
        drop::listen(hwnd);
        let post = Post::new(hwnd);
        let (cmd, media_rx) = channel();
        let media_tx = cmd.clone();
        let (open_tx, open) = channel();
        let (job, lyrics_rx) = channel();
        let (online, online_rx) = channel();
        let (painter, painter_rx) = channel();
        let mut app = App::new(hwnd, post.clone(), cmd, job, open_tx, online, painter)?;
        if !quiet {
            app.want_panel = Some(panel::Section::Features);
        }
        #[cfg(feature = "demo")]
        demo(&mut app);
        APP.with(|a| *a.borrow_mut() = Some(app));
        if cfg!(not(feature = "demo")) {
            let p = post.clone();
            std::thread::spawn(move || media::run(media_rx, media_tx, p));
        }
        let p = post.clone();
        std::thread::spawn(move || lyrics::run(lyrics_rx, p));
        let p = post.clone();
        std::thread::spawn(move || online::run(online_rx, p));
        let p = post.clone();
        std::thread::spawn(move || wallpaper::run(painter_rx, p));
        std::thread::spawn(move || sysmon::run(open, post));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_REORDER] {
            SetWinEventHook(event, event, None, Some(reordered), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    with_app(|a| {
                        a.save_note();
                        a.stop_phone();
                    });
                    // Dropped here: Direct2D hangs if left for thread_local cleanup at process exit.
                    panel::close();
                    widget::close();
                    drop(APP.take());
                    let _ = DestroyWindow(hwnd);
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let (mut next, mut want, mut dirty) = (250, None, false);
            with_app(|a| {
                next = a.update();
                want = a.want_panel.take();
                dirty = std::mem::take(&mut a.panel_dirty);
            });
            // Outside with_app: creating a window sends messages that need it too.
            if let Some(s) = want {
                panel::open(s);
            } else if dirty {
                panel::refresh();
            }
            if next == 0 {
                let t = Instant::now();
                let _ = DwmFlush();
                if t.elapsed() < Duration::from_millis(2) {
                    std::thread::sleep(Duration::from_millis(8));
                }
            } else {
                MsgWaitForMultipleObjectsEx(None, next, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}

/// HOLM_DEMO: fake content for screenshots.
#[cfg(feature = "demo")]
fn demo(a: &mut App) {
    let want = std::env::var("HOLM_DEMO").unwrap_or_default();
    let has = |s: &str| want.split(',').any(|w| w == s);
    let n = media::ART as usize;
    let mut px = vec![0u8; n * n * 4];
    for (i, p) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % n) as f32 / n as f32, (i / n) as f32 / n as f32);
        let sun = ((x - 0.62).powi(2) + (y - 0.5).powi(2)).sqrt() < 0.16 && y < 0.62;
        let c = if sun { [150, 225, 255] } else if y > 0.62 { [110, 60, 40] } else {
            [(120.0 + 60.0 * y) as u8, (90.0 + 110.0 * y) as u8, (230.0 + 20.0 * y) as u8]
        };
        p[..3].copy_from_slice(&c);
        p[3] = 255;
    }
    let accent = media::accent(&px);
    if has("music") {
        a.media = Media {
            present: true, title: tr("Perahu Kertas di Hujan Pagi", "Paper Boats in the Rain").into(), artist: tr("Lentera Kota", "City Lanterns").into(), album: String::new(), app: "Spotify".into(),
            playing: true, can_prev: true, can_next: true, can_seek: true,
            pos: 640_000_000, end: 2_010_000_000, updated: sys::utc_ticks(),
            art: Some(std::sync::Arc::new(media::Art { px, accent })),
        };
    }
    if has("lyrics") {
        a.lyrics = Some(engine::lrc::parse_lrc(tr(
            "[00:50]Hujan turun pelan di jendela kota\n[01:00]Kulipat kertas jadi perahu kecil\n[01:07]Biar arus yang memilih arahnya\n[02:30]Sampai lampu kota tinggal titik",
            "[00:50]Rain falls slow on the window tonight\n[01:00]I fold the page into a little boat\n[01:07]Let the current choose the way\n[02:30]Until the city lights are dots",
        )));
    }
    if has("timer") {
        a.focus.toggle(Instant::now() - Duration::from_secs(400));
    }
    a.data.place = (!has("noplace")).then(|| "jakarta".into());
    a.data.theme = if has("glass") { Theme::Glass } else if has("sunset") { Theme::Sunset } else { Theme::Solid };
    a.data.widget = has("widget");
    if has("info") {
        a.weather = Some(online::Weather { temp: 29, text: tr("Cerah berawan", "Partly cloudy") });
        let start = sys::unix() + 1200;
        a.data.calendar = Some(String::new());
        a.agenda = Some(Ok(vec![
            online::Event { title: tr("Rapat mingguan", "Weekly meeting").into(), start, end: start + 3600, all_day: false },
            online::Event { title: tr("Makan malam keluarga", "Family dinner").into(), start: start + 2 * 86_400, end: start + 2 * 86_400 + 3600, all_day: false },
        ]));
        a.data.note = tr("Telepon tukang AC\nAmbil laundry sebelum jam 5", "Call the AC repair guy\nPick up laundry before 5").into();
    }
    if has("mirror") {
        let (w, h) = (620, 344);
        let px = (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, 120, 255]).collect();
        (a.camera, a.selfie) = (Some(camera::Camera::default()), Some((0, camera::Frame { w, h, px })));
    }
    if let Some(s) = store::Size::ALL.into_iter().find(|s| has(&format!("{s:?}"))) { a.data.size = s }
    if has("thin") { a.data.opacity = 25 }
    a.pinned = has("pin");
    a.data.idle = if has("minimal") { Idle::Minimal } else if has("strip") { Idle::Hidden } else if has("eyes") { Idle::Eyes } else { Idle::Clock };
    a.data.lyrics = false;
    if has("fill") {
        a.data.tasks = [(tr("Kirim laporan bulanan", "Send monthly report"), false), (tr("Balas email Rina", "Reply to Rina"), false), (tr("Bayar listrik", "Pay electricity bill"), true)]
            .map(|(t, d)| Task { text: t.into(), done: d }).into();
        a.data.shelf = [tr("C:\\Laporan Q4.pdf", "C:\\Q4 report.pdf"), tr("C:\\Foto tim.jpg", "C:\\Team photo.jpg"), tr("C:\\Anggaran 2027.xlsx", "C:\\Budget 2027.xlsx"), tr("C:\\Proyek", "C:\\Project")].map(PathBuf::from).into();
    }
    if has("receive") || has("send") { a.phone = phone::start(a.post.clone(), &a.data, has("send")).ok() }
    a.open = a.pinned;
    a.apply();
    for p in Page::ALL {
        if has(p.label()) { a.page = p }
    }
    if has("bt") { a.show(Notice::Bluetooth(bt::Change { name: "Sound Buds".into(), connected: true, battery: Some(80) }), 60.0) }
    if has("adhan") { a.show(Notice::Prayer { prayer: Prayer::Maghrib, time: "18:12".into(), adhan: true }, 60.0) }
    if has("ask") { a.show(Notice::Ask { id: 1, from: "iPhone".into(), count: 3, size: 12_400_000, text: has("text").then(|| phone::preview(tr("https://maps.app.goo.gl/kopi\nketemu jam 7 ya", "https://maps.app.goo.gl/coffee\nsee you at 7"))) }, 60.0) }
    if has("panel") { a.want_panel = Some(if has("info") { panel::Section::Desktop } else { panel::Section::Features }) } else { a.want_panel = None }
}

fn main() {
    lang::set_indonesian(indonesian());
    if let Err(e) = run() {
        let text = windows::core::HSTRING::from(engine::trf!("Holm gagal jalan: {e}", "Holm couldn't start: {e}"));
        unsafe { MessageBoxW(None, &text, w!("Holm"), MB_ICONERROR) };
    }
}

/// `cargo test --release --features demo -- --ignored --nocapture speed`
#[cfg(all(test, feature = "demo"))]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn speed() {
        let (cmd, _a) = channel();
        let (job, _b) = channel();
        let (open, _c) = channel();
        let (online, _d) = channel();
        let (painter, _e) = channel();
        let hwnd = HWND::default();
        let mut a = App::new(hwnd, Post::new(hwnd), cmd, job, open, online, painter).unwrap();
        for look in ["sunset,info,music,fill,pin,Today", "sunset,pin,Prayer", "info,music,fill,pin,Today"] {
            std::env::set_var("HOLM_DEMO", look);
            demo(&mut a);
            let (w, h) = a.open_size();
            (a.w, a.h, a.p) = (Spring::new(w), Spring::new(h), Spring::new(1.0));
            a.render();
            let t = Instant::now();
            for _ in 0..200 {
                a.render();
            }
            println!("{look}: {:.2} ms per frame", t.elapsed().as_secs_f64() * 5.0);
        }
        let t = Instant::now();
        scene::render(1920, 1200, scene::sun(sys::unix(), -6.2, 106.8));
        println!("wallpaper 1920x1200: {} ms", t.elapsed().as_millis());
    }
}