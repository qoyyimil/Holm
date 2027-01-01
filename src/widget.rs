//! Desktop widget: clock, the sun climbing a mountain, prayer times, and brief info. Behind every window, and clicks pass through it.

use engine::{lang::{self, tr}, trf};
use crate::gfx::*;
use crate::store::Page;
use crate::{now_local, pages, popup, screen, sys, App};
use engine::prayer::Prayer;
use std::cell::RefCell;
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 456.0;
const H: f32 = 258.0;
/// Left margin and width of the mountain line.
const RIDGE: (f32, f32) = (30.0, 396.0);

struct Widget {
    hwnd: HWND,
    gfx: Gfx,
    /// What was drawn last.
    shown: Option<Look>,
    /// Raised above the desktop because of "Show desktop" (Win+D).
    raised: bool,
}

#[derive(PartialEq)]
struct Look {
    at: (i32, i32, i32, i32),
    /// Position in percent.
    place: (u8, u8),
    minute: i64,
    /// (name, time, part of the day 0..1, next)
    prayers: Vec<(&'static str, String, f32, bool)>,
    /// Sunrise and sunset, as parts of the day 0..1.
    sun: (f32, f32),
    chips: Vec<String>,
    left: String,
}

thread_local! {
    static WIDGET: RefCell<Option<Widget>> = const { RefCell::new(None) };
}

pub fn close() {
    if let Some(w) = WIDGET.take() {
        let _ = unsafe { DestroyWindow(w.hwnd) };
    }
}

/// Once per second: create, draw, or close according to the settings.
pub fn sync(a: &App, show: bool) {
    if !show {
        return close();
    }
    WIDGET.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = create().ok();
        }
        let Some(w) = slot else { return };
        w.keep_place();
        let look = look(a);
        if w.shown.as_ref() != Some(&look) && w.draw(&look).is_ok() {
            w.shown = Some(look);
        }
    });
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn create() -> Result<Widget> {
    unsafe {
        let gfx = Gfx::new()?;
        let hwnd = popup(w!("Holm.Desktop"), Some(wndproc), WS_EX_TRANSPARENT)?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut w = Widget { hwnd, gfx, shown: None, raised: false };
        w.order(None);
        Ok(w)
    }
}

fn look(a: &App) -> Look {
    let (m, _) = screen();
    let now = sys::unix();
    let s = &a.prayer;
    let mut chips = Vec::new();
    if let Some(w) = &a.weather {
        chips.push(format!("{}° {}", w.temp, w.text));
    }
    if let Some(Ok(_)) = &a.agenda {
        chips.push(a.next_event().map_or(tr("Tidak ada agenda", "No events").into(), |(title, when)| format!("{}  ·  {when}", title.chars().take(28).collect::<String>())));
    }
    if a.data.on(Page::Tasks) && !a.data.tasks.is_empty() {
        chips.push(trf!("{} dari {} tugas", "{} of {} tasks", a.data.tasks.iter().filter(|t| t.done).count(), a.data.tasks.len()));
    }
    let on = a.data.on(Page::Prayer);
    let today = s.today.filter(|_| on);
    let next = s.next.filter(|_| on);
    let offset = sys::utc_offset();
    let part = |at: i64| (at + offset).rem_euclid(86_400) as f32 / 86_400.0;
    Look {
        at: (m.left, m.top, m.right, m.bottom),
        place: (a.data.widget_x, a.data.widget_y),
        minute: now.div_euclid(60),
        prayers: today.map_or(Vec::new(), |t| Prayer::ALL.map(|p| (p.name(), s.hhmm(t.prayer(p)), part(t.prayer(p)), next.is_some_and(|n| n.prayer.name() == p.name()))).into()),
        sun: s.sky.as_ref().map_or((0.25, 0.75), |k| (part(k.rise), part(k.set))),
        chips,
        left: next.map_or(String::new(), |n| trf!("{} menuju {}", "{} until {}", pages::span(n.at - now), n.prayer.name())),
    }
}

/// The mountain's height at part `d` of the day, 0..1. Its main peak is at midday.
fn ridge(d: f32) -> f32 {
    [(0.33, 26.0, 0.075), (0.5, 52.0, 0.095), (0.665, 33.0, 0.06), (0.8, 14.0, 0.05)].iter().map(|(c, h, w)| h * (-((d - c) / w).powi(2)).exp()).sum()
}

impl Widget {
    /// Right above `desktop`, or behind every window. Not HWND_TOPMOST: the widget would show through apps being opened.
    fn order(&mut self, desktop: Option<HWND>) {
        self.raised = desktop.is_some();
        unsafe {
            let after = desktop.map_or(HWND_BOTTOM, |d| GetWindow(d, GW_HWNDPREV).unwrap_or(HWND_TOP));
            let _ = SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Win+D raises the desktop above all normal windows, this widget included.
    fn keep_place(&mut self) {
        unsafe {
            let front = GetForegroundWindow();
            let mut name = [0u16; 32];
            let n = GetClassNameW(front, &mut name) as usize;
            let desktop = ["WorkerW", "Progman"].contains(&String::from_utf16_lossy(&name[..n]).as_str());
            if self.raised && !desktop {
                self.order(None);
            } else if !self.raised && desktop {
                let mut above = GetWindow(self.hwnd, GW_HWNDPREV);
                while let Ok(h) = above {
                    if h == front {
                        return self.order(Some(front));
                    }
                    above = GetWindow(h, GW_HWNDPREV);
                }
            }
        }
    }

    fn draw(&mut self, l: &Look) -> Result<()> {
        let scale = screen().1;
        let (pw, ph) = ((W * scale) as i32, (H * scale) as i32);
        let (left, top, right, bottom) = l.at;
        let at = POINT { x: left + (right - left - pw) * l.place.0 as i32 / 100, y: top + (bottom - top - ph) * l.place.1 as i32 / 100 };
        let t = now_local();
        self.gfx.sunset = true;
        self.gfx.frame(Target::Layer(self.hwnd, at), pw, ph, scale, |g| {
            let r = Rect::new(8.0, 4.0, W - 16.0, if l.prayers.is_empty() { 158.0 } else { 206.0 });
            g.fill(r, 34.0, INK, 0.76);
            g.stroke(r, 34.0, 1.0, FOAM, 0.16);
            let (x, w) = RIDGE;
            g.text(&pages::clock(&t), Rect::new(x, r.y + 10.0, 180.0, 62.0), 46.0, true, Align::Left, FOAM);
            let date = lang::date(t.wDayOfWeek, t.wDay, t.wMonth);
            let dy = if l.left.is_empty() { 30.0 } else { 20.0 };
            g.text(&date, Rect::new(x + w - 220.0, r.y + dy, 220.0, 20.0), 14.0, true, Align::Right, FOAM);
            g.text(&l.left, Rect::new(x + w - 220.0, r.y + 41.0, 220.0, 20.0), 13.0, false, Align::Right, SHORE);

            // The whole day from left to right; what has passed is orange.
            let base = r.y + 144.0;
            let now = (t.wHour as f32 * 60.0 + t.wMinute as f32) / 1440.0;
            let on = |d: f32| (x + w * d, base - 6.0 - ridge(d));
            let line: Vec<_> = (0..=132).map(|i| on(i as f32 / 132.0)).collect();
            let mut hill = line.clone();
            hill.extend([(x + w, base), (x, base)]);
            if let Some(hill) = g.shape(&hill) {
                g.wash(&hill, FOAM, 0.09);
                // The orange fades toward the mountain's foot.
                for k in 0..20 {
                    g.clip(Rect::new(x, base - 64.0, w * now, 64.0 - k as f32 * 3.0));
                    g.wash(&hill, EMBER, 0.04);
                    g.unclip();
                }
            }
            for (from, to, c, thick) in [(now, 1.0, (0.50, 0.50, 0.52), 2.0), (0.0, now, EMBER, 2.5)] {
                g.clip(Rect::new(x + w * from - 1.0, base - 70.0, w * (to - from) + 2.0, 74.0));
                for p in line.windows(2) {
                    g.line(p[0], p[1], thick, c);
                }
                g.unclip();
            }
            for (_, _, d, next) in &l.prayers {
                let (px, py) = on(*d);
                g.dot(px, py, 3.5, if *next { EMBER } else { FOAM });
            }
            let (sx, sy) = on(now);
            let sy = sy - 9.0;
            if (l.sun.0..l.sun.1).contains(&now) {
                g.fill(Rect::new(sx - 13.0, sy - 13.0, 26.0, 26.0), 13.0, EMBER, 0.3);
                g.dot(sx, sy, 8.0, (1.0, 0.95, 0.86));
            } else {
                pages::moon(g, sx, sy, (0.86, 0.89, 0.93));
            }

            for (i, (name, time, _, next)) in l.prayers.iter().enumerate() {
                let cell = w / 5.0;
                let p = Rect::new(x + cell * i as f32 + 2.0, r.y + 155.0, cell - 4.0, 40.0);
                if *next {
                    g.fill(p, 15.0, EMBER, 1.0);
                }
                let (a, b) = if *next { (INK, INK) } else { (g.dim, FOAM) };
                g.text(name, Rect { y: p.y + 3.0, h: 16.0, ..p }, 11.0, false, Align::Center, a);
                g.text(time, Rect { y: p.y + 18.0, h: 18.0, ..p }, 13.5, true, Align::Center, b);
            }
            let y = r.y + r.h + 10.0;
            // Info that doesn't fit the card's width is skipped.
            let mut room = r.w + 8.0;
            let mut chips = Vec::new();
            for c in &l.chips {
                let w = g.measure(c, 12.5, true) + 26.0;
                if w + 8.0 <= room {
                    room -= w + 8.0;
                    chips.push((c, w));
                }
            }
            let mut x = r.x + room / 2.0;
            for (chip, w) in chips {
                let c = Rect::new(x, y, w, 32.0);
                g.fill(c, 16.0, INK, 0.76);
                g.text(chip, c, 12.5, true, Align::Center, FOAM);
                x += w + 8.0;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ridge_peaks_at_noon_and_fits() {
        let all: Vec<f32> = (0..=100).map(|i| super::ridge(i as f32 / 100.0)).collect();
        assert!(all.iter().all(|h| (0.0..=58.0).contains(h)));
        let top = all.iter().copied().fold(0.0, f32::max);
        assert!((top - all[50]).abs() < 1.0 && all[0] < 1.0 && all[100] < 1.0);
    }
}
