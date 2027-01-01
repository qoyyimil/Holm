//! The Today page: date row, greeting, note, focus, camera mirror, and song.

use engine::lang::{self, tr};
use engine::datetime::{civil_from_days, days_from_civil};
use crate::gfx::*;
use crate::logic::*;
use crate::pages::{Hits, CARD, SIDE};
use crate::store::Page;
use crate::{camera, online, sys, Act, App, RED};
use std::time::Instant;
use windows::Win32::Foundation::SYSTEMTIME;

const TALL: f32 = 186.0;
/// Height of the date row.
const RIBBON: f32 = 68.0;
const STRIP: f32 = 48.0;
const GAP: f32 = 10.0;

impl App {
    fn strip_on(&self) -> bool {
        self.media.present && self.data.on(Page::Music)
    }

    pub fn today_height(&self) -> f32 {
        TALL + if self.strip_on() { GAP + STRIP } else { 0.0 }
    }

    /// (title, when) of the nearest event.
    pub fn next_event(&self) -> Option<(&str, String)> {
        let now = sys::unix();
        let e = self.agenda.as_ref()?.as_ref().ok()?.iter().find(|e| e.end > now || e.start > now)?;
        let title = if e.title.is_empty() { tr("Tanpa judul", "Untitled") } else { &e.title };
        Some((title, online::when(e, now, sys::utc_offset())))
    }

    /// Dates curve along the top; below them the greeting, note, focus, and mirror.
    pub fn draw_today(&self, g: &mut Gfx, x: f32, y: f32, t: &SYSTEMTIME, hits: &mut Hits) {
        let (l, w) = (x + SIDE, CARD - SIDE * 2.0);
        let low = y + RIBBON + 14.0;
        let high = TALL - RIBBON - 14.0;
        let day = |at: i64| (at + sys::utc_offset()).div_euclid(86_400);
        let busy: Vec<i64> = self.agenda.iter().flatten().flatten().flat_map(|e| day(e.start)..=day((e.end - 1).max(e.start))).collect();
        if self.camera.is_some() {
            let cam = Rect::new(l + w - camera::W as f32, y + (TALL - camera::H as f32) / 2.0, camera::W as f32, camera::H as f32);
            draw_days(g, Rect::new(l, y, w - cam.w - 14.0, RIBBON), t, &busy);
            self.draw_greeting(g, Rect::new(l + 4.0, low, w - cam.w - 22.0, high), t);
            self.draw_mirror(g, cam, hits);
        } else {
            draw_days(g, Rect::new(l, y, w, RIBBON), t, &busy);
            self.draw_greeting(g, Rect::new(l + 4.0, low, 286.0, high), t);
            self.draw_note(g, Rect::new(l + 300.0, low, 226.0, high), hits);
            let side = Rect::new(l + 536.0, low, w - 536.0, (high - GAP) / 2.0);
            if self.data.on(Page::Focus) {
                self.draw_timer(g, side, hits);
                self.draw_mirror_button(g, Rect { y: low + side.h + GAP, ..side }, hits);
            } else {
                self.draw_mirror_button(g, Rect { h: high, ..side }, hits);
            }
        }
        if self.strip_on() {
            self.draw_strip(g, Rect::new(l, y + TALL + GAP, w, STRIP), hits);
        }
    }

    fn draw_greeting(&self, g: &mut Gfx, r: Rect, t: &SYSTEMTIME) {
        let hello = match t.wHour {
            4..=10 => tr("Selamat pagi", "Good morning"),
            11..=14 => tr("Selamat siang", "Good afternoon"),
            15..=17 => tr("Selamat sore", "Good afternoon"),
            _ => tr("Selamat malam", "Good evening"),
        };
        g.text(hello, Rect::new(r.x, r.y - 2.0, r.w, 30.0), 22.0, true, Align::Left, FOAM);
        let mut y = r.y + 34.0;
        // An orange dot for what is still to come, like the dot in the logo.
        let mut row = |g: &mut Gfx, head: &str, tail: &str| {
            g.dot(r.x + 4.0, y + 10.0, 3.0, EMBER);
            let cut = g.measure(head, 13.0, true).min(r.w * 0.62) + 3.0;
            g.text(head, Rect::new(r.x + 16.0, y, cut, 20.0), 13.0, true, Align::Left, FOAM);
            g.text(tail, Rect::new(r.x + 24.0 + cut, y, r.w - 24.0 - cut, 20.0), 12.5, false, Align::Left, g.dim);
            y += 24.0;
        };
        if let Some(n) = self.prayer.next.filter(|_| self.data.on(Page::Prayer)) {
            row(g, &format!("{} {}", n.prayer.name(), self.prayer.hhmm(n.at)), &self.prayer.hijri);
        }
        if let Some(c) = &self.weather {
            row(g, &format!("{}°", c.temp), c.text);
        }
        match (&self.agenda, self.next_event()) {
            (_, Some((title, when))) => row(g, title, &when),
            (Some(Ok(_)), None) => row(g, tr("Agenda kosong", "No events"), tr("7 hari ke depan", "in the next 7 days")),
            (Some(Err(_)), None) if self.data.calendar.is_some() => row(g, tr("Kalender", "Calendar"), tr("gagal dibaca", "couldn't be read")),
            _ => {}
        }
    }

    fn draw_note(&self, g: &mut Gfx, r: Rect, hits: &mut Hits) {
        let typing = self.typing && self.on_note;
        g.fill(r, 18.0, FOAM, if typing { 0.13 } else if self.hover(r) { 0.1 } else { 0.07 });
        let inner = Rect::new(r.x + 14.0, r.y + 11.0, r.w - 26.0, r.h - 18.0);
        g.clip(inner);
        match (typing, self.data.note.as_str()) {
            (false, "") => g.para(tr("Tulis catatan…", "Write a note…"), inner, 12.5, false, g.dim),
            (false, s) => g.para(s, inner, 12.5, false, FOAM),
            (true, s) => g.para(&format!("{s}|"), inner, 12.5, false, FOAM),
        }
        g.unclip();
        hits.push((r, Act::NoteField));
    }

    fn draw_timer(&self, g: &mut Gfx, r: Rect, hits: &mut Hits) {
        let f = &self.focus;
        let part = f.left(Instant::now()).as_secs_f32() / f.total().as_secs_f32();
        g.tube(r, if f.started() { part } else { 0.0 }, self.focus_color(), 0.34);
        let mid = r.y + r.h / 2.0;
        self.play_dot(g, r.x + r.h / 2.0, mid, r.h / 2.0 - 6.0, f.running(), Act::FocusToggle, hits);
        g.text(&mmss(f.left_secs(Instant::now())), Rect::new(r.x + r.h + 4.0, r.y, 72.0, r.h), 20.0, true, Align::Left, FOAM);
        self.button(g, Rect::new(r.x + r.w - 62.0, mid - 13.0, 52.0, 26.0), "Reset", None, Act::FocusReset, hits);
    }

    fn draw_mirror_button(&self, g: &mut Gfx, r: Rect, hits: &mut Hits) {
        let hover = self.hover(r);
        g.fill(r, (r.h / 2.0).min(24.0), FOAM, if hover { 0.14 } else { 0.08 });
        hits.push((r, Act::Mirror));
        // A lens at the end of the pill.
        let (x, y) = (r.x + 24.0, r.y + r.h / 2.0);
        g.stroke(Rect::new(x - 13.0, y - 13.0, 26.0, 26.0), 13.0, 1.6, FOAM, 0.5);
        g.stroke(Rect::new(x - 7.5, y - 7.5, 15.0, 15.0), 7.5, 1.6, FOAM, 1.0);
        g.dot(x, y, 3.0, EMBER);
        let label = Rect::new(r.x + 48.0, r.y, r.w - 58.0, r.h);
        if self.camera_note.is_empty() {
            g.text(tr("Cermin", "Mirror"), label, 13.5, true, Align::Left, FOAM);
        } else {
            g.para(&self.camera_note, Rect { y: y - 16.0, h: 34.0, ..label }, 11.0, false, g.dim);
        }
    }

    fn draw_mirror(&self, g: &mut Gfx, r: Rect, hits: &mut Hits) {
        g.fill(r, 18.0, FOAM, 0.07);
        match &self.selfie {
            Some((id, f)) => g.image(Image { slot: Slot::Mirror, id: *id, w: f.w, h: f.h, px: &f.px }, r, 18.0),
            None => {
                g.text(tr("Nyalain kamera…", "Starting camera…"), r, 12.5, false, Align::Center, g.dim);
            }
        }
        let off = Rect::new(r.x + r.w - 34.0, r.y + 8.0, 26.0, 26.0);
        g.fill(off, 13.0, g.paper(), 0.7);
        self.cross(g, off, Act::Mirror, hits);
    }

    /// The song pill: its fill doubles as the seek bar, so clicking it jumps to that position.
    fn draw_strip(&self, g: &mut Gfx, r: Rect, hits: &mut Hits) {
        let m = &self.media;
        let bar = Rect { w: r.w - 140.0, ..r };
        let total = m.end as f64 / 1e7;
        let part = if m.end > 0 { (self.song_pos() / total).clamp(0.0, 1.0) as f32 } else { 0.0 };
        g.fill(r, r.h / 2.0, FOAM, 0.05);
        g.tube(bar, part, self.accent(), if self.hover(bar) { 0.42 } else { 0.3 });
        self.draw_art(g, Rect::new(r.x + 6.0, r.y + 6.0, 36.0, 36.0), 18.0);
        g.text(&m.title, Rect::new(r.x + 54.0, r.y + 6.0, 330.0, 19.0), 13.0, true, Align::Left, FOAM);
        let sub = if m.artist.is_empty() { &m.app } else { &m.artist };
        g.text(sub, Rect::new(r.x + 54.0, r.y + 24.0, 330.0, 17.0), 11.5, false, Align::Left, g.dim);
        if m.end > 0 {
            let time = format!("{} / {}", mmss(self.song_pos() as u64), mmss(total as u64));
            g.text(&time, Rect::new(bar.x + bar.w - 130.0, r.y, 112.0, r.h), 12.0, false, Align::Right, FOAM);
            if m.can_seek {
                hits.push((bar, Act::Seek(bar)));
            }
        }
        self.transport(g, r.x + r.w - 69.0, r.y + r.h / 2.0, 0.76, hits);
    }
}

/// Where day `i` from today sits on the arc: shift from the centre, drop from the peak, and its size.
fn on_arc(i: i64) -> (f32, f32, f32) {
    let a = i as f32 * 0.125 + i.signum() as f32 * 0.03;
    (a.sin() * 466.0, (1.0 - a.cos()) * 95.0, 1.0 - 0.045 * i.abs() as f32)
}

/// Dates lined up in an arc like the sun's path, today at the peak. `busy`: days (since 1970) that have events.
fn draw_days(g: &mut Gfx, r: Rect, t: &SYSTEMTIME, busy: &[i64]) {
    let (cx, cy, whole) = (r.x + r.w / 2.0, r.y + 27.0, g.alpha);
    let today = days_from_civil(t.wYear as i32, t.wMonth as u8, t.wDay as u8);
    for i in (-7..=7i64).filter(|i| *i != 0) {
        let (dx, dy, size) = on_arc(i);
        let (x, y, k) = (cx + dx, cy + dy, 19.0 * size);
        if dx.abs() + k > r.w / 2.0 {
            continue;
        }
        g.alpha = whole * (1.0 - 0.055 * i.abs() as f32);
        g.fill(Rect::new(x - k, y - k, k * 2.0, k * 2.0), k, FOAM, if i < 0 { 0.05 } else { 0.1 });
        let sunday = (t.wDayOfWeek as i64 + i).rem_euclid(7) == 0;
        let c = if sunday { RED } else if i < 0 { g.dim } else { FOAM };
        let day = civil_from_days(today + i).2.to_string();
        g.text(&day, Rect::new(x - k, y - 11.0, k * 2.0, 22.0), 15.5 * size, true, Align::Center, c);
        if busy.contains(&(today + i)) {
            g.dot(x + k * 0.72, y - k * 0.72, 3.0, EMBER);
        }
    }
    g.alpha = whole;
    g.hot(Rect::new(cx - 27.0, cy - 27.0, 54.0, 54.0), 27.0);
    let name: String = lang::day_name(t.wDayOfWeek as usize).chars().take(3).collect();
    g.text(&name, Rect::new(cx - 27.0, cy - 19.0, 54.0, 15.0), 11.0, false, Align::Center, INK);
    g.text(&t.wDay.to_string(), Rect::new(cx - 27.0, cy - 7.0, 54.0, 28.0), 22.0, true, Align::Center, INK);
}

#[cfg(test)]
mod tests {
    #[test]
    fn arc_days_never_touch() {
        for i in -7..7i64 {
            let ((ax, ay, a), (bx, by, b)) = (super::on_arc(i), super::on_arc(i + 1));
            let radius = |i: i64, s: f32| if i == 0 { 27.0 } else { 19.0 * s };
            assert!((bx - ax).hypot(by - ay) > radius(i, a) + radius(i + 1, b), "{i}");
        }
    }
}
