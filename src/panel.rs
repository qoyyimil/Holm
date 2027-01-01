//! The settings window.

use engine::{lang::tr, trf};
use crate::gfx::*;
use crate::logic::Spring;
use crate::post::News;
use crate::store::{Data, Idle, Page, Size, Sound, Speed, Theme, MIN_OPACITY};
use crate::{online, pages, phone, sys, track_leave, with_app, App, RED};
use std::cell::RefCell;
use std::time::Instant;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 800.0;
const H: f32 = 600.0;
const NAV: f32 = 196.0;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Features,
    Appearance,
    Prayer,
    Desktop,
    MusicShelf,
    General,
}

impl Section {
    const ALL: [Section; 6] = [Section::Features, Section::Appearance, Section::Desktop, Section::Prayer, Section::MusicShelf, Section::General];
    fn label(self) -> &'static str {
        match self {
            Section::Features => tr("Fitur", "Features"),
            Section::Appearance => tr("Tampilan", "Appearance"),
            Section::Prayer => tr("Shalat", "Prayer"),
            Section::Desktop => "Desktop & Info",
            Section::MusicShelf => tr("Musik & Rak", "Music & Shelf"),
            Section::General => tr("Umum", "General"),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Nav(Section),
    Page(Page),
    /// The ☰ handle for reordering tabs.
    Grip(Page),
    Theme(Theme),
    Opacity,
    Speed(Speed),
    Size(Size),
    ClickOpen(bool),
    Bars,
    Idle(Idle),
    Follow(bool),
    Sound(Sound),
    TestSound,
    AutoPlace,
    Search,
    /// Position in the search results.
    Pick(usize),
    Power,
    Bluetooth,
    Lyrics,
    Folder,
    Autostart,
    Fullscreen,
    Maximized,
    Widget,
    WidgetX,
    WidgetY,
    Wallpaper,
    Lock,
    Weather,
    /// true: paste the link from the clipboard. false: remove it.
    Calendar(bool),
    Quit,
}

struct Panel {
    hwnd: HWND,
    gfx: Gfx,
    section: Section,
    mouse: Option<(f32, f32)>,
    hits: Vec<(Rect, Do)>,
    /// Position of the button picked with Tab.
    focus: Option<usize>,
    query: String,
    half: Option<u16>,
    typing: bool,
    found: Vec<(String, String, String)>,
    /// The slider being dragged.
    slide: Option<(Rect, Do)>,
    /// The tab being held, and the cursor's distance from the top edge of its row.
    held: Option<(Page, f32)>,
    /// The one held last; it stays raised until it lands in place.
    lifted: Option<Page>,
    /// Position of each tab's row, in `Page::ALL` order. Empty until first drawn.
    slots: Vec<Spring>,
    last: Instant,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Panel)) {
    PANEL.with(|p| {
        if let Ok(mut p) = p.try_borrow_mut() {
            if let Some(p) = p.as_mut() {
                f(p)
            }
        }
    })
}

pub fn refresh() {
    with(|p| {
        let _ = unsafe { InvalidateRect(Some(p.hwnd), None, false) };
    });
}

pub fn close() {
    let mut there = None;
    with(|p| there = Some(p.hwnd));
    if let Some(h) = there {
        let _ = unsafe { DestroyWindow(h) };
    }
}

pub fn open(section: Section) {
    let mut there = None;
    with(|p| {
        p.section = section;
        there = Some(p.hwnd);
    });
    unsafe {
        let hwnd = match there {
            Some(h) => h,
            None => match create(section) {
                Ok(h) => h,
                Err(_) => return,
            },
        };
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe fn create(section: Section) -> windows::core::Result<HWND> {
    let inst = GetModuleHandleW(None)?;
    // Icon number 1 in the exe; a build without an icon uses the default one.
    let icon = LoadIconW(Some(inst.into()), PCWSTR(1 as *const u16)).or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: inst.into(),
        hIcon: icon,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpszClassName: w!("Holm.Settings"),
        ..Default::default()
    };
    RegisterClassW(&class);
    let scale = GetDpiForSystem() as f32 / 96.0;
    let mut r = RECT { left: 0, top: 0, right: (W * scale) as i32, bottom: (H * scale) as i32 };
    AdjustWindowRectExForDpi(&mut r, STYLE, false, Default::default(), GetDpiForSystem())?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let gfx = Gfx::new()?;
    let hwnd = CreateWindowExW(
        Default::default(),
        w!("Holm.Settings"),
        w!("Holm"),
        STYLE,
        (sw - w) / 2,
        ((sh - h) / 2).max(0),
        w,
        h,
        None,
        None,
        Some(inst.into()),
        None,
    )?;
    let dark = BOOL(1);
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
    PANEL.with(|p| {
        *p.borrow_mut() = Some(Panel {
            hwnd,
            gfx,
            section,
            mouse: None,
            hits: Vec::new(),
            focus: None,
            query: String::new(),
            half: None,
            typing: false,
            found: Vec::new(),
            slide: None,
            held: None,
            lifted: None,
            slots: Vec::new(),
            last: Instant::now(),
        })
    });
    Ok(hwnd)
}

/// Lays out setting rows from top to bottom.
struct Rows<'a> {
    g: &'a mut Gfx,
    hits: Vec<(Rect, Do)>,
    mouse: Option<(f32, f32)>,
    y: f32,
}

const X: f32 = NAV + 32.0;
const RW: f32 = W - NAV - 64.0;
/// The first row below the title, and the height of a row with a one-line description.
const TOP: f32 = 108.0;
const ROW: f32 = 58.0;
/// The value a slider sets, and its lower limit. The upper limit is always 100.
fn knob(d: &mut Data, act: Do) -> Option<(&mut u8, u8)> {
    match act {
        Do::Opacity => Some((&mut d.opacity, MIN_OPACITY)),
        Do::WidgetX => Some((&mut d.widget_x, 0)),
        Do::WidgetY => Some((&mut d.widget_y, 0)),
        _ => None,
    }
}

/// The timer that redraws while rows are still moving.
const MOVING: usize = 1;

impl Rows<'_> {
    fn hover(&self, r: Rect) -> bool {
        self.mouse.is_some_and(|m| r.has(m))
    }

    fn title(&mut self, s: &str, about: &str) {
        self.g.text(s, Rect::new(X, 26.0, RW, 34.0), 24.0, true, Align::Left, FOAM);
        self.g.para(about, Rect::new(X, 62.0, RW, 38.0), 13.0, false, self.g.dim);
        self.y = TOP;
    }

    /// Name and description; `room` is kept free on the right for the control.
    fn label(&mut self, name: &str, about: &str, room: f32) -> Rect {
        // Roughly 6.3 pixels per character.
        let two = about.contains('\n') || about.len() as f32 * 6.3 > RW - room;
        let h = if about.is_empty() { 46.0 } else if two { 76.0 } else { ROW };
        let r = Rect::new(X, self.y, RW, h);
        if about.is_empty() {
            self.g.text(name, Rect { w: RW - room, ..r }, 14.0, true, Align::Left, FOAM);
        } else {
            self.g.text(name, Rect::new(X, r.y + 8.0, RW - room, 22.0), 14.0, true, Align::Left, FOAM);
            self.g.para(about, Rect::new(X, r.y + 30.0, RW - room, h - 32.0), 12.5, false, self.g.dim);
        }
        self.y += h;
        self.g.fill(Rect::new(X, self.y, RW, 1.0), 0.0, FOAM, 0.07);
        r
    }

    fn switch(&mut self, name: &str, about: &str, on: bool, act: Do) {
        let r = self.label(name, about, 70.0);
        let t = Rect::new(X + RW - 44.0, r.y + r.h / 2.0 - 12.0, 44.0, 24.0);
        let bright = if self.hover(r) { 0.1 } else { 0.0 };
        if on {
            self.g.fill(t, 12.0, EMBER, 0.9 + bright);
            self.g.dot(t.x + 32.0, t.y + 12.0, 8.5, INK);
        } else {
            self.g.fill(t, 12.0, FOAM, 0.18 + bright);
            self.g.dot(t.x + 12.0, t.y + 12.0, 8.5, FOAM);
        }
        self.hits.push((r, act));
    }

    /// A tab's row with ☰ to the left of its switch, drawn from `y` down.
    fn tab(&mut self, p: Page, about: &str, on: bool, y: f32, held: bool) {
        if held {
            let card = Rect::new(X - 14.0, y + 1.0, RW + 28.0, ROW - 2.0);
            // A soft shadow, so the row feels raised.
            for i in 1..=4 {
                let out = i as f32 * 2.0;
                self.g.fill(Rect::new(card.x - out, card.y - out + 4.0, card.w + out * 2.0, card.h + out * 2.0), 14.0 + out, (0.0, 0.0, 0.0), 0.07);
            }
            self.g.fill(card, 14.0, self.g.paper(), 1.0);
            self.g.fill(card, 14.0, FOAM, 0.1);
        }
        self.y = y;
        self.switch(p.label(), about, on, Do::Page(p));
        let b = Rect::new(X + RW - 92.0, y + ROW / 2.0 - 16.0, 32.0, 32.0);
        let hot = held || self.hover(b);
        if hot && !held {
            self.g.fill(b, 10.0, FOAM, 0.1);
        }
        let c = if held { EMBER } else if hot { FOAM } else { self.g.dim };
        for dy in [-5.0, 0.0, 5.0] {
            self.g.line((b.x + 9.0, b.y + 16.0 + dy), (b.x + 23.0, b.y + 16.0 + dy), 1.8, c);
        }
        self.hits.push((b, Do::Grip(p)));
    }

    fn choice(&mut self, name: &str, about: &str, all: &[(&str, bool, Do)]) {
        let w = if all.len() == 2 { 122.0 } else { 92.0 };
        let r = self.label(name, about, w * all.len() as f32 + 16.0);
        let mut x = X + RW - w * all.len() as f32;
        let y = r.y + r.h / 2.0 - 16.0;
        self.g.fill(Rect::new(x, y, w * all.len() as f32, 32.0), 16.0, FOAM, 0.08);
        for (label, on, act) in all {
            let b = Rect::new(x, y, w, 32.0);
            if *on {
                self.g.fill(b, 16.0, EMBER, 1.0);
            } else if self.hover(b) {
                self.g.fill(b, 16.0, FOAM, 0.1);
            }
            self.g.text(label, b, 12.5, true, Align::Center, if *on { INK } else { FOAM });
            self.hits.push((b, *act));
            x += w;
        }
    }

    fn slider(&mut self, name: &str, about: &str, value: u8, min: u8, act: Do) {
        let r = self.label(name, about, 292.0);
        let track = Rect::new(X + RW - 276.0, r.y + r.h / 2.0 - 3.0, 226.0, 6.0);
        let part = (value - min) as f32 / (100 - min) as f32;
        self.g.bar(track, part, EMBER);
        self.g.dot(track.x + track.w * part, track.y + 3.0, 9.0, FOAM);
        self.g.text(&format!("{value}%"), Rect::new(X + RW - 44.0, r.y, 44.0, r.h), 12.5, true, Align::Right, FOAM);
        self.hits.push((Rect::new(track.x - 10.0, track.y - 14.0, track.w + 20.0, 34.0), act));
    }

    fn button(&mut self, r: Rect, label: &str, c: Rgb, act: Do) {
        self.g.fill(r, r.h / 2.0, FOAM, if self.hover(r) { 0.2 } else { 0.11 });
        self.g.text(label, r, 12.5, true, Align::Center, c);
        self.hits.push((r, act));
    }
}

impl Panel {
    /// Advance the tab rows' motion. Returns (tab, position, raised), the raised one last so it is drawn on top.
    fn tabs(&mut self, a: &App) -> Vec<(Page, f32, bool)> {
        let order = &a.data.order;
        let at = |p: Page| TOP + order.iter().position(|q| *q == p).unwrap_or(0) as f32 * ROW;
        if self.slots.is_empty() {
            self.slots = Page::ALL.map(|p| Spring::new(at(p))).into();
        }
        let dt = self.last.elapsed().as_secs_f32().min(0.034);
        self.last = Instant::now();
        let still = !a.animate || a.data.speed == Speed::Instant;
        for (p, s) in Page::ALL.into_iter().zip(&mut self.slots) {
            match (self.held, self.mouse) {
                (Some((q, grip)), Some(m)) if q == p => *s = Spring::new((m.1 - grip).clamp(TOP - 12.0, TOP + (Page::ALL.len() - 1) as f32 * ROW + 12.0)),
                (Some((q, _)), None) if q == p => {}
                _ => {
                    s.to = at(p);
                    if still { s.snap() } else { s.step(dt, 420.0, 0.8, 0.3) }
                }
            }
        }
        unsafe {
            if self.slots.iter().any(Spring::moving) {
                SetTimer(Some(self.hwnd), MOVING, 10, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), MOVING);
            }
        }
        if self.held.is_none() && self.lifted.is_some_and(|p| !self.slots[p as usize].moving()) {
            self.lifted = None;
        }
        let mut all: Vec<_> = order.iter().map(|p| (*p, self.slots[*p as usize].x, self.lifted == Some(*p))).collect();
        all.sort_by_key(|t| t.2);
        all
    }

    /// The held row follows the cursor; the others make way. Only saved on release.
    fn drag_to(&self, a: &mut App, y: f32) {
        let Some((p, grip)) = self.held else { return };
        if a.data.move_page(p, ((y - grip - TOP) / ROW).round().max(0.0) as usize) {
            a.dirty = true;
        }
    }

    fn draw(&mut self, a: &App, dc: HDC) {
        let scale = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
        let tabs = self.tabs(a);
        // While dragging, rows the cursor passes don't light up.
        let (section, mouse, focus) = (self.section, self.mouse.filter(|_| self.held.is_none()), self.focus);
        self.gfx.sunset = a.theme == Theme::Sunset;
        if self.gfx.light != a.light {
            self.gfx.light = a.light;
            self.gfx.dim = if a.light { (0.36, 0.38, 0.43) } else { (0.63, 0.63, 0.66) };
            let dark = BOOL::from(!a.light);
            let _ = unsafe { DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4) };
        }
        let (query, typing, found) = (&self.query, self.typing, &self.found);
        let mut hits = Vec::new();
        let _ = self.gfx.frame(Target::Dc(dc), (W * scale) as i32, (H * scale) as i32, scale, |g| {
            g.fill(Rect::new(0.0, 0.0, W, H), 0.0, g.paper(), 1.0);
            g.fill(Rect::new(0.0, 0.0, NAV, H), 0.0, if g.light { (0.957, 0.957, 0.965) } else { (0.045, 0.051, 0.065) }, 1.0);
            // The logo: a 1120 x 360 pill scaled down to a width of 50.
            g.fill(Rect::new(20.0, 31.0, 50.0, 16.0), 8.0, FOAM, 1.0);
            g.fill(Rect::new(25.4, 36.3, 13.4, 5.4), 2.7, EMBER, 1.0);
            g.dot(62.9, 39.0, 2.0, if g.light { SLATE } else { INK });
            g.text("Holm", Rect::new(78.0, 24.0, 100.0, 30.0), 18.0, true, Align::Left, FOAM);
            let mut rows = Rows { g, hits: Vec::new(), mouse, y: 0.0 };
            let shown = Section::ALL.into_iter().filter(|s| *s != Section::Prayer || a.data.on(Page::Prayer) || a.data.on(Page::Sky));
            for (i, s) in shown.enumerate() {
                let r = Rect::new(12.0, 78.0 + i as f32 * 40.0, NAV - 24.0, 36.0);
                let on = s == section;
                if on || rows.hover(r) {
                    rows.g.fill(r, 10.0, FOAM, if on { 0.12 } else { 0.06 });
                }
                let c = if on { FOAM } else { rows.g.dim };
                rows.g.text(s.label(), Rect::new(r.x + 14.0, r.y, r.w - 20.0, r.h), 13.5, on, Align::Left, c);
                rows.hits.push((r, Do::Nav(s)));
            }
            rows.g.para(tr("Jendela ini boleh ditutup. Poninya tetap jalan.", "You can close this window. The island keeps running."), Rect::new(24.0, H - 56.0, NAV - 40.0, 40.0), 11.5, false, rows.g.dim);
            content(&mut rows, section, a, &tabs, query, typing, found);
            hits = rows.hits;
            if let Some((r, _)) = focus.and_then(|i| hits.get(i)) {
                g.stroke(Rect::new(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0), 12.0, 2.0, EMBER, 1.0);
            }
        });
        self.hits = hits;
    }

    fn search(&mut self, a: &App) {
        let hits = a.prayer.list.search(&self.query, 6);
        self.found = hits.into_iter().map(|p| (p.id.clone(), p.label.clone(), p.prov.clone())).collect();
    }

    /// Move the slider to `x`. Only saved on release.
    fn slide_to(&self, a: &mut App, x: f32) {
        let Some((r, act)) = self.slide else { return };
        let part = ((x - r.x - 10.0) / (r.w - 20.0)).clamp(0.0, 1.0);
        let Some((value, min)) = knob(&mut a.data, act) else { return };
        *value = min + (part * (100 - min) as f32).round() as u8;
        if act != Do::Opacity {
            // Near the middle, snap to the middle.
            if value.abs_diff(50) <= 2 {
                *value = 50;
            }
            crate::widget::sync(a, a.data.widget);
        }
        a.dirty = true;
    }

    fn act(&mut self, a: &mut App, act: Do) {
        self.typing = act == Do::Search;
        let d = &mut a.data;
        match act {
            Do::Nav(s) => {
                self.section = s;
                return;
            }
            Do::Search | Do::Grip(_) => return,
            Do::TestSound => {
                // The adhan recording is 86 seconds long, so it must be possible to stop it from here.
                if a.prayer.playing() {
                    a.prayer.stop();
                } else {
                    a.prayer.ring(a.data.sound, engine::prayer::Prayer::Maghrib);
                }
                return;
            }
            Do::Folder => {
                // On another thread: the dialog blocks its caller, and the island must keep running.
                let (post, owner) = (a.post.clone(), self.hwnd.0 as isize);
                std::thread::spawn(move || {
                    if let Some(p) = sys::pick_folder(HWND(owner as *mut _)) {
                        post.send(News::Folder(p));
                    }
                });
                return;
            }
            Do::Quit => {
                unsafe { PostQuitMessage(0) };
                return;
            }
            Do::Autostart => {
                sys::set_autostart(!sys::autostart());
                return;
            }
            Do::Widget => d.widget ^= true,
            Do::Wallpaper => a.toggle_wallpaper(),
            Do::Lock => a.toggle_lock(),
            Do::Weather => d.weather ^= true,
            Do::Calendar(true) => {
                let link = sys::clipboard_text().map(|t| t.trim().to_string()).filter(|t| online::address(t).is_some());
                if link.is_none() {
                    a.agenda = Some(Err(tr("Belum ada link https di clipboard. Salin dulu, lalu klik Tempel lagi.", "No https link on the clipboard. Copy it first, then click Paste link again.")));
                    return;
                }
                d.calendar = link;
                a.agenda = None;
            }
            Do::Calendar(false) => {
                d.calendar = None;
                a.agenda = None;
            }
            Do::Page(p) => d.toggle_page(p),
            Do::Theme(t) => d.theme = t,
            Do::Opacity | Do::WidgetX | Do::WidgetY => return,
            Do::Speed(s) => d.speed = s,
            Do::Size(s) => d.size = s,
            Do::ClickOpen(c) => d.click_open = c,
            Do::Bars => d.bars ^= true,
            Do::Idle(i) => d.idle = i,
            Do::Follow(m) => d.muhammadiyah = m,
            Do::Sound(s) => d.sound = s,
            Do::Power => d.notify_power ^= true,
            Do::Bluetooth => d.notify_bluetooth ^= true,
            Do::Lyrics => d.lyrics ^= true,
            Do::Fullscreen => d.hide_fullscreen ^= true,
            Do::Maximized => d.hide_maximized ^= true,
            Do::AutoPlace => {
                d.auto_place ^= true;
                a.prayer.note = "";
                if a.data.auto_place {
                    a.locate();
                }
            }
            Do::Pick(i) => {
                let Some((id, ..)) = self.found.get(i) else { return };
                d.place = Some(id.clone());
                d.auto_place = false;
                a.prayer.note = "";
                self.query.clear();
                self.found.clear();
            }
        }
        a.changed();
    }
}

fn content(r: &mut Rows, s: Section, a: &App, tabs: &[(Page, f32, bool)], query: &str, typing: bool, found: &[(String, String, String)]) {
    let d = &a.data;
    match s {
        Section::Features => {
            r.title(tr("Fitur", "Features"), tr("Tahan ☰ lalu geser buat ngatur urutan tab. Yang nyala paling atas jadi tab paling kiri, dan itu yang dibuka duluan.", "Hold ☰ and drag to reorder tabs. The top one that's on becomes the leftmost tab and opens first."));
            for &(p, y, held) in tabs {
                let about = match p {
                    Page::Music => tr("Putar, jeda, dan ganti lagu dari Spotify, YouTube, atau lainnya", "Play, pause, and skip in Spotify, YouTube, or other apps"),
                    Page::Today => tr("Tanggal, acara, catatan, timer fokus, dan cermin", "Dates, events, notes, focus timer, and mirror"),
                    Page::Prayer => tr("Jadwal, hitung mundur, dan arah kiblat", "Prayer times, countdown, and qibla direction"),
                    Page::Shelf => tr("Titip file, kirim ke HP, dan terima file atau teks dari HP", "Park files, send them to your phone, or get files and text back"),
                    Page::Tasks => tr("Daftar yang harus dikerjain", "Your to-do list"),
                    Page::Focus => tr("Timer fokus, lalu istirahat 5 menit", "A focus timer, then a 5-minute break"),
                    Page::System => tr("CPU, GPU, memori, disk, internet, dan aplikasi terberat", "CPU, GPU, memory, disk, internet, and heaviest apps"),
                    Page::Sky => tr("Fase bulan, jam matahari terbit dan terbenam, dan golden hour", "Moon phase, sunrise, sunset, and golden hour"),
                };
                r.tab(p, about, d.on(p), y, held);
            }
        }
        Section::Appearance => {
            r.title(tr("Tampilan", "Appearance"), tr("Buat mindahin poni, tahan baris jamnya lalu geser ke kiri atau kanan. Di dekat tengah layar, posisinya pas ke tengah.", "To move the island, hold the clock row at the top and drag left or right. Near the middle of the screen, it snaps to the center."));
            let all = [("Solid", Theme::Solid), (tr("Kaca", "Glass"), Theme::Glass), (tr("Senja", "Sunset"), Theme::Sunset), (tr("Otomatis", "Auto"), Theme::Auto)].map(|(l, x)| (l, d.theme == x, Do::Theme(x)));
            r.choice(tr("Tema", "Theme"), match d.theme { Theme::Glass => tr("Nggak ikut ke-screenshot", "Hidden from screenshots"), Theme::Sunset => tr("Oranye hangat", "Warm orange"), Theme::Solid => tr("Paling ringan", "Lightest"), Theme::Auto => tr("Sore Senja, sisanya Solid", "Sunset at dusk, otherwise Solid") }, &all);
            if d.theme == Theme::Glass {
                r.slider(tr("Kepekatan kaca", "Glass opacity"), tr("Makin kecil, makin tembus pandang", "Lower is more see-through"), d.opacity, MIN_OPACITY, Do::Opacity);
            }
            let all = [("XS", Size::XS), ("S", Size::S), ("M", Size::M)].map(|(l, x)| (l, d.size == x, Do::Size(x)));
            r.choice(tr("Ukuran poni", "Island size"), tr("Tulisannya ikut menyesuaikan", "Text scales with it"), &all);
            let all = [(tr("Instan", "Instant"), Speed::Instant), (tr("Cepat", "Fast"), Speed::Fast), (tr("Santai", "Relaxed"), Speed::Relaxed)].map(|(l, x)| (l, d.speed == x, Do::Speed(x)));
            let about = match d.speed {
                Speed::Instant => tr("Tanpa animasi", "No animation"),
                Speed::Fast => tr("Animasi singkat", "Short animation"),
                Speed::Relaxed => tr("Animasi lebih pelan", "Slower animation"),
            };
            r.choice(tr("Kecepatan buka-tutup", "Open and close speed"), about, &all);
            let all = [(tr("Didekati kursor", "On hover"), !d.click_open, Do::ClickOpen(false)), (tr("Diklik", "On click"), d.click_open, Do::ClickOpen(true))];
            r.choice(tr("Poni kebuka kalau", "Open the island"), "", &all);
            let all = [(tr("Jam", "Clock"), Idle::Clock), (tr("Polos", "Plain"), Idle::Minimal), (tr("Ngumpet", "Hidden"), Idle::Hidden), (tr("Mata", "Eyes"), Idle::Eyes)].map(|(l, x)| (l, d.idle == x, Do::Idle(x)));
            let about = match d.idle {
                Idle::Clock => tr("Tampilkan hari dan jam", "Shows the day and time"),
                Idle::Minimal => tr("Kapsul kecil tanpa tulisan", "A small capsule with no text"),
                Idle::Hidden => tr("Ada di tepi atas layar, nggak kelihatan", "Out of sight at the top edge"),
                Idle::Eyes => tr("Dua mata, melirik kursormu", "Two eyes that follow your cursor"),
            };
            r.choice(tr("Saat nggak dipakai", "When idle"), about, &all);
        }
        Section::Prayer => {
            r.title(tr("Shalat", "Prayer"), tr("Jadwalnya dihitung di PC-mu. Yang disimpan cuma nama kota, bukan titik lokasimu.", "Times are calculated on your PC. Only the city name is saved, not your exact location."));
            let all = [("Kemenag", !d.muhammadiyah, Do::Follow(false)), ("Muhammadiyah", d.muhammadiyah, Do::Follow(true))];
            r.choice(tr("Ikut jadwal", "Schedule"), tr("Berlaku juga buat tanggal hijriah", "Also sets the Hijri date"), &all);
            let row = r.y;
            let all = [(tr("Diam", "Silent"), Sound::Silent), (tr("Bunyi", "Chime"), Sound::Chime), (tr("Adzan", "Adhan"), Sound::Adhan)].map(|(l, x)| (l, d.sound == x, Do::Sound(x)));
            r.choice(tr("Suara", "Sound"), if d.sound == Sound::Adhan { tr("Khusus Subuh, bunyi biasa", "Fajr uses the chime") } else { tr("Saat masuk waktu shalat", "When it's time to pray") }, &all);
            if d.sound != Sound::Silent {
                let label = if a.prayer.playing() { "Stop" } else { tr("Coba", "Test") };
                r.button(Rect::new(X + RW - 364.0, (row + r.y) / 2.0 - 14.0, 72.0, 28.0), label, FOAM, Do::TestSound);
            }
            r.switch(tr("Cari kota otomatis", "Find city automatically"), tr("Pakai lokasi dari Windows", "Uses your Windows location"), d.auto_place, Do::AutoPlace);
            let place = a.prayer.place.as_ref().map_or(tr("Kotanya belum dipilih", "No city chosen yet").to_string(), |p| format!("{}, {}", p.label, p.prov));
            r.g.text(&place, Rect::new(X, r.y + 12.0, RW, 22.0), 14.0, true, Align::Left, EMBER);
            let note = if a.locating { tr("Lagi nyari lokasimu…", "Finding your location…") } else { a.prayer.note };
            let mut y = r.y + 34.0;
            if !note.is_empty() {
                r.g.text(note, Rect::new(X, y, RW, 20.0), 12.5, false, Align::Left, if a.locating { EMBER } else { RED });
                y += 22.0;
            }
            let field = Rect::new(X, y + 6.0, RW, 34.0);
            r.g.fill(field, 17.0, FOAM, if typing { 0.16 } else { 0.09 });
            pages::input(r.g, field, query, tr("Ganti kota, misalnya Bandung", "Change city, for example Bandung"), typing);
            r.hits.push((field, Do::Search));
            y += 46.0;
            let half = RW / 2.0;
            for (i, (_, label, prov)) in found.iter().enumerate() {
                let b = Rect::new(X + (i % 2) as f32 * half, y + (i / 2) as f32 * 40.0, half - 6.0, 36.0);
                r.g.fill(b, 10.0, FOAM, if r.hover(b) { 0.14 } else { 0.06 });
                r.g.text(label, Rect::new(b.x + 12.0, b.y, 150.0, b.h), 12.5, true, Align::Left, FOAM);
                r.g.text(prov, Rect::new(b.x + 162.0, b.y, b.w - 172.0, b.h), 11.5, false, Align::Right, r.g.dim);
                r.hits.push((b, Do::Pick(i)));
            }
        }
        Section::Desktop => {
            r.title("Desktop & Info", tr("Semuanya mati dari awal. Cuaca dan kalender butuh internet.", "All off by default. Weather and calendar need the internet."));
            r.switch(tr("Widget desktop", "Desktop widget"), tr("Jam, waktu shalat, dan info singkat di belakang jendela lain", "Clock, prayer times, and quick info behind your other windows"), d.widget, Do::Widget);
            if d.widget {
                r.slider(tr("Posisi kiri ke kanan", "Left to right"), "", d.widget_x, 0, Do::WidgetX);
                r.slider(tr("Posisi atas ke bawah", "Top to bottom"), "", d.widget_y, 0, Do::WidgetY);
            }
            r.switch(tr("Wallpaper ikut jam", "Wallpaper follows the time"), tr("Pagi terang, sore senja, malam gelap. Kalau dimatikan, wallpaper lamamu dipasang lagi.", "Bright mornings, sunset evenings, dark nights. Turning it off brings back your old wallpaper."), d.wallpaper.is_some(), Do::Wallpaper);
            r.switch(tr("Layar kunci ikut jam", "Lock screen follows the time"), tr("Gambar yang sama dengan wallpaper di atas", "The same picture as the wallpaper above"), d.lock.is_some(), Do::Lock);
            let place = a.prayer.place.as_ref().map_or(tr("Pilih kota dulu di Shalat.", "Choose a city in Prayer first."), |_| tr("Titik kota yang kamu pilih dikirim ke open-meteo.com tiap 30 menit.", "Your chosen city's location is sent to open-meteo.com every 30 minutes."));
            r.switch(tr("Cuaca", "Weather"), place, d.weather, Do::Weather);
            let about = tr("Di Google Calendar: Setelan kalender, salin \"Alamat rahasia dalam format iCal\", lalu klik Tempel link.", "In Google Calendar: open the calendar's settings, copy \"Secret address in iCal format\", then click Paste link.");
            let on = d.calendar.is_some();
            let row = r.label(tr("Agenda kalender", "Calendar events"), about, 150.0);
            let (label, act) = if on { (tr("Lepas", "Disconnect"), Do::Calendar(false)) } else { (tr("Tempel link", "Paste link"), Do::Calendar(true)) };
            r.button(Rect::new(X + RW - 130.0, row.y + row.h / 2.0 - 16.0, 130.0, 32.0), label, FOAM, act);
            let (note, c) = match &a.agenda {
                Some(Err(why)) => (why.to_string(), RED),
                Some(Ok(all)) => (trf!("Tersambung. {} acara dalam 7 hari ke depan.", "Connected. Events in the next 7 days: {}.", all.len()), EMBER),
                None if on => (tr("Lagi dibaca…", "Reading…").into(), EMBER),
                None => (String::new(), EMBER),
            };
            r.g.text(&note, Rect::new(X, r.y + 10.0, RW, 20.0), 12.5, false, Align::Left, c);
        }
        Section::MusicShelf => {
            r.title(tr("Musik & Rak", "Music & Shelf"), tr("Berlaku kalau Musik dan Rak nyala di Fitur.", "Applies when Music and Shelf are on in Features."));
            r.switch(tr("Lirik lagu", "Lyrics"), tr("Judul, artis, album, dan durasi lagu dikirim ke lrclib.net buat nyari liriknya.", "The song's title, artist, album, and length are sent to lrclib.net to find its lyrics."), d.lyrics, Do::Lyrics);
            r.switch(tr("Animasi musik", "Music animation"), tr("Garis di poni gerak selama lagu diputar. Sedikit nambah kerja CPU.", "Bars in the island move while music plays. Uses a little more CPU."), d.bars, Do::Bars);
            let to = phone::inbox(d).map_or(String::new(), |p| p.display().to_string());
            let row = r.label(tr("Folder file dari HP", "Phone files folder"), &trf!("{to}\nFile yang udah ada nggak ikut pindah.", "{to}\nExisting files won't be moved."), 150.0);
            r.button(Rect::new(X + RW - 130.0, row.y + row.h / 2.0 - 16.0, 130.0, 32.0), tr("Ganti folder", "Change folder"), FOAM, Do::Folder);
        }
        Section::General => {
            r.title(tr("Umum", "General"), concat!("Holm ", env!("CARGO_PKG_VERSION")));
            r.switch(tr("Nyala bareng Windows", "Start with Windows"), tr("Poni langsung muncul, jendela ini nggak ikut kebuka", "Shows the island without opening this window"), sys::autostart(), Do::Autostart);
            r.switch(tr("Ngumpet pas layar penuh", "Hide in full screen"), tr("Waktu main game, nonton, atau presentasi", "While gaming, watching, or presenting"), d.hide_fullscreen, Do::Fullscreen);
            r.switch(tr("Ngumpet pas app di-maximize", "Hide behind maximized apps"), tr("Sentuh tepi atas layar buat munculin", "Touch the top edge of the screen to show it"), d.hide_maximized, Do::Maximized);
            r.switch(tr("Kabar charger", "Charger alerts"), tr("Muncul di poni pas charger dicolok atau dicabut", "Shown when you plug in or unplug the charger"), d.notify_power, Do::Power);
            r.switch(tr("Kabar Bluetooth", "Bluetooth alerts"), tr("Muncul di poni pas headset atau speaker nyambung atau putus", "Shown when a headset or speaker connects or disconnects"), d.notify_bluetooth, Do::Bluetooth);
            let row = r.label(tr("Tutup Holm", "Close Holm"), "", 130.0);
            r.button(Rect::new(X + RW - 116.0, row.y + 7.0, 116.0, 32.0), tr("Keluar", "Quit"), RED, Do::Quit);
            let credit = tr("Hitungan jadwal shalat, pencarian lirik, dan kirim-terima file lewat HP pakai kode oyenza-studio, © 2026 Jatevo Labs, lisensi MIT.\n\nRekaman adzan: \"The Adhan - Muslim Call to Prayer - Aaqib Azeez\" oleh Atcovi, Wikimedia Commons, CC BY-SA 4.0.\n\nData cuaca: Open-Meteo.com, CC BY 4.0. Holm nggak ada hubungannya sama Oyenza.", "Prayer times, lyrics search, and phone file transfer use code from oyenza-studio, © 2026 Jatevo Labs, MIT license.\n\nAdhan recording: \"The Adhan - Muslim Call to Prayer - Aaqib Azeez\" by Atcovi, Wikimedia Commons, CC BY-SA 4.0.\n\nWeather data: Open-Meteo.com, CC BY 4.0. Holm is not affiliated with Oyenza.");
            r.g.para(credit, Rect::new(X, r.y + 14.0, RW, 160.0), 12.5, false, r.g.dim);
        }
    }
}

fn point(hwnd: HWND, lp: LPARAM) -> (f32, f32) {
    let s = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    ((lp.0 as i16) as f32 / s, ((lp.0 >> 16) as i16) as f32 / s)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = unsafe { BeginPaint(hwnd, &mut ps) };
            with(|p| with_app(|a| p.draw(a, dc)));
            let _ = unsafe { EndPaint(hwnd, &ps) };
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            with(|p| {
                let at = point(hwnd, lp);
                p.mouse = Some(at);
                with_app(|a| {
                    p.slide_to(a, at.0);
                    p.drag_to(a, at.1);
                });
            });
        }
        WM_MOUSELEAVE => with(|p| {
            if p.held.is_none() {
                p.mouse = None;
            }
        }),
        // A redraw below is all it needs.
        WM_TIMER => {}
        WM_LBUTTONDOWN => {
            with(|p| {
                let at = point(hwnd, lp);
                p.slide = p.hits.iter().find(|(r, act)| matches!(act, Do::Opacity | Do::WidgetX | Do::WidgetY) && r.has(at)).copied();
                with_app(|a| p.slide_to(a, at.0));
                p.mouse = Some(at);
                p.held = p.hits.iter().find_map(|(r, act)| match act {
                    Do::Grip(tab) if r.has(at) => Some((*tab, at.1 - (r.y + r.h / 2.0 - ROW / 2.0))),
                    _ => None,
                });
                p.lifted = p.held.map(|h| h.0);
            });
            unsafe { SetCapture(hwnd) };
        }
        // Released, or taken by another window mid-drag: save the last value.
        WM_CAPTURECHANGED => with(|p| {
            if p.slide.take().is_some() | p.held.take().is_some() {
                with_app(|a| a.changed());
            }
        }),
        WM_LBUTTONUP => {
            // Read first: ReleaseCapture calls WM_CAPTURECHANGED at once, which clears it.
            let mut held = false;
            with(|p| held = p.held.is_some());
            let _ = unsafe { ReleaseCapture() };
            with(|p| {
                let at = point(hwnd, lp);
                p.focus = None;
                p.typing = false;
                // The topmost one is drawn last.
                if let Some((_, act)) = p.hits.iter().rev().find(|(r, _)| !held && r.has(at)).copied() {
                    with_app(|a| p.act(a, act));
                }
            });
        }
        WM_KEYDOWN => with(|p| match VIRTUAL_KEY(wp.0 as u16) {
            VK_TAB if !p.hits.is_empty() => {
                let n = p.hits.len();
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let next = match (p.focus, back) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                p.focus = Some(next);
                p.typing = p.hits.get(next).is_some_and(|h| h.1 == Do::Search);
            }
            VK_SPACE | VK_RETURN if !p.typing => {
                if let Some((_, act)) = p.focus.and_then(|i| p.hits.get(i)).copied() {
                    with_app(|a| p.act(a, act));
                }
            }
            key @ (VK_LEFT | VK_RIGHT) => with_app(|a| {
                let Some((_, act)) = p.focus.and_then(|i| p.hits.get(i)) else { return };
                let Some((value, min)) = knob(&mut a.data, *act) else { return };
                *value = if key == VK_LEFT { value.saturating_sub(5).max(min) } else { (*value + 5).min(100) };
                a.changed();
            }),
            key @ (VK_UP | VK_DOWN) => {
                let Some((i, Do::Grip(tab))) = p.focus.and_then(|i| Some((i, p.hits.get(i)?.1))) else { return };
                with_app(|a| {
                    let now = a.data.order.iter().position(|q| *q == tab).unwrap_or(0);
                    if a.data.move_page(tab, if key == VK_UP { now.saturating_sub(1) } else { now + 1 }) {
                        // Each row has two buttons: the switch and ☰.
                        p.focus = Some(if key == VK_UP { i - 2 } else { i + 2 });
                        a.changed();
                    }
                });
            }
            _ => {}
        }),
        WM_CHAR => with(|p| {
            if !p.typing {
                return;
            }
            match wp.0 as u16 {
                8 => {
                    p.query.pop();
                }
                13 if !p.found.is_empty() => {
                    with_app(|a| p.act(a, Do::Pick(0)));
                    return;
                }
                c => crate::add_char(&mut p.query, &mut p.half, c, 120),
            }
            with_app(|a| p.search(a));
        }),
        WM_DESTROY => {
            PANEL.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    *p = None;
                }
            });
            return LRESULT(0);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
    LRESULT(0)
}
