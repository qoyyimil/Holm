//! The "Eyes" idle style: two eyes that glance at the cursor, with a mood that follows what is going on.

use crate::gfx::*;
use crate::logic::Spring;
use crate::store::Idle;
use crate::{now_local, App, RED};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    Normal,
    Sleepy,
    Asleep,
    Happy,
    Squint,
    Dance,
    Wide,
}

/// What makes the mood change.
#[derive(Clone, Copy, Default)]
struct Seen {
    low: bool,
    happy: bool,
    music: bool,
    timer: bool,
    away: bool,
    night: bool,
}

impl Seen {
    /// The more important one wins.
    fn mood(self) -> Mood {
        match self {
            Seen { low: true, .. } => Mood::Wide,
            Seen { happy: true, .. } => Mood::Happy,
            Seen { music: true, .. } => Mood::Dance,
            Seen { timer: true, .. } => Mood::Squint,
            Seen { away: true, .. } => Mood::Asleep,
            Seen { night: true, .. } => Mood::Sleepy,
            _ => Mood::Normal,
        }
    }
}

/// Length of one blink cycle and of the blink itself, ms.
const TURN: u64 = 5200;
const BLINK: u64 = 180;

/// (eyelid: 1 open, 0 closed; ms until it needs another look)
fn lid(ms: u64) -> (f32, u32) {
    // The moment of the blink is random per cycle, so it doesn't feel like clockwork.
    let at = 600 + ((ms / TURN + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) % 4200;
    match ms % TURN {
        x if x < at => (1.0, (at - x) as u32),
        x if x < at + BLINK => (((x - at) as f32 / BLINK as f32 * 2.0 - 1.0).abs(), 0),
        x => (1.0, (TURN - x) as u32),
    }
}

/// Eye offset for a cursor `dx`, `dy` away; the farther the cursor, the farther the glance.
fn gaze(dx: f32, dy: f32) -> (f32, f32) {
    let far = dx.hypot(dy) + 140.0;
    (dx / far * 9.0, dy / far * 4.5)
}

pub struct Eyes {
    x: Spring,
    y: Spring,
    last: Instant,
    lid: f32,
    /// Sway while music plays: (sideways, up).
    sway: (f32, f32),
    /// What was drawn last, rounded; the screen is only redrawn when this changes.
    drawn: [i32; 6],
    happy: Option<Instant>,
    /// The mouse and keyboard have gone untouched for a while.
    pub away: bool,
}

impl Eyes {
    pub fn new() -> Self {
        Self { x: Spring::new(0.0), y: Spring::new(0.0), last: Instant::now(), lid: 1.0, sway: (0.0, 0.0), drawn: [0; 6], happy: None, away: false }
    }
    /// Happy for a moment. Long enough to still be seen after the island closes.
    pub fn cheer(&mut self) {
        self.happy = Some(Instant::now() + Duration::from_secs(10));
    }
}

impl App {
    /// The eyes are visible in the closed island.
    fn eyes_on(&self) -> bool {
        self.data.idle == Idle::Eyes && !self.open && !self.covered && self.notice.is_none() && (self.music_on() || self.countdown().is_none())
    }

    fn mood(&self) -> Mood {
        #[cfg(feature = "demo")]
        if let Some(i) = std::env::var("HOLM_MOOD").ok().and_then(|v| v.parse::<usize>().ok()) {
            return [Mood::Normal, Mood::Sleepy, Mood::Asleep, Mood::Happy, Mood::Squint, Mood::Dance, Mood::Wide][i % 7];
        }
        let hour = now_local().wHour;
        Seen {
            low: self.battery.is_some_and(|(pct, charging)| pct <= 10 && !charging),
            happy: self.eyes.happy.is_some_and(|t| Instant::now() < t),
            music: self.music_on(),
            timer: self.focus.running(),
            away: self.eyes.away,
            night: !(5..22).contains(&hour),
        }
        .mood()
    }

    /// Move the eyes. Returns the ms until they need another look.
    pub fn look(&mut self, now: Instant) -> u32 {
        if !self.eyes_on() {
            return u32::MAX;
        }
        let mood = self.mood();
        let t = (now - self.start).as_millis() as u64;
        let mut next = 1000;
        if self.animate && mood != Mood::Asleep {
            let p = crate::cursor();
            let (at, _, _, scale, ox) = self.place();
            let mid = ((ox + self.w.x / 2.0) * scale, self.h.x / 2.0 * scale);
            let to = gaze((p.x - at.x) as f32 / scale - mid.0 / scale, (p.y - at.y) as f32 / scale - mid.1 / scale);
            let e = &mut self.eyes;
            let dt = (now - e.last).as_secs_f32().min(0.1);
            // Rounded, so a jittery cursor doesn't redraw endlessly.
            for (s, to) in [(&mut e.x, to.0), (&mut e.y, to.1)] {
                s.to = (to * 4.0).round() / 4.0;
                s.step(dt, 170.0, 1.0, 0.1);
            }
            let (open, wait) = lid(t);
            e.lid = open;
            let beat = t as f32 / 1000.0 * std::f32::consts::TAU;
            e.sway = if mood == Mood::Dance { ((beat * 0.5).sin() * 2.5, (beat * 1.1).sin() * 2.5) } else { (0.0, 0.0) };
            next = if e.x.moving() || e.y.moving() || wait == 0 { 33 } else if mood == Mood::Dance { 66 } else { wait.min(100) };
        } else {
            let e = &mut self.eyes;
            (e.x, e.y, e.lid, e.sway) = (Spring::new(0.0), Spring::new(0.0), 1.0, (0.0, 0.0));
        }
        let e = &mut self.eyes;
        e.last = now;
        let q = |v: f32| (v * 4.0).round() as i32;
        let face = [q(e.x.x), q(e.y.x), q(e.lid * 2.0), q(e.sway.0), q(e.sway.1), mood as i32];
        if std::mem::replace(&mut e.drawn, face) != face {
            self.dirty = true;
        }
        next
    }

    /// Two eyes around (`x`, `y`); `k` = their size.
    pub fn draw_eyes(&self, g: &Gfx, x: f32, y: f32, k: f32) {
        let mood = self.mood();
        let e = &self.eyes;
        let c = match mood {
            Mood::Dance => self.accent(),
            Mood::Squint => self.focus_color(),
            Mood::Wide => RED,
            _ => FOAM,
        };
        for side in [-8.5, 8.5] {
            let (x, y) = (x + (side + e.x.x + e.sway.0) * k, y + (e.y.x + e.sway.1) * k);
            let arc = |mid: f32, end: f32, width: f32| {
                g.line((x - 4.0 * k, y + end * k), (x, y + mid * k), width * k, c);
                g.line((x, y + mid * k), (x + 4.0 * k, y + end * k), width * k, c);
            };
            let (w, h) = match mood {
                Mood::Happy => {
                    arc(-3.0, 1.5, 2.8);
                    continue;
                }
                Mood::Asleep => {
                    arc(2.0, 0.0, 2.2);
                    continue;
                }
                Mood::Normal => (7.0, 12.5),
                Mood::Dance => (7.0, 11.0),
                Mood::Sleepy => (8.5, 5.0),
                Mood::Squint => (9.0, 4.5),
                Mood::Wide => (10.0, 15.0),
            };
            let (w, h) = (w * k, (h * e.lid).max(1.8) * k);
            g.fill(Rect::new(x - w / 2.0, y - h / 2.0, w, h), w.min(h) / 2.0, c, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_strongest_mood() {
        let s = Seen { night: true, ..Default::default() };
        assert_eq!((Seen::default().mood(), s.mood()), (Mood::Normal, Mood::Sleepy));
        assert_eq!(Seen { away: true, ..s }.mood(), Mood::Asleep);
        assert_eq!(Seen { away: true, music: true, ..s }.mood(), Mood::Dance);
        assert_eq!(Seen { happy: true, timer: true, ..s }.mood(), Mood::Happy);
        assert_eq!(Seen { low: true, happy: true, ..s }.mood(), Mood::Wide);
    }

    #[test]
    fn blinks_once_a_turn_and_looks_at_the_cursor() {
        for turn in 0..50 {
            let shut = (0..TURN).filter(|t| lid(turn * TURN + t).0 < 1.0).count() as u64;
            assert!((BLINK - 2..=BLINK).contains(&shut), "turn {turn}: {shut} ms");
        }
        // Sleeping until the next blink must not run past it.
        let (open, wait) = lid(0);
        assert!(open == 1.0 && lid(wait as u64 + 20).0 < 1.0);
        let (x, y) = gaze(-1500.0, 800.0);
        assert!(x < -6.0 && x > -9.0 && y > 1.5 && y < 4.5);
        assert_eq!(gaze(0.0, 0.0), (0.0, 0.0));
    }
}
