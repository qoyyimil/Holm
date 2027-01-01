//! Pure logic without Windows. Test: `rustc --test src/logic.rs && ./logic`

use std::time::{Duration, Instant};

pub fn mmss(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// Song position in seconds. `updated` and `now` are in 100 ns ticks.
pub fn position(pos: i64, updated: i64, now: i64, playing: bool, end: i64) -> f64 {
    let run = if playing && updated > 0 { (now - updated).max(0) } else { 0 };
    (pos.saturating_add(run)).clamp(0, end.max(0)) as f64 / 1e7
}

pub struct Spring {
    pub x: f32,
    v: f32,
    pub to: f32,
}

impl Spring {
    pub fn new(x: f32) -> Self {
        Self { x, v: 0.0, to: x }
    }
    pub fn moving(&self) -> bool {
        self.x != self.to
    }
    /// `eps`: the distance that counts as arrived.
    /// `k`: stiffness; the larger, the sooner it arrives.
    /// `calm`: 1 stops without bouncing, below that it overshoots slightly and comes back.
    pub fn step(&mut self, dt: f32, k: f32, calm: f32, eps: f32) {
        let damp = 2.0 * calm * k.sqrt();
        let n = (dt / 0.002).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as u32 {
            self.v += ((self.to - self.x) * k - self.v * damp) * h;
            self.x += self.v * h;
        }
        if (self.to - self.x).abs() < eps && self.v.abs() < eps * 20.0 {
            self.x = self.to;
            self.v = 0.0;
        }
    }
    pub fn snap(&mut self) {
        self.x = self.to;
        self.v = 0.0;
    }
}

const BREAK: Duration = Duration::from_secs(5 * 60);

pub struct Focus {
    pub minutes: u64,
    pub on_break: bool,
    pub done: u32,
    left: Duration,
    ends: Option<Instant>,
}

impl Focus {
    pub fn new() -> Self {
        Self { minutes: 25, on_break: false, done: 0, left: Duration::from_secs(25 * 60), ends: None }
    }
    pub fn total(&self) -> Duration {
        if self.on_break { BREAK } else { Duration::from_secs(self.minutes * 60) }
    }
    pub fn left(&self, now: Instant) -> Duration {
        self.ends.map_or(self.left, |e| e.saturating_duration_since(now))
    }
    /// Seconds left, rounded up so 25:00 shows for a full second.
    pub fn left_secs(&self, now: Instant) -> u64 {
        self.left(now).as_millis().div_ceil(1000) as u64
    }
    pub fn running(&self) -> bool {
        self.ends.is_some()
    }
    pub fn started(&self) -> bool {
        self.running() || self.left < self.total()
    }
    pub fn toggle(&mut self, now: Instant) {
        if self.running() {
            self.left = self.left(now);
            self.ends = None;
        } else {
            self.ends = Some(now + self.left);
        }
    }
    pub fn reset(&mut self) {
        self.on_break = false;
        self.ends = None;
        self.left = self.total();
    }
    pub fn adjust(&mut self, up: bool) {
        self.minutes = if up { (self.minutes + 5).min(120) } else { self.minutes.saturating_sub(5).max(5) };
        self.reset();
    }
    /// Some(true) when a focus session ends (the break starts at once), Some(false) when the break ends.
    pub fn tick(&mut self, now: Instant) -> Option<bool> {
        if !self.running() || !self.left(now).is_zero() {
            return None;
        }
        if self.on_break {
            self.reset();
            return Some(false);
        }
        self.done += 1;
        self.on_break = true;
        self.ends = Some(now + BREAK);
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_position() {
        let s = 10_000_000;
        assert_eq!(position(10 * s, 100 * s, 105 * s, true, 60 * s), 15.0);
        assert_eq!(position(10 * s, 100 * s, 105 * s, false, 60 * s), 10.0);
        assert_eq!(position(10 * s, 100 * s, 900 * s, true, 60 * s), 60.0);
        assert_eq!(position(10 * s, 0, 105 * s, true, 60 * s), 10.0);
        assert_eq!(position(10 * s, 100 * s, 50 * s, true, 0), 0.0);
        assert_eq!((mmss(65), mmss(3725)), ("1:05".into(), "1:02:05".into()));
    }

    #[test]
    fn focus_cycle() {
        let t = Instant::now();
        let min = Duration::from_secs(60);
        let mut f = Focus::new();
        f.toggle(t);
        assert_eq!(f.tick(t + min), None);
        f.toggle(t + min);
        assert_eq!(f.left_secs(t + min * 90), 24 * 60);
        f.toggle(t + min * 90);
        assert_eq!(f.tick(t + min * 114), Some(true));
        assert!(f.on_break && f.running() && f.done == 1);
        assert_eq!(f.tick(t + min * 119), Some(false));
        assert!(!f.running() && !f.started());
        for _ in 0..9 { f.adjust(false) }
        assert_eq!(f.minutes, 5);
    }

    #[test]
    fn spring_settles() {
        let mut s = Spring::new(36.0);
        s.to = 200.0;
        for _ in 0..18 { s.step(1.0 / 60.0, 1600.0, 1.0, 0.3) }
        assert!(!s.moving(), "must settle within 0.3 seconds");
        s.to = 740.0;
        let mut top = 0.0f32;
        for _ in 0..42 {
            s.step(1.0 / 60.0, 700.0, 0.75, 0.3);
            top = top.max(s.x);
        }
        assert!(top > 745.0 && top < 765.0, "the bounce is slight: {top}");
        assert!(!s.moving(), "must settle within 0.7 seconds");
    }
}
