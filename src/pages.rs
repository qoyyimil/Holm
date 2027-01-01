//! What the island shows: the pill when idle and the pages when open.

use engine::{lang::{self, tr}, trf};
use crate::gfx::*;
use crate::logic::*;
use crate::store::{Idle, Page};
use crate::{now_local, sys, Act, App, Notice, RED};
use engine::prayer::{Prayer, Time};
use std::time::Instant;
use windows::Win32::Foundation::SYSTEMTIME;

pub type Hits = Vec<(Rect, Act)>;
/// How large the contents are drawn compared with the island around them.
pub const DENSE: f32 = 0.9;
/// How large an open page is drawn compared with the pill's contents.
pub const PAGE: f32 = 8.0 / 9.0;
pub const CARD: f32 = 720.0 / DENSE;
/// Height of the clock row at the very top; only this part can be held to drag the island.
pub const HEAD: f32 = 46.0;
/// Distance from the cards to the island's edge.
pub const SIDE: f32 = 14.0;
pub const TASK_ROWS: usize = 5;
pub const SHELF_COLS: usize = 5;

pub fn clock(t: &SYSTEMTIME) -> String {
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

/// "5 h 48 m"
pub fn span(secs: i64) -> String {
    let m = (secs + 59).max(0) / 60;
    if m >= 60 { trf!("{} j {} m", "{}h {}m", m / 60, m % 60) } else { format!("{m} m") }
}

fn bytes(n: u64) -> String {
    let n = n as f64;
    match n {
        n if n >= 1e9 => format!("{:.1} GB", n / 1e9),
        n if n >= 1e6 => format!("{:.0} MB", n / 1e6),
        n => format!("{:.0} KB", (n / 1e3).ceil()),
    }
}

/// Cut file names and titles at a character, not in the middle of its bytes.
fn chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl App {
    fn wide(&self) -> bool {
        self.page == Page::Music && self.lyrics.is_some()
    }

    pub fn open_size(&self) -> (f32, f32) {
        let h = match self.page {
            Page::Music => if self.wide() { 186.0 } else { 132.0 },
            Page::Focus => 126.0,
            Page::Today => self.today_height(),
            Page::Prayer | Page::Sky => 146.0,
            Page::Shelf => 176.0,
            Page::Tasks => 190.0,
            Page::System => 172.0,
        };
        (CARD * PAGE, (h + 130.0) * PAGE)
    }

    pub fn music_on(&self) -> bool {
        self.media.playing && self.data.on(Page::Music)
    }

    /// Nothing to report: the pill uses its idle style.
    pub fn resting(&self) -> bool {
        self.notice.is_none() && !self.music_on() && !self.focus.running() && self.countdown().is_none()
    }

    pub fn countdown(&self) -> Option<(Prayer, i64)> {
        self.data.on(Page::Prayer).then(|| self.prayer.countdown(sys::unix())).flatten()
    }

    fn lyric(&self) -> Option<&str> {
        let l = self.lyrics.as_ref()?;
        let line = &l.lines[l.line_index_at(self.song_pos())?].text;
        (!line.trim().is_empty()).then_some(line)
    }

    pub fn rest_size(&self) -> (f32, f32) {
        let (w, h) = self.pill();
        (w / DENSE, h / DENSE)
    }

    fn pill(&self) -> (f32, f32) {
        if let Some((n, _)) = &self.notice {
            return match n {
                Notice::Ask { .. } => (470.0, 48.0),
                Notice::Prayer { .. } => (330.0, 46.0),
                Notice::Event(..) => (430.0, 46.0),
                Notice::Info(_, sub) if sub.is_empty() => (470.0, 42.0),
                _ => (330.0, 42.0),
            };
        }
        if self.covered {
            return (220.0, 8.0);
        }
        if self.music_on() {
            return (if self.lyrics.is_some() { 350.0 } else { 250.0 }, 36.0);
        }
        if self.countdown().is_some() {
            return (170.0, 36.0);
        }
        if self.focus.running() {
            return (if self.data.idle == Idle::Eyes { 120.0 } else { 112.0 }, 36.0);
        }
        match self.data.idle {
            Idle::Hidden => (220.0, 8.0),
            Idle::Clock => (148.0, 36.0),
            Idle::Minimal => (72.0, 14.0),
            Idle::Eyes => (100.0, 34.0),
        }
    }

    /// Two things run at once: the timer splits off into a bubble beside the pill.
    pub fn twin(&self) -> bool {
        !self.open && !self.covered && self.notice.is_none() && self.focus.running() && (self.music_on() || self.countdown().is_some())
    }

    /// The bubble's text: minutes left, or seconds in the last minute.
    pub fn draw_twin(&self, g: &mut Gfx, x: f32, y: f32) {
        let left = self.focus.left_secs(Instant::now());
        let n = if left > 60 { left.div_ceil(60) } else { left };
        self.focus_ring(g, x, y, 12.5, 2.4);
        g.text(&n.to_string(), Rect::new(x - 14.0, y - 10.0, 28.0, 19.0), if n > 99 { 9.0 } else { 11.0 }, true, Align::Center, self.focus_color());
    }

    pub fn draw_rest(&self, g: &mut Gfx, r: Rect, hits: &mut Hits) {
        let mid = r.y + r.h / 2.0;
        let (l, right) = (r.x + 12.0, r.x + r.w - 14.0);
        if let Some((n, _)) = &self.notice {
            return self.draw_notice(g, r, n, hits);
        }
        let eyes = self.data.idle == Idle::Eyes;
        let soon = self.countdown().map(|(p, m)| trf!("{} {m} menit", "{} {m} min", p.name()));
        if self.music_on() {
            let art = Rect::new(r.x + 8.5, mid - 11.5, 23.0, 23.0);
            self.draw_art(g, art, 7.0);
            if eyes { self.draw_eyes(g, right - 12.0, mid, 0.66) } else { self.bars(g, right - 17.0, mid) }
            let end = right - if eyes { 34.0 } else { 26.0 };
            let x = art.x + art.w + 9.0;
            let (text, c) = match &soon {
                Some(s) => (s.as_str(), EMBER),
                None => (self.lyric().unwrap_or(&self.media.title), FOAM),
            };
            g.text(text, Rect::new(x, r.y, end - x, r.h), 12.5, soon.is_some(), Align::Left, c);
        } else if let Some(s) = soon {
            moon(g, l + 9.0, mid, EMBER);
            g.text(&s, Rect::new(l + 24.0, r.y, 130.0, r.h), 13.0, true, Align::Left, EMBER);
        } else if self.focus.running() {
            let t = mmss(self.focus.left_secs(Instant::now()));
            if eyes { self.draw_eyes(g, l + 14.0, mid, 0.66) } else { self.focus_ring(g, l + 9.0, mid, 7.5, 2.5) }
            g.text(&t, Rect::new(l + 22.0, r.y, right - l - 24.0, r.h), 13.5, true, Align::Right, self.focus_color());
        } else if eyes {
            self.draw_eyes(g, r.x + r.w / 2.0, mid, 1.0);
        } else if self.data.idle == Idle::Clock {
            let t = now_local();
            let day = format!("{} {}", &lang::day_name(t.wDayOfWeek as usize)[..3], t.wDay);
            g.text(&day, Rect::new(l + 4.0, r.y, 60.0, r.h), 12.5, false, Align::Left, g.dim);
            g.text(&clock(&t), Rect::new(right - 62.0, r.y, 60.0, r.h), 13.5, true, Align::Right, FOAM);
        }
    }

    fn draw_notice(&self, g: &mut Gfx, r: Rect, n: &Notice, hits: &mut Hits) {
        let mid = r.y + r.h / 2.0;
        let (l, right) = (r.x + 12.0, r.x + r.w - 14.0);
        let (title, sub, color) = match n {
            Notice::Ask { id, from, count, size, text } => {
                let title = match text {
                    Some(_) => trf!("{from} mau kirim teks", "{from} wants to send text"),
                    None => trf!("{from} mau kirim {}", "{from} wants to send {}", lang::files(*count)),
                };
                g.text(&title, Rect::new(l + 6.0, r.y + 5.0, 270.0, 20.0), 13.0, true, Align::Left, FOAM);
                g.text(&text.clone().unwrap_or_else(|| bytes(*size)), Rect::new(l + 6.0, r.y + 24.0, 260.0, 18.0), 12.0, false, Align::Left, g.dim);
                let no = Rect::new(right - 168.0, mid - 15.0, 78.0, 30.0);
                let yes = Rect::new(right - 84.0, mid - 15.0, 84.0, 30.0);
                self.button(g, no, tr("Tolak", "Decline"), None, Act::Answer(*id, false), hits);
                self.button(g, yes, tr("Terima", "Accept"), Some(EMBER), Act::Answer(*id, true), hits);
                return;
            }
            Notice::Prayer { prayer, time, adhan } => {
                moon(g, l + 11.0, mid, EMBER);
                let title = trf!("Udah masuk {}", "Time for {}", prayer.name());
                g.text(&title, Rect::new(l + 28.0, r.y, 170.0, r.h), 14.0, true, Align::Left, FOAM);
                if *adhan {
                    self.button(g, Rect::new(right - 88.0, mid - 15.0, 88.0, 30.0), tr("Matiin", "Stop"), None, Act::StopAdhan, hits);
                } else {
                    g.text(time, Rect::new(right - 80.0, r.y, 80.0, r.h), 14.0, true, Align::Right, EMBER);
                }
                return;
            }
            Notice::Power(pct, true) => (tr("Lagi dicas", "Charging").to_string(), format!("{pct}%"), EMBER),
            Notice::Power(pct, false) => {
                (tr("Charger dicabut", "Unplugged").to_string(), format!("{pct}%"), if *pct <= 20 { RED } else { FOAM })
            }
            Notice::Bluetooth(c) => (
                c.name.clone(),
                match (c.connected, c.battery) {
                    (true, Some(b)) => format!("{b}%"),
                    (true, None) => tr("Nyambung", "Connected").into(),
                    _ => tr("Putus", "Disconnected").into(),
                },
                if c.connected { EMBER } else { g.dim },
            ),
            Notice::Info(t, s) => (t.to_string(), s.clone(), EMBER),
            Notice::Event(t, s) => (t.clone(), s.clone(), EMBER),
        };
        g.dot(l + 8.0, mid, 4.0, color);
        let sub_w = g.measure(&sub, 13.0, false).min(170.0) + 2.0;
        g.text(&title, Rect::new(l + 24.0, r.y, right - sub_w - l - 34.0, r.h), 13.5, true, Align::Left, FOAM);
        g.text(&sub, Rect::new(right - sub_w, r.y, sub_w, r.h), 13.0, false, Align::Right, color);
    }

    pub fn hover(&self, r: Rect) -> bool {
        self.at().is_some_and(|m| r.has(m))
    }

    /// `hot`: the main button's colour.
    pub fn button(&self, g: &mut Gfx, r: Rect, label: &str, hot: Option<Rgb>, act: Act, hits: &mut Hits) {
        let hover = self.hover(r);
        match hot {
            Some(c) => g.fill(r, r.h / 2.0, c, if hover { 0.85 } else { 1.0 }),
            None => g.fill(r, r.h / 2.0, FOAM, if hover { 0.22 } else { 0.13 }),
        }
        g.text(label, r, 12.5, true, Align::Center, if hot.is_some() { INK } else { FOAM });
        hits.push((r, act));
    }

    pub fn cross(&self, g: &Gfx, r: Rect, act: Act, hits: &mut Hits) {
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let c = if self.hover(r) { FOAM } else { g.dim };
        g.line((x - 3.5, y - 3.5), (x + 3.5, y + 3.5), 1.5, c);
        g.line((x + 3.5, y - 3.5), (x - 3.5, y + 3.5), 1.5, c);
        hits.push((r, act));
    }

    pub fn draw_art(&self, g: &mut Gfx, r: Rect, radius: f32) {
        match &self.media.art {
            Some(a) => {
                let side = crate::media::ART;
                let id = std::sync::Arc::as_ptr(a) as u64;
                g.image(Image { slot: Slot::Art, id, w: side, h: side, px: &a.px }, r, radius)
            }
            None => {
                g.fill(r, radius, FOAM, 0.17);
                note(g, r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 34.0, g.dim);
            }
        }
    }

    /// Decoration only: it doesn't read the PC's sound.
    fn bars(&self, g: &Gfx, x: f32, mid: f32) {
        let t = self.start.elapsed().as_secs_f32();
        for i in 0..4 {
            let f = i as f32;
            let wave = (t * (5.1 + f * 1.3) + f * 1.9).sin() * 0.5 + (t * (3.2 + f * 0.7) + f).sin() * 0.5;
            let h = if self.bars_move() { 4.0 + 10.0 * (0.5 + 0.5 * wave) } else { [7.0, 13.0, 9.0, 5.0][i] };
            g.fill(Rect::new(x + f * 5.0, mid - h / 2.0, 3.0, h), 1.5, self.accent(), 1.0);
        }
    }

    fn focus_ring(&self, g: &Gfx, x: f32, y: f32, r: f32, width: f32) {
        let part = self.focus.left(Instant::now()).as_secs_f32() / self.focus.total().as_secs_f32();
        g.ring(x, y, r, width, part, self.focus_color());
    }

    pub fn draw_open(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let (w, h) = (CARD, self.open_size().1 / PAGE);
        let t = now_local();
        g.text(&clock(&t), Rect::new(x + 22.0, y + 14.0, 50.0, 24.0), 14.5, true, Align::Left, FOAM);
        let date = lang::date(t.wDayOfWeek, t.wDay, t.wMonth);
        g.text(&date, Rect::new(x + 72.0, y + 14.0, 240.0, 24.0), 13.0, false, Align::Left, g.dim);
        if let Some((pct, charging)) = self.battery {
            let c = if pct <= 20 && !charging { RED } else { EMBER };
            g.ring(x + w - 30.0, y + 26.0, 7.0, 2.4, pct as f32 / 100.0, c);
            if charging {
                g.dot(x + w - 30.0, y + 26.0, 2.4, c);
            }
            g.text(&format!("{pct}%"), Rect::new(x + w - 104.0, y + 14.0, 60.0, 24.0), 12.5, true, Align::Right, FOAM);
        }
        let ty = y + h - 44.0;
        let mut tx = x + SIDE;
        // The tab row uses the logo's shape: one pill with an orange fill on the open tab.
        let on_w = g.measure(self.page.label(), 12.5, true) + 46.0;
        let others = self.data.tabs().filter(|p| *p != self.page).count() as f32;
        g.fill(Rect::new(tx, ty, on_w + others * 36.0, 30.0), 15.0, FOAM, 0.07);
        for page in self.data.tabs() {
            let on = page == self.page;
            let label = if on { on_w } else { 36.0 };
            let r = Rect::new(tx, ty, label, 30.0);
            let hover = self.hover(r);
            if on {
                g.hot(Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, 24.0), 12.0);
            }
            let c = if on { INK } else if hover { FOAM } else { g.dim };
            icon(g, page, r.x + 18.0, r.y + 15.0, c);
            if on {
                g.text(page.label(), Rect::new(r.x + 32.0, r.y, r.w - 32.0, r.h), 12.5, true, Align::Left, c);
            }
            hits.push((r, Act::Go(page)));
            tx += r.w;
        }
        let gear = Rect::new(x + w - SIDE - 32.0, ty, 32.0, 30.0);
        sliders(g, gear.x + 16.0, gear.y + 15.0, if self.hover(gear) { FOAM } else { g.dim });
        hits.push((gear, Act::Settings));
        let pin = Rect::new(gear.x - 34.0, ty, 32.0, 30.0);
        if self.pinned {
            g.fill(Rect::new(pin.x + 2.0, pin.y + 1.0, 28.0, 28.0), 14.0, EMBER, 0.22);
        }
        let c = if self.pinned { EMBER } else if self.hover(pin) { FOAM } else { g.dim };
        pushpin(g, pin.x + 16.0, pin.y + 15.0, c);
        hits.push((pin, Act::Pin));
        g.alpha *= self.fade.x.clamp(0.0, 1.0);
        let y = y + 62.0;
        match self.page {
            Page::Music => self.draw_music(g, x, y, hits),
            Page::Today => self.draw_today(g, x, y, &t, hits),
            Page::Prayer => self.draw_prayer(g, x, y, hits),
            Page::Shelf => self.draw_shelf(g, x, y, hits),
            Page::Tasks => self.draw_tasks(g, x, y, hits),
            Page::Focus => self.draw_focus(g, x, y, hits),
            Page::System => self.draw_system(g, x, y),
            Page::Sky => self.draw_sky(g, x, y, hits),
        }
    }

    /// The record on the left, a large title and the buttons at the top, then a page-wide wave that doubles as the seek bar.
    fn draw_music(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let m = &self.media;
        let (cx, cy) = (x + SIDE + 62.0, y + 62.0);
        self.draw_disc(g, cx, cy, 60.0);
        let l = x + SIDE + 146.0;
        let w = x + CARD - SIDE - 6.0 - l;
        if !m.present {
            g.text(tr("Belum ada lagu", "Nothing playing"), Rect::new(l, y + 34.0, w, 30.0), 21.0, true, Align::Left, FOAM);
            g.text(tr("Putar lagu di Spotify, YouTube, atau lainnya.", "Play something in Spotify, YouTube, or another app."), Rect::new(l, y + 64.0, w, 20.0), 12.5, false, Align::Left, g.dim);
            return;
        }
        let keys = Rect::new(l + w - 138.0, y + 2.0, 138.0, 44.0);
        g.fill(keys, 22.0, FOAM, 0.08);
        self.transport(g, keys.x + keys.w / 2.0, keys.y + 22.0, 0.8, hits);
        g.text(&m.title, Rect::new(l, y, w - 154.0, 28.0), 20.0, true, Align::Left, FOAM);
        let sub = if m.artist.is_empty() { m.app.clone() } else { format!("{}  ·  {}", m.artist, m.app) };
        g.text(&sub, Rect::new(l, y + 27.0, w - 154.0, 20.0), 12.5, false, Align::Left, g.dim);
        self.draw_wave(g, Rect::new(l, y + 58.0, w, 40.0), hits);
        if let (true, Some(lyrics)) = (self.wide(), &self.lyrics) {
            // One large line below the wave; the next one waits underneath.
            let (mid, whole, top) = (self.verse.x, g.alpha, y + 130.0);
            g.clip(Rect::new(l, top - 4.0, w, 60.0));
            for i in (mid - 1.0).ceil() as i64..=(mid + 2.0).floor() as i64 {
                let text = match usize::try_from(i) {
                    Ok(i) => match lyrics.lines.get(i) {
                        Some(l) => l.text.trim(),
                        None => continue,
                    },
                    Err(_) => "",
                };
                // Distance from the line being sung: 0 is large and bright, 1 is small and g.dim.
                let far = i as f32 - mid;
                let near = 1.0 - far.abs().min(1.0);
                g.alpha = whole * if far < 0.0 { 1.0 + far } else { (0.5 + 0.5 * near) * (2.0 - far).clamp(0.0, 1.0) };
                let line = top + 30.0 * far;
                // Scaled down rather than set in a smaller font, so the motion is smooth.
                g.zoom(0.76 + 0.24 * near, (l, line), |g| {
                    g.text(if text.is_empty() { "♪" } else { text }, Rect::new(l, line, w, 28.0), 18.0, true, Align::Left, FOAM)
                });
            }
            g.alpha = whole;
            g.unclip();
        }
    }

    /// The song's cover as a vinyl record.
    fn draw_disc(&self, g: &mut Gfx, x: f32, y: f32, r: f32) {
        let round = |r: f32| Rect::new(x - r, y - r, r * 2.0, r * 2.0);
        g.fill(round(r), r, (0.03, 0.03, 0.04), 1.0);
        for k in 0..4 {
            let k = r * (0.95 - k as f32 * 0.055);
            g.stroke(round(k), k, 0.8, PAPER, 0.13);
        }
        self.draw_art(g, round(r * 0.72), r * 0.72);
        g.fill(round(r * 0.13), r * 0.13, (0.03, 0.03, 0.04), 1.0);
        g.dot(x, y, r * 0.05, self.accent());
    }

    /// A decorative wave: its shape comes from the song's title, not its sound. Click to jump to a position.
    fn draw_wave(&self, g: &mut Gfx, r: Rect, hits: &mut Hits) {
        let m = &self.media;
        if m.end <= 0 {
            return;
        }
        let total = m.end as f64 / 1e7;
        let pos = self.song_pos();
        let part = (pos / total).clamp(0.0, 1.0) as f32;
        let hover = m.can_seek && self.hover(r);
        let n = (r.w / 7.0) as usize;
        let step = r.w / n as f32;
        for i in 0..n {
            let h = wave(&m.title, i, n) * r.h * if hover { 1.0 } else { 0.9 };
            let bar = Rect::new(r.x + i as f32 * step, r.y + (r.h - h) / 2.0, 4.0, h);
            let done = part * n as f32 - i as f32;
            if done < 1.0 {
                g.fill(bar, 2.0, FOAM, 0.2);
            }
            if done > 0.0 {
                g.alpha *= done.min(1.0);
                g.fill(bar, 2.0, self.accent(), 1.0);
                g.alpha /= done.min(1.0);
            }
        }
        let row = Rect::new(r.x, r.y + r.h + 4.0, r.w, 18.0);
        g.text(&mmss(pos as u64), row, 11.5, true, Align::Left, FOAM);
        g.text(&mmss(total as u64), row, 11.5, false, Align::Right, g.dim);
        if m.can_seek {
            hits.push((r, Act::Seek(r)));
        }
    }

    /// The play or pause circle.
    pub fn play_dot(&self, g: &Gfx, x: f32, y: f32, r: f32, on: bool, act: Act, hits: &mut Hits) {
        let b = Rect::new(x - r, y - r, r * 2.0, r * 2.0);
        // The song's button is white, unless the theme gives it a gradient or a white background.
        if matches!(act, Act::Toggle) && !g.sunset && !g.light { g.fill(b, r, FOAM, 1.0) } else { g.hot(b, r) }
        if self.hover(b) {
            g.fill(b, r, INK, 0.13);
        }
        let k = r / 20.0;
        if on {
            for dx in [-6.5, 2.0] {
                g.fill(Rect::new(x + dx * k, y - 7.5 * k, 4.5 * k, 15.0 * k), 1.5 * k, INK, 1.0);
            }
        } else {
            g.poly(&[(x - 4.5 * k, y - 7.0 * k), (x + 7.5 * k, y), (x - 4.5 * k, y + 7.0 * k)], INK);
        }
        hits.push((b, act));
    }

    /// The previous, play, and next buttons around `cx`; `k` = their size.
    pub fn transport(&self, g: &Gfx, cx: f32, cy: f32, k: f32, hits: &mut Hits) {
        let m = &self.media;
        self.play_dot(g, cx, cy, 20.0 * k, m.playing, Act::Toggle, hits);
        for (dir, can, act) in [(-1.0, m.can_prev, Act::Prev), (1.0, m.can_next, Act::Next)] {
            let bx = cx + dir * 58.0 * k;
            let r = Rect::new(bx - 18.0 * k, cy - 18.0 * k, 36.0 * k, 36.0 * k);
            if can && self.hover(r) {
                g.fill(r, 18.0 * k, FOAM, 0.1);
            }
            let c = if can { FOAM } else if g.light { (0.75, 0.75, 0.77) } else { (0.35, 0.35, 0.37) };
            let s = dir * k;
            g.poly(&[(bx - s * 5.0, cy - 5.5 * k), (bx + s * 3.0, cy), (bx - s * 5.0, cy + 5.5 * k)], c);
            g.line((bx + s * 6.0, cy - 5.5 * k), (bx + s * 6.0, cy + 5.5 * k), 2.0 * k, c);
            if can {
                hits.push((r, act));
            }
        }
    }

    pub fn no_place(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let l = x + SIDE;
        g.text(tr("Pilih kotamu dulu", "Choose your city first"), Rect::new(l + 6.0, y + 14.0, 400.0, 26.0), 17.0, true, Align::Left, FOAM);
        let why = if self.prayer.note.is_empty() { tr("Lagi nyari lokasimu…", "Finding your location…") } else { self.prayer.note };
        g.para(why, Rect::new(l + 6.0, y + 44.0, 440.0, 40.0), 12.5, false, g.dim);
        self.button(g, Rect::new(l + 6.0, y + 92.0, 150.0, 34.0), tr("Pilih kota", "Choose city"), Some(EMBER), Act::SettingsPrayer, hits);
    }

    /// The day as a row of pills: the longer the period, the longer its pill.
    fn draw_prayer(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let s = &self.prayer;
        let (l, w) = (x + SIDE, CARD - SIDE * 2.0);
        let (Some(today), Some(next), Some(place)) = (&s.today, s.next, &s.place) else {
            return self.no_place(g, x, y, hits);
        };
        let now = sys::unix();
        g.fill(Rect::new(l, y, 44.0, 44.0), 22.0, EMBER, 0.2);
        match next.prayer {
            Prayer::Isha => moon(g, l + 22.0, y + 22.0, EMBER),
            Prayer::Dhuhr | Prayer::Asr => sunny(g, l + 22.0, y + 22.0, false, EMBER),
            _ => sunny(g, l + 22.0, y + 24.0, true, EMBER),
        }
        let left = span(next.at - now);
        let big = g.measure(&left, 29.0, true);
        g.text(&left, Rect::new(l + 58.0, y, big + 4.0, 44.0), 29.0, true, Align::Left, FOAM);
        let day = if next.at > today.isha { tr("besok", "tomorrow") } else { tr("pukul", "at") };
        let until = trf!("menuju {}", "until {}", next.prayer.name());
        g.text(&until, Rect::new(l + big + 74.0, y + 4.0, 200.0, 19.0), 13.5, true, Align::Left, EMBER);
        g.text(&format!("{day} {}", s.hhmm(next.at)), Rect::new(l + big + 74.0, y + 22.0, 200.0, 18.0), 12.5, false, Align::Left, g.dim);
        let right = Rect::new(l + w - 250.0, y + 4.0, 246.0, 19.0);
        g.text(&place.label, right, 13.0, true, Align::Right, FOAM);
        g.text(&s.hijri, Rect { y: y + 22.0, h: 18.0, ..right }, 12.5, false, Align::Right, g.dim);

        let times: Vec<Time> = Time::ALL.into_iter().filter(|t| *t != Time::Imsak).collect();
        let at: Vec<i64> = times.iter().map(|t| today.get(*t)).collect();
        // Before Fajr, last night's Isha is still running.
        let current = at.iter().rposition(|t| *t <= now).unwrap_or(at.len() - 1);
        let ends: Vec<i64> = at.iter().skip(1).copied().chain([at[0] + 86_400]).collect();
        let gap = 5.0;
        let spare = w - gap * 5.0 - 82.0 * 6.0;
        let mut px = l;
        for (i, t) in times.iter().enumerate() {
            let r = Rect::new(px, y + 58.0, 82.0 + spare * (ends[i] - at[i]) as f32 / 86_400.0, 54.0);
            px += r.w + gap;
            let on = i == current;
            let (name, time) = (if on { INK } else { g.dim }, if on { INK } else if at[i] < now { g.dim } else { FOAM });
            if on {
                g.hot(r, 27.0);
                let gone = if at[i] <= now { now - at[i] } else { now + 86_400 - at[i] } as f32 / (ends[i] - at[i]) as f32;
                let rail = Rect::new(r.x + 18.0, r.y + 44.0, r.w - 36.0, 3.0);
                g.fill(rail, 1.5, INK, 0.22);
                g.fill(Rect { w: (rail.w * gone).max(3.0), ..rail }, 1.5, INK, 1.0);
            } else {
                g.fill(r, 27.0, FOAM, 0.08);
                if t.name() == next.prayer.name() {
                    g.stroke(r, 27.0, 1.4, EMBER, 1.0);
                }
            }
            let ty = r.y + if on { 5.0 } else { 9.0 };
            g.text(t.name(), Rect::new(r.x, ty, r.w, 17.0), 12.0, false, Align::Center, name);
            g.text(&s.hhmm(at[i]), Rect::new(r.x, ty + 16.0, r.w, 21.0), 15.5, true, Align::Center, time);
        }

        let fy = y + 124.0;
        g.text(&format!("Imsak {}", s.hhmm(today.get(Time::Imsak))), Rect::new(l + 4.0, fy, 300.0, 20.0), 12.0, false, Align::Left, g.dim);
        // The qibla arrow is relative to north, not to the way the PC faces.
        let q = trf!("Kiblat {:.0}° dari utara", "Qibla {:.0}° from north", s.qibla);
        let end = l + w - 4.0;
        g.text(&q, Rect::new(end - 170.0, fy, 170.0, 20.0), 12.0, false, Align::Right, g.dim);
        let (cx, cy, a) = (end - g.measure(&q, 12.0, false) - 16.0, fy + 10.0, (s.qibla as f32).to_radians());
        g.stroke(Rect::new(cx - 8.0, cy - 8.0, 16.0, 16.0), 8.0, 1.2, g.dim, 1.0);
        g.line((cx - a.sin() * 3.5, cy + a.cos() * 3.5), (cx + a.sin() * 5.5, cy - a.cos() * 5.5), 2.0, EMBER);
    }

    fn draw_shelf(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let l = x + 20.0;
        let w = CARD - 40.0;
        if let Some(p) = &self.phone {
            let (n, side) = (p.qr.size, 164.0);
            let q = Rect::new(l, y, side, side);
            g.fill(q, 10.0, PAPER, 1.0);
            // Four empty modules on every side, as the QR standard requires.
            let m = side / (n + 8) as f32;
            for j in 0..n {
                for i in (0..n).filter(|i| p.qr.get(*i, j)) {
                    // Slightly larger, so no white lines show between modules.
                    g.fill(Rect::new(q.x + (i + 4) as f32 * m, q.y + (j + 4) as f32 * m, m + 0.2, m + 0.2), 0.0, INK, 1.0);
                }
            }
            let tx = l + side + 22.0;
            let tw = w - side - 22.0;
            g.text(if p.send { tr("Scan buat ambil file", "Scan to get files") } else { tr("Scan buat kirim file atau teks", "Scan to send files or text") }, Rect::new(tx, y + 4.0, tw, 24.0), 16.0, true, Align::Left, FOAM);
            let why = if p.send {
                tr("HP yang nge-scan bisa ambil semua file di rak, kecuali folder. HP dan PC harus di Wi-Fi yang sama. Jangan pakai Wi-Fi umum.", "Any phone that scans this can take every file on the shelf, except folders. Phone and PC must be on the same Wi-Fi. Don't use public Wi-Fi.")
            } else {
                tr("Pilih file atau ketik teks di HP, lalu klik Terima di sini. Teksnya langsung tersalin. HP dan PC harus di Wi-Fi yang sama. Jangan pakai Wi-Fi umum.", "Pick files or type text on the phone, then click Accept here. Text goes straight to the clipboard. Phone and PC must be on the same Wi-Fi. Don't use public Wi-Fi.")
            };
            g.para(why, Rect::new(tx, y + 30.0, tw, 70.0), 12.5, false, g.dim);
            let (tip, c) = match p.sent {
                0 => (tr("Kalau Windows minta izin jaringan, pilih Private.", "If Windows asks about network access, pick Private.").to_string(), g.dim),
                n => (trf!("{} terkirim ke HP", "{} sent to phone", lang::files(n)), EMBER),
            };
            g.text(&tip, Rect::new(tx, y + 101.0, tw, 18.0), 12.0, false, Align::Left, c);
            self.button(g, Rect::new(tx, y + 124.0, 100.0, 34.0), tr("Tutup", "Close"), Some(EMBER), Act::PhoneStop, hits);
            return;
        }
        if self.incoming {
            let r = Rect::new(l, y, w, 170.0);
            g.fill(r, 18.0, EMBER, 0.12);
            g.stroke(r, 18.0, 2.0, EMBER, 1.0);
            g.text(tr("Lepas di sini", "Drop here"), r, 18.0, true, Align::Center, EMBER);
            return;
        }
        let items = &self.data.shelf;
        let count = if items.is_empty() { tr("Masih kosong", "Empty").into() } else { lang::files(items.len()) };
        g.text(&count, Rect::new(l, y, 200.0, 28.0), 12.5, false, Align::Left, g.dim);
        self.button(g, Rect::new(l + w - 128.0, y, 128.0, 28.0), tr("Terima dari HP", "Get from phone"), None, Act::PhoneStart(false), hits);
        if items.is_empty() {
            let r = Rect::new(l, y + 40.0, w, 122.0);
            g.stroke(r, 16.0, 1.2, FOAM, 0.2);
            g.text(tr("Seret file ke sini", "Drag files here"), Rect::new(l, y + 72.0, w, 24.0), 15.0, true, Align::Center, FOAM);
            let why = tr("File aslinya nggak pindah. Dari rak, file bisa dikirim ke HP.", "The originals stay where they are. You can send shelf files to your phone.");
            g.text(why, Rect::new(l, y + 96.0, w, 20.0), 12.5, false, Align::Center, g.dim);
            return;
        }
        self.button(g, Rect::new(l + w - 348.0, y, 96.0, 28.0), tr("Kosongin", "Clear"), None, Act::ShelfClear, hits);
        self.button(g, Rect::new(l + w - 244.0, y, 108.0, 28.0), tr("Kirim ke HP", "Send to phone"), None, Act::PhoneStart(true), hits);
        let cw = w / SHELF_COLS as f32;
        let shown = items.iter().enumerate().skip(self.scroll * SHELF_COLS).take(SHELF_COLS * 2);
        for (k, (i, p)) in shown.enumerate() {
            let r = Rect::new(l + (k % SHELF_COLS) as f32 * cw, y + 36.0 + (k / SHELF_COLS) as f32 * 72.0, cw - 6.0, 68.0);
            let hover = self.hover(r);
            g.fill(r, 12.0, FOAM, if hover { 0.14 } else { 0.07 });
            let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
            let ext = p.extension().map_or("FOLDER".into(), |e| chars(&e.to_string_lossy().to_uppercase(), 5));
            g.text(&ext, Rect::new(r.x + 4.0, r.y + 12.0, r.w - 8.0, 22.0), 14.0, true, Align::Center, EMBER);
            g.text(&name, Rect::new(r.x + 6.0, r.y + 40.0, r.w - 12.0, 20.0), 11.5, false, Align::Center, FOAM);
            if hover {
                self.cross(g, Rect::new(r.x + r.w - 22.0, r.y + 2.0, 20.0, 20.0), Act::ShelfDrop(i), hits);
            }
            hits.push((r, Act::ShelfItem(i)));
        }
    }

    fn draw_tasks(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let (l, w) = (x + 20.0, CARD - 40.0);
        let field = Rect::new(l, y, w, 32.0);
        g.fill(field, 16.0, FOAM, if self.typing { 0.16 } else { 0.09 });
        input(g, field, &self.input, tr("Mau ngerjain apa? Ketik, terus Enter", "What needs doing? Type it, then press Enter"), self.typing);
        hits.push((field, Act::TaskField));
        let tasks = &self.data.tasks;
        if tasks.is_empty() {
            g.text(tr("Belum ada tugas.", "No tasks yet."), Rect::new(l, y + 76.0, w, 24.0), 13.0, false, Align::Center, g.dim);
            return;
        }
        for (k, (i, t)) in tasks.iter().enumerate().skip(self.scroll).take(TASK_ROWS).enumerate() {
            let r = Rect::new(l, y + 38.0 + k as f32 * 25.0, w - 28.0, 24.0);
            let (cx, cy) = (r.x + 12.0, r.y + 12.0);
            if t.done {
                g.dot(cx, cy, 7.5, EMBER);
                g.line((cx - 3.0, cy), (cx - 0.8, cy + 2.6), 1.6, INK);
                g.line((cx - 0.8, cy + 2.6), (cx + 3.4, cy - 2.6), 1.6, INK);
            } else {
                g.stroke(Rect::new(cx - 7.0, cy - 7.0, 14.0, 14.0), 7.0, 1.4, if self.hover(r) { FOAM } else { g.dim }, 1.0);
            }
            g.text(&t.text, Rect::new(r.x + 28.0, r.y, r.w - 30.0, r.h), 13.0, false, Align::Left, if t.done { g.dim } else { FOAM });
            hits.push((r, Act::TaskDone(i)));
            self.cross(g, Rect::new(l + w - 26.0, r.y, 24.0, 24.0), Act::TaskDrop(i), hits);
        }
        let done = tasks.iter().filter(|t| t.done).count();
        let sum = trf!("{done} dari {} beres", "{done} of {} done", tasks.len());
        g.text(&sum, Rect::new(l + 4.0, y + 166.0, 200.0, 22.0), 12.0, false, Align::Left, g.dim);
        if done > 0 {
            self.button(g, Rect::new(l + w - 150.0, y + 163.0, 150.0, 26.0), tr("Hapus yang beres", "Clear completed"), None, Act::TasksClear, hits);
        }
    }

    /// The focus session as a large pill whose fill drains over time.
    fn draw_focus(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let f = &self.focus;
        let (l, w) = (x + SIDE, CARD - SIDE * 2.0);
        let part = f.left(Instant::now()).as_secs_f32() / f.total().as_secs_f32();
        let r = Rect::new(l, y, w, 80.0);
        g.tube(r, part, self.focus_color(), if f.started() { 0.34 } else { 0.16 });
        self.play_dot(g, l + 40.0, y + 40.0, 28.0, f.running(), Act::FocusToggle, hits);
        g.text(&mmss(f.left_secs(Instant::now())), Rect::new(l + 86.0, y, 180.0, 80.0), 40.0, true, Align::Left, FOAM);
        let end = l + w - 30.0;
        g.text(if f.on_break { tr("Istirahat", "Break") } else { tr("Fokus", "Focus") }, Rect::new(end - 220.0, y + 18.0, 220.0, 24.0), 17.0, true, Align::Right, FOAM);
        let sub = match f.done {
            0 => tr("Belum ada sesi yang kelar", "No sessions done yet").to_string(),
            1 => tr("1 sesi kelar", "1 session done").into(),
            n => trf!("{n} sesi kelar", "{n} sessions done"),
        };
        g.text(&sub, Rect::new(end - 220.0, y + 42.0, 220.0, 20.0), 12.5, false, Align::Right, g.soft());
        let mut bx = l;
        // The length can only be changed before the start, so a stray click doesn't lose the session.
        for (label, act) in [("-5", Act::FocusLess), ("+5", Act::FocusMore)].into_iter().filter(|_| !f.started()) {
            self.button(g, Rect::new(bx, y + 92.0, 52.0, 32.0), label, None, act, hits);
            bx += 58.0;
        }
        let hint = if f.started() { "" } else { tr("menit", "minutes") };
        g.text(hint, Rect::new(bx + 4.0, y + 92.0, 80.0, 32.0), 12.5, false, Align::Left, g.dim);
        self.button(g, Rect::new(l + w - 84.0, y + 92.0, 84.0, 32.0), "Reset", None, Act::FocusReset, hits);
    }

    fn draw_system(&self, g: &mut Gfx, x: f32, y: f32) {
        let i = &self.system;
        let l = x + 20.0;
        let disk = i.disk.0 as f32 / i.disk.1.max(1) as f32;
        let heat = |v: f32| if v > 0.9 { RED } else { EMBER };
        for (k, (name, v)) in
            [("CPU", Some(i.cpu)), ("GPU", i.gpu), (tr("Memori", "Memory"), Some(i.memory)), ("Disk C:", Some(disk))].into_iter().enumerate()
        {
            meter(g, l, y + 2.0 + k as f32 * 25.0, 212.0, name, v, heat(v.unwrap_or(0.0)));
        }
        let free = trf!("Sisa {} di C:", "{} free on C:", bytes(i.disk.1 - i.disk.0));
        g.text(&free, Rect::new(l, y + 104.0, 212.0, 18.0), 12.0, false, Align::Left, g.dim);
        for (k, (name, v)) in [("Download", i.down), ("Upload", i.up)].into_iter().enumerate() {
            let r = Rect::new(l, y + 130.0 + k as f32 * 21.0, 212.0, 18.0);
            g.text(name, r, 12.0, false, Align::Left, g.dim);
            g.text(&format!("{}/s", bytes(v)), r, 12.0, true, Align::Right, FOAM);
        }
        let (rx, rw) = (x + 262.0, CARD - 282.0);
        g.text(tr("Yang paling berat", "Using the most"), Rect::new(rx, y, rw, 20.0), 12.0, false, Align::Left, g.dim);
        for (k, (name, cpu, mem)) in i.top.iter().enumerate() {
            let r = Rect::new(rx, y + 26.0 + k as f32 * 28.0, rw, 24.0);
            g.text(name, Rect { w: 120.0, ..r }, 13.0, false, Align::Left, FOAM);
            g.text(&bytes(*mem), Rect { w: rw - 52.0, ..r }, 12.0, false, Align::Right, g.dim);
            g.text(&format!("{:.0}%", cpu * 100.0), r, 13.0, true, Align::Right, FOAM);
        }
    }
}

/// A filled pill with its name and number inside.
fn meter(g: &mut Gfx, x: f32, y: f32, w: f32, name: &str, v: Option<f32>, c: Rgb) {
    let r = Rect::new(x, y, w, 21.0);
    g.tube(r, v.unwrap_or(0.0), c, 0.42);
    let inner = Rect::new(x + 11.0, y, w - 22.0, 21.0);
    g.text(name, inner, 12.0, false, Align::Left, FOAM);
    let label = v.map_or("–".into(), |v| format!("{:.0}%", v * 100.0));
    g.text(&label, inner, 12.0, true, Align::Right, FOAM);
}

/// Height of bar `i` of `n`, 0..1. The same song always has the same shape.
fn wave(title: &str, i: usize, n: usize) -> f32 {
    let seed = title.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let (a, b) = ((seed % 97) as f32 / 9.0, (seed / 97 % 89) as f32 / 7.0);
    let t = i as f32;
    let beat = (t * 0.9 + a).sin() * 0.5 + (t * 2.3 + b).sin() * 0.3 + (t * 0.21 + a + b).sin() * 0.5;
    let ends = (t.min((n - 1 - i.min(n - 1)) as f32) / 6.0).min(1.0);
    (0.2 + 0.8 * (0.5 + beat / 2.6)) * (0.35 + 0.65 * ends)
}

/// The input box's content; long text shifts so its end stays visible.
pub fn input(g: &mut Gfx, r: Rect, text: &str, hint: &str, typing: bool) {
    let inner = Rect::new(r.x + 14.0, r.y, r.w - 28.0, r.h);
    if text.is_empty() {
        g.text(hint, inner, 13.0, false, Align::Left, g.dim);
    }
    let w = g.measure(text, 13.0, false);
    let over = (w + 2.0 - inner.w).max(0.0);
    g.clip(inner);
    g.text(text, Rect { x: inner.x - over, w: w + 4.0, ..inner }, 13.0, false, Align::Left, FOAM);
    g.unclip();
    if typing {
        let cx = inner.x + w - over + 1.0;
        g.line((cx, r.y + r.h / 2.0 - 7.0), (cx, r.y + r.h / 2.0 + 7.0), 1.3, EMBER);
    }
}

fn icon(g: &Gfx, page: Page, x: f32, y: f32, c: Rgb) {
    let w = 1.5;
    match page {
        Page::Music => note(g, x, y, 1.0, c),
        Page::Today => {
            g.stroke(Rect::new(x - 6.0, y - 5.5, 12.0, 11.5), 2.5, w, c, 1.0);
            g.line((x - 5.5, y - 1.5), (x + 5.5, y - 1.5), w, c);
        }
        Page::Prayer => moon(g, x, y, c),
        Page::Shelf => {
            g.stroke(Rect::new(x - 6.0, y - 5.0, 12.0, 10.5), 2.5, w, c, 1.0);
            g.line((x - 6.0, y + 1.0), (x - 2.5, y + 1.0), w, c);
            g.line((x + 2.5, y + 1.0), (x + 6.0, y + 1.0), w, c);
        }
        Page::Tasks => {
            for dy in [-3.5, 3.5] {
                g.dot(x - 5.0, y + dy, 1.5, c);
                g.line((x - 1.0, y + dy), (x + 6.0, y + dy), w, c);
            }
        }
        Page::Focus => {
            g.stroke(Rect::new(x - 6.0, y - 6.0, 12.0, 12.0), 6.0, w, c, 1.0);
            g.line((x, y), (x, y - 3.0), w, c);
            g.line((x, y), (x + 2.5, y), w, c);
        }
        Page::System => {
            for (dx, h) in [(-4.5, 5.0), (0.0, 11.0), (4.5, 8.0)] {
                g.line((x + dx, y + 5.5), (x + dx, y + 5.5 - h), 2.2, c);
            }
        }
        // A four-pointed star; the crescent is already used by Prayer.
        Page::Sky => {
            let star = |x: f32, y: f32, r: f32| {
                let p: Vec<_> = (0..8).map(|i| (i as f32 * std::f32::consts::FRAC_PI_4, if i % 2 == 0 { r } else { r * 0.3 })).map(|(a, r)| (x + a.sin() * r, y - a.cos() * r)).collect();
                g.poly(&p, c);
            };
            star(x - 1.5, y + 1.0, 5.5);
            star(x + 5.0, y - 4.5, 2.0);
        }
    }
}

fn pushpin(g: &Gfx, x: f32, y: f32, c: Rgb) {
    g.line((x - 3.5, y - 6.0), (x + 3.5, y - 6.0), 1.6, c);
    g.line((x - 2.2, y - 6.0), (x - 2.2, y - 0.5), 1.6, c);
    g.line((x + 2.2, y - 6.0), (x + 2.2, y - 0.5), 1.6, c);
    g.line((x - 5.0, y), (x + 5.0, y), 1.6, c);
    g.line((x, y), (x, y + 6.0), 1.6, c);
}

fn sliders(g: &Gfx, x: f32, y: f32, c: Rgb) {
    for (dy, knob) in [(-3.5, 2.5), (3.5, -2.5)] {
        g.line((x - 6.5, y + dy), (x + 6.5, y + dy), 1.5, c);
        g.dot(x + knob, y + dy, 2.6, c);
    }
}

/// The sun; `half`: its lower half is below the horizon.
fn sunny(g: &Gfx, x: f32, y: f32, half: bool, c: Rgb) {
    let n = if half { 5 } else { 8 };
    for i in 0..n {
        let a = if half { std::f32::consts::PI * (1.0 + i as f32 / 4.0) } else { std::f32::consts::TAU * i as f32 / 8.0 };
        g.line((x + a.cos() * 7.0, y + a.sin() * 7.0), (x + a.cos() * 9.5, y + a.sin() * 9.5), 1.6, c);
    }
    if half {
        let arc: Vec<_> = (0..=12).map(|i| std::f32::consts::PI * (1.0 + i as f32 / 12.0)).map(|a| (x + a.cos() * 4.2, y + a.sin() * 4.2)).collect();
        g.poly(&arc, c);
        g.line((x - 10.0, y + 3.0), (x + 10.0, y + 3.0), 1.6, c);
    } else {
        g.dot(x, y, 4.4, c);
    }
}

/// A crescent from two arcs.
pub fn moon(g: &Gfx, x: f32, y: f32, c: Rgb) {
    let mut p = Vec::new();
    for i in 0..=14 {
        let a = (50.0 + i as f32 * 260.0 / 14.0f32).to_radians();
        p.push((x + 5.5 * a.cos(), y + 5.5 * a.sin()));
    }
    let (ex, ey) = (x + 2.8, y);
    for i in 0..=10 {
        let a = (280.0 - i as f32 * 200.0 / 10.0f32).to_radians();
        p.push((ex + 4.3 * a.cos(), ey + 4.3 * a.sin()));
    }
    g.poly(&p, c);
}

pub fn note(g: &Gfx, x: f32, y: f32, k: f32, c: Rgb) {
    let w = 1.5 * k;
    g.line((x - 2.5 * k, y + 4.0 * k), (x - 2.5 * k, y - 4.5 * k), w, c);
    g.line((x + 5.0 * k, y + 2.5 * k), (x + 5.0 * k, y - 6.0 * k), w, c);
    g.line((x - 2.5 * k, y - 4.5 * k), (x + 5.0 * k, y - 6.0 * k), w * 1.4, c);
    g.dot(x - 4.2 * k, y + 4.2 * k, 2.3 * k, c);
    g.dot(x + 3.3 * k, y + 2.7 * k, 2.3 * k, c);
}

impl App {
    pub fn accent(&self) -> Rgb {
        let c = self.media.art.as_ref().map_or(EMBER, |a| a.accent);
        // The cover's colour is picked for a dark background; on white it is darkened.
        let k = if self.light && c != EMBER { 0.68 } else { 1.0 };
        (c.0 * k, c.1 * k, c.2 * k)
    }
    pub fn focus_color(&self) -> Rgb {
        if self.focus.on_break { SHORE } else { EMBER }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn waves_fit_and_differ() {
        let all = |t: &str| (0..75).map(|i| super::wave(t, i, 75)).collect::<Vec<_>>();
        assert!(["", "Perahu Kertas", "夜に駆ける"].iter().flat_map(|t| all(t)).all(|h| (0.05..=1.0).contains(&h)));
        assert_ne!(all("a"), all("b"));
    }
}
