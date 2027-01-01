//! Sky tab: moon phase, sun, and golden hour.

use crate::gfx::*;
use crate::{now_local, pages, sys, App};
use crate::pages::{Hits, CARD, SIDE};
use engine::{lang::{self, tr}, sky, trf};

/// The phase's name from the moon's angle to the sun.
fn phase(a: f64) -> &'static str {
    // A main phase is taken to last about half a day before and after.
    let near = |x: f64| (a - x).abs() < 7.0;
    match a {
        _ if near(0.0) || near(360.0) => tr("Bulan baru", "New moon"),
        _ if near(90.0) => tr("Kuartal pertama", "First quarter"),
        _ if near(180.0) => tr("Purnama", "Full moon"),
        _ if near(270.0) => tr("Kuartal akhir", "Last quarter"),
        a if a < 90.0 => tr("Sabit muda", "Waxing crescent"),
        a if a < 180.0 => tr("Cembung awal", "Waxing gibbous"),
        a if a < 270.0 => tr("Cembung akhir", "Waning gibbous"),
        _ => tr("Sabit tua", "Waning crescent"),
    }
}

/// The lit part of the moon, 0..1.
fn lit(a: f64) -> f64 {
    (1.0 - a.to_radians().cos()) / 2.0
}

/// The moon's disc; south of the equator the lit side is flipped.
fn disc(g: &Gfx, x: f32, y: f32, r: f32, a: f64, south: bool) {
    g.fill(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r, FOAM, 0.12);
    if lit(a) < 0.005 {
        return;
    }
    let side = if (a < 180.0) != south { 1.0 } else { -1.0 };
    let bulge = a.to_radians().cos() as f32;
    let edge = |i: i32| (i as f32 / 24.0 * std::f32::consts::PI).sin_cos();
    let outer = (0..=24).map(edge).map(|(s, c)| (x + side * s * r, y - c * r));
    let inner = (0..=24).rev().map(edge).map(|(s, c)| (x + side * s * r * bulge, y - c * r));
    g.poly(&outer.chain(inner).collect::<Vec<_>>(), if g.light { EMBER } else { (0.98, 0.93, 0.84) });
}

impl App {
    pub fn draw_sky(&self, g: &mut Gfx, x: f32, y: f32, hits: &mut Hits) {
        let s = &self.prayer;
        let (Some(sky), Some(place)) = (&s.sky, &s.place) else { return self.no_place(g, x, y, hits) };
        let now = sys::unix();
        let (l, w) = (x + SIDE, CARD - SIDE * 2.0);

        // Tonight's moon, then the next six nights.
        let a = sky::moon_phase(now);
        let south = place.lat < 0.0;
        disc(g, l + 36.0, y + 36.0, 32.0, a, south);
        g.text(phase(a), Rect::new(l + 84.0, y + 8.0, 200.0, 28.0), 20.0, true, Align::Left, FOAM);
        let full = match s.days_until(sky.full, now) {
            i64::MIN..=0 => tr("Purnama hari ini", "Full moon today").to_string(),
            1 => tr("Purnama besok", "Full moon tomorrow").into(),
            n => trf!("Purnama {n} hari lagi", "Full moon in {n} days"),
        };
        let line = format!("{}  ·  {full}", trf!("{:.0}% terang", "{:.0}% lit", lit(a) * 100.0));
        g.text(&line, Rect::new(l + 84.0, y + 37.0, 270.0, 20.0), 12.5, false, Align::Left, g.dim);
        let today = now_local().wDayOfWeek as i64;
        for n in 1..=6 {
            let mx = l + w - 24.0 - (6 - n) as f32 * 50.0;
            disc(g, mx, y + 24.0, 14.0, sky::moon_phase(now + n * 86_400), south);
            let day: String = lang::day_name(((today + n) % 7) as usize).chars().take(3).collect();
            g.text(&day, Rect::new(mx - 25.0, y + 46.0, 50.0, 18.0), 11.5, false, Align::Center, g.dim);
        }

        // A pill from before dawn to after dusk; the orange parts are golden hour.
        let [morning, evening] = sky.golden;
        let r = Rect::new(l, y + 82.0, w, 34.0);
        let (from, to) = (sky.rise - 5400, sky.set + 5400);
        let at = |t: i64| r.x + r.w * ((t - from) as f32 / (to - from) as f32).clamp(0.0, 1.0);
        g.fill(r, 17.0, FOAM, 0.08);
        g.fill(Rect::new(at(sky.rise), r.y, at(sky.set) - at(sky.rise), r.h), 0.0, SHORE, 0.16);
        for h in [morning, evening] {
            let gold = Rect::new(at(h.0), r.y, at(h.1) - at(h.0), r.h);
            g.hot(gold, 9.0);
        }
        let live = [morning, evening].into_iter().find(|h| now < h.1);
        let (head, c) = match live {
            Some(h) if now >= h.0 => (tr("Golden hour sekarang!", "Golden hour right now!").to_string(), EMBER),
            Some(h) => (trf!("Golden hour {} lagi", "Golden hour in {}", pages::span(h.0 - now)), FOAM),
            None => (tr("Golden hour udah lewat", "Golden hour is done for today").into(), g.dim),
        };
        // The text sits in the half not taken by the current-time marker.
        let shown = (from..=to).contains(&now);
        let half = Rect { x: if at(now) < r.x + r.w / 2.0 { r.x + r.w / 2.0 } else { r.x + 90.0 }, w: r.w / 2.0 - 90.0, ..r };
        g.text(&head, if shown { half } else { r }, 13.5, true, Align::Center, c);
        if shown {
            let px = at(now).clamp(r.x + 12.0, r.x + r.w - 12.0);
            g.fill(Rect::new(px - 11.0, r.y + 6.0, 22.0, 22.0), 11.0, g.paper(), 1.0);
            g.dot(px, r.y + 17.0, 7.5, FOAM);
        }
        // Golden hour times right below their orange part.
        let row = Rect::new(l + 4.0, y + 122.0, w - 8.0, 20.0);
        for h in [morning, evening] {
            let mid = ((at(h.0) + at(h.1)) / 2.0).clamp(l + 50.0, l + w - 50.0);
            let text = format!("{} - {}", s.hhmm(h.0), s.hhmm(h.1));
            g.text(&text, Rect { x: mid - 50.0, w: 100.0, ..row }, 12.0, true, Align::Center, FOAM);
        }
        let sun = format!("{}  ·  {}  ·  {}", trf!("Terbit {}", "Sunrise {}", s.hhmm(sky.rise)), place.label, trf!("Terbenam {}", "Sunset {}", s.hhmm(sky.set)));
        g.text(&sun, Rect { x: l + 150.0, w: w - 300.0, ..row }, 12.0, false, Align::Center, g.dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_phase() {
        let all = [2.0, 45.0, 90.0, 135.0, 178.0, 225.0, 272.0, 300.0, 358.0].map(phase);
        assert_eq!(all[0], all[8]);
        assert_eq!(all[..8].iter().collect::<std::collections::HashSet<_>>().len(), 8);
        assert!(lit(0.0) < 1e-9 && (lit(90.0) - 0.5).abs() < 1e-9 && lit(180.0) > 0.999);
    }
}
