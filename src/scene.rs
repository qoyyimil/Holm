//! A lake at the foot of the mountains, lit by the sun's position. Pure maths, no Windows.
use engine::datetime::{civil_from_days, days_from_civil};
use std::f64::consts::{PI, TAU};

pub type Px = [f32; 3];

#[derive(Clone, Copy)]
pub struct Sun {
    /// Height above the horizon, degrees.
    pub alt: f32,
    /// Day: 0 at sunrise, 1 at sunset. Night: 0 at sunset, 1 at sunrise.
    pub part: f32,
    pub pm: bool,
}

pub fn sun(utc: i64, lat: f64, lng: f64) -> Sun {
    let day = utc.div_euclid(86_400);
    let doy = day - days_from_civil(civil_from_days(day).0, 1, 1);
    let b = TAU * (doy - 80) as f64 / 365.0;
    let decl = 23.44f64.to_radians() * b.sin();
    let equation = 9.87 * (2.0 * b).sin() - 7.53 * b.cos() - 1.5 * b.sin();
    let hours = utc.rem_euclid(86_400) as f64 / 3600.0 + lng / 15.0 + equation / 60.0;
    let ha = ((hours - 12.0) / 24.0 * TAU + PI).rem_euclid(TAU) - PI;
    let lat = lat.to_radians();
    let alt = (lat.sin() * decl.sin() + lat.cos() * decl.cos() * ha.cos()).asin().to_degrees();
    let half = (-lat.tan() * decl.tan()).clamp(-1.0, 1.0).acos().clamp(0.01, PI - 0.01);
    let part = if ha.abs() <= half { (ha + half) / (2.0 * half) } else { (ha - half).rem_euclid(TAU) / (TAU - 2.0 * half) };
    Sun { alt: alt as f32, part: part as f32, pm: ha > 0.0 }
}

impl Sun {
    /// Late afternoon until the sky is dark, from about an hour and a half before sunset.
    pub fn is_dusk(&self) -> bool {
        self.pm && (-14.0..20.0).contains(&self.alt)
    }
}

/// (sun height, top, middle, near the horizon)
type Key = (f32, Px, Px, Px);
const NIGHT: Key = (-16.0, [5.0, 11.0, 24.0], [10.0, 23.0, 42.0], [27.0, 48.0, 66.0]);
const NOON: Key = (38.0, [58.0, 134.0, 178.0], [130.0, 188.0, 208.0], [226.0, 236.0, 222.0]);
const MORNING: [Key; 5] = [
    NIGHT,
    (-6.0, [24.0, 46.0, 78.0], [92.0, 112.0, 136.0], [222.0, 178.0, 158.0]),
    (1.0, [84.0, 128.0, 152.0], [178.0, 190.0, 184.0], [252.0, 220.0, 172.0]),
    (12.0, [82.0, 150.0, 178.0], [164.0, 204.0, 206.0], [246.0, 236.0, 204.0]),
    NOON,
];
const EVENING: [Key; 5] = [
    NIGHT,
    (-6.0, [18.0, 40.0, 68.0], [82.0, 82.0, 114.0], [232.0, 134.0, 118.0]),
    (1.0, [44.0, 90.0, 118.0], [178.0, 148.0, 154.0], [255.0, 188.0, 146.0]),
    (12.0, [70.0, 124.0, 150.0], [176.0, 178.0, 168.0], [252.0, 214.0, 156.0]),
    NOON,
];

fn mix(a: Px, b: Px, t: f32) -> Px {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn colors(s: &Sun) -> (Px, Px, Px) {
    let keys = if s.pm { &EVENING } else { &MORNING };
    let i = keys[1..4].iter().filter(|k| k.0 <= s.alt).count();
    let (a, b) = (&keys[i], &keys[i + 1]);
    let t = (s.alt - a.0) / (b.0 - a.0);
    (mix(a.1, b.1, t), mix(a.2, b.2, t), mix(a.3, b.3, t))
}

fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    ((h ^ h >> 15) >> 8) as f32 / 16_777_216.0
}

fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (ix as i32, iy as i32);
    let top = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * u;
    let low = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * u;
    top + (low - top) * v
}

fn fbm(x: f32, y: f32) -> f32 {
    noise(x, y) * 0.53 + noise(x * 2.1 + 7.0, y * 2.1) * 0.27 + noise(x * 4.3, y * 4.3 + 3.0) * 0.13 + noise(x * 8.7, y * 8.7) * 0.07
}

/// A row of conifer tips.
fn pines(x: f32, gap: f32, high: f32, seed: i32) -> f32 {
    let c = (x / gap).floor() as i32;
    (c - 1..=c + 1).map(|i| {
        let mid = (i as f32 + 0.2 + 0.6 * hash(i, seed)) * gap;
        let h = high * (0.55 + 0.45 * hash(i, seed + 1));
        h * (1.0 - (x - mid).abs() / (gap * 0.75)).max(0.0)
    }).fold(0.0, f32::max)
}

/// A blunt-peaked mountain. (centre, height, half width) as parts of the screen width.
fn peaks(u: f32, x: f32, seed: f32, all: &[(f32, f32, f32)]) -> f32 {
    let lean = u + 0.05 * (noise(x * 3.2, seed) - 0.5);
    let high = all.iter().map(|&(c, h, w)| {
        let d = (1.0 - (lean - c).abs() / w).clamp(0.0, 1.0);
        // Between a straight slope and a dome: a blunt peak with a foot that levels out.
        h * (0.5 * d + 0.5 * smooth(0.0, 1.0, d))
    }).fold(0.0, f32::max);
    high * (0.80 + 0.24 * noise(x * 6.0, seed + 4.0) + 0.17 * noise(x * 14.0, seed + 6.0) + 0.05 * noise(x * 37.0, seed + 8.0))
}

/// The lake's waterline, in units of the picture's height.
const LINE: f32 = 0.62;
/// How faded each ridge layer is, farthest first.
const HAZE: [f32; 7] = [0.86, 0.70, 0.52, 0.27, 0.40, 0.24, 0.06];

struct Scene {
    wide: f32,
    sun: Sun,
    top: Px,
    mid: Px,
    low: Px,
    /// Colour of the light that falls on the ground, 0..1.
    light: Px,
    /// 0 day, 1 night.
    dark: f32,
    /// Ridge height per column, farthest first.
    hills: Vec<[f32; 7]>,
}

impl Scene {
    fn new(w: u32, h: u32, sun: Sun) -> Self {
        let wide = w as f32 / h as f32;
        let (top, mid, low) = colors(&sun);
        let hills = (0..w).map(|i| {
            let x = i as f32 / h as f32;
            let u = x / wide;
            // The gap where the sun sets.
            let gap = 1.0 - 0.75 * (-((u - 0.69) / 0.07).powi(2)).exp();
            // On a portrait screen the mountains get lower too, so the peaks don't turn sharp.
            let tall = (wide / 1.4).min(1.0);
            [
                (0.16 + 0.13 * noise(x * 2.0 + 1.0, 21.0) + 0.012 * fbm(x * 9.0, 22.0)) * gap * tall,
                peaks(u, x, 31.0, &[(0.08, 0.29, 0.20), (0.27, 0.34, 0.18), (0.55, 0.32, 0.15), (0.93, 0.36, 0.21)]) * tall,
                peaks(u, x, 41.0, &[(0.17, 0.25, 0.17), (0.53, 0.225, 0.14), (0.83, 0.20, 0.13)]) * tall,
                peaks(u, x, 51.0, &[(0.0, 0.24, 0.17), (0.40, 0.355, 0.235), (1.02, 0.28, 0.19)]) * tall,
                0.035 + 0.075 * noise(x * 3.1 + 4.0, 61.0) * gap,
                0.02 + 0.13 * smooth(0.42, 0.0, u) + 0.12 * smooth(0.66, 1.0, u) + 0.03 * noise(x * 4.0, 7.0) + pines(x, 0.011, 0.016, 3),
                0.004 + 0.045 * smooth(0.3, 0.0, u) + 0.04 * smooth(0.74, 1.0, u) + pines(x, 0.017, 0.036, 9),
            ]
        }).collect();
        let light = mix(mid, low, 0.55).map(|v| v / 222.0);
        Self { wide, sun, top, mid, low, light, dark: smooth(-3.0, -15.0, sun.alt), hills }
    }

    fn lit(&self, c: Px) -> Px {
        [c[0] * self.light[0], c[1] * self.light[1], c[2] * self.light[2]]
    }

    fn sun_at(&self) -> (f32, f32) {
        // After sunset the light stays on the side where the sun went down.
        let part = if self.sun.alt > -1.0 { self.sun.part } else { f32::from(self.sun.pm) };
        ((0.27 + 0.42 * part) * self.wide, LINE - 0.075 - self.sun.alt / 75.0 * (LINE - 0.13))
    }

    fn moon_at(&self) -> (f32, f32) {
        ((0.27 + 0.42 * self.sun.part) * self.wide, 0.13 + 0.12 * (self.sun.part * 2.0 - 1.0).powi(2))
    }

    /// Sky and mountains. `x`, `y` in units of the picture's height. `disc` 0 for the reflection: only the light, without the sun's and moon's discs.
    fn back(&self, x: f32, y: f32, disc: f32) -> Px {
        let up = (LINE - y).max(0.0);
        let far = up / LINE;
        let mut c = if far < 0.5 { mix(self.low, self.mid, smooth(0.04, 0.5, far)) } else { mix(self.mid, self.top, smooth(0.5, 1.0, far)) };
        if self.dark > 0.02 {
            let (cx, cy) = ((x * 120.0).floor(), (y * 120.0).floor());
            let h = hash(cx as i32, cy as i32);
            if h > 0.95 {
                let (sx, sy) = (cx + 0.2 + 0.6 * hash(cy as i32, cx as i32), cy + 0.5);
                let d = ((x * 120.0 - sx).powi(2) + (y * 120.0 - sy).powi(2)).sqrt();
                c = mix(c, [236.0, 244.0, 240.0], smooth(0.16, 0.02, d) * (h - 0.95) / 0.05 * self.dark * smooth(0.15, 0.5, far));
            }
            let (mx, my) = self.moon_at();
            let d = ((x - mx).powi(2) + (y - my).powi(2)).sqrt();
            c = mix(c, [132.0, 172.0, 186.0], (-d * 8.0).exp() * 0.4 * self.dark);
            c = mix(c, [240.0, 238.0, 220.0], smooth(0.0235, 0.0215, d) * self.dark * disc);
        }
        if self.sun.alt > -10.0 {
            let (sx, sy) = self.sun_at();
            let d = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt();
            let warm = mix([255.0, 186.0, 122.0], [255.0, 248.0, 226.0], self.sun.alt / 30.0);
            c = mix(c, warm, (-d * 3.6).exp() * 0.55 * smooth(-10.0, 2.0, self.sun.alt));
            c = mix(c, [255.0, 246.0, 222.0], smooth(0.034, 0.0315, d) * smooth(-3.0, 0.0, self.sun.alt) * disc);
        }
        let cloud = smooth(0.5, 0.8, fbm(x * 1.7 + y * 2.2, y * 8.0 - x * 0.9 + 30.0)) * smooth(0.2, 0.5, far) * (0.55 - 0.45 * self.dark);
        c = mix(c, mix(self.low, [255.0; 3], smooth(5.0, 25.0, self.sun.alt)), cloud);

        let hills = &self.hills[((x / self.wide * self.hills.len() as f32) as usize).min(self.hills.len() - 1)];
        // The side facing the sun is brighter; even at noon some shadow remains.
        let side = if self.sun.alt > -6.0 { ((self.sun.part - 0.5) * 8.0).clamp(-1.0, 1.0) } else { -0.6 };
        let side = if side.abs() < 0.35 { 0.35 } else { side };
        for (k, (&high, haze)) in hills.iter().zip(HAZE).enumerate() {
            if up < high {
                let kf = k as f32;
                let depth = high - up;
                let body = if k < 4 {
                    // Large soft planes, not rock texture.
                    let r = |x: f32| noise(x * 5.5 + kf * 5.0 + up * 2.0, up * 4.0 - depth * 3.0);
                    let fold = smooth(-0.35, 0.35, (r(x + 0.012) - r(x - 0.012)) * 6.0 * side) - 0.5;
                    let stone = mix([84.0, 96.0, 112.0], [92.0, 116.0, 100.0], smooth(0.18, 0.02, up)).map(|v| v * (1.0 + 0.42 * fold));
                    let edge = up - 0.235 + 0.07 * (noise(x * 17.0 + kf, 3.0) - 0.5) + 0.035 * (noise(x * 31.0, up * 14.0) - 0.5);
                    self.lit(mix(stone, [240.0, 243.0, 248.0].map(|v| v * (0.95 + 0.16 * fold)), smooth(-0.002, 0.008, edge)))
                } else {
                    let leaf = 0.7 + 0.6 * fbm(x * 70.0, y * 110.0 + kf * 9.0);
                    self.lit([40.0, 78.0, 58.0].map(|v| v * leaf))
                };
                // Mist settles at the foot of every mountain.
                let fog = haze + (1.0 - haze) * 0.6 * smooth(0.85, 0.0, up / high) * f32::from(k < 5);
                c = mix(c, mix(body, mix(self.low, self.mid, 0.3), fog), smooth(0.0, 0.002, depth));
            }
        }
        c
    }

    fn water(&self, x: f32, y: f32) -> Px {
        let deep = (y - LINE) / (1.0 - LINE);
        // Ripples get closer together with distance.
        let (across, along) = ((x - self.wide * 0.5) / (0.16 + deep), (1.0 + 14.0 * deep).ln());
        let wave = noise(across * 5.0 + 90.0, along * 34.0) - 0.5;
        let small = noise(across * 13.0 + 50.0, along * 71.0) - 0.5;
        let push = (wave + 0.4 * small) * 0.55;
        let mut c = self.back((x + push * (0.004 + 0.035 * deep)).clamp(0.0, self.wide), LINE - (y - LINE) * 1.08 - push * 0.02 * deep, 0.0);
        c = mix(c, self.lit([30.0, 92.0, 104.0]), 0.12 + 0.3 * deep);
        c = mix(c, self.low, smooth(0.18, 0.42, wave + 0.35 * small) * 0.12);
        // The sun's or moon's path of light.
        let (glow, tone, at) = if self.sun.alt > -6.0 {
            (smooth(-6.0, 1.0, self.sun.alt) * smooth(60.0, 8.0, self.sun.alt), [255.0, 226.0, 176.0], self.sun_at().0)
        } else {
            (self.dark * 0.45, [196.0, 214.0, 216.0], self.moon_at().0)
        };
        let near = (-((x - at) / (0.025 + 0.09 * deep)).powi(2)).exp();
        mix(c, tone, near * glow * (0.12 + 0.8 * smooth(0.08, 0.34, wave + 0.5 * small)))
    }

    /// The flowering meadow by the lake; `d` is the distance to its top edge.
    fn ground(&self, x: f32, y: f32, d: f32) -> Px {
        let blade = 0.55 + 0.9 * fbm(x * 130.0 + y * 30.0, y * 46.0);
        let tone = mix([84.0, 122.0, 62.0], [38.0, 55.0, 28.0], smooth(0.02, 0.2, d));
        let c = self.lit(tone.map(|v| v * blade));
        let (cx, cy) = ((x * 85.0).floor(), (y * 110.0).floor());
        if hash(cx as i32, cy as i32) < 0.9 {
            return c;
        }
        let q = ((x * 85.0 - cx - 0.5).powi(2) + (y * 110.0 - cy - 0.5).powi(2)).sqrt();
        let petal = if hash(cy as i32, cx as i32) > 0.5 { [250.0, 246.0, 236.0] } else { [255.0, 196.0, 120.0] };
        mix(c, self.lit(petal), smooth(0.24, 0.12, q) * smooth(0.005, 0.02, d))
    }

    /// The meadow's top edge.
    fn shore(&self, x: f32) -> f32 {
        let side = ((x / self.wide - 0.5) * 2.0).abs();
        0.955 - 0.115 * side.powf(2.2) + 0.012 * noise(x * 6.0, 2.0) + 0.004 * noise(x * 90.0, 3.0)
    }
}

/// Draws shapes over a finished picture. Coordinates are in units of the picture's height.
struct Brush<'a> {
    out: &'a mut [u8],
    w: i32,
    h: i32,
}

impl Brush<'_> {
    /// `cover` gives the distance into the shape (pixels) at point x, y.
    fn area(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), c: Px, cover: impl Fn(f32, f32) -> f32) {
        let k = self.h as f32;
        for j in ((y0 * k) as i32 - 1).max(0)..((y1 * k) as i32 + 2).min(self.h) {
            for i in ((x0 * k) as i32 - 1).max(0)..((x1 * k) as i32 + 2).min(self.w) {
                let a = cover((i as f32 + 0.5) / k, (j as f32 + 0.5) / k).clamp(0.0, 1.0);
                if a > 0.0 {
                    let p = ((j * self.w + i) * 4) as usize;
                    for (o, v) in self.out[p..p + 3].iter_mut().zip([c[2], c[1], c[0]]) {
                        *o = (*o as f32 + (v - *o as f32) * a + 0.5) as u8;
                    }
                }
            }
        }
    }

    /// A line that tapers from radius `ra` to `rb`.
    fn line(&mut self, a: (f32, f32), b: (f32, f32), ra: f32, rb: f32, c: Px) {
        let (dx, dy, r, k) = (b.0 - a.0, b.1 - a.1, ra.max(rb), self.h as f32);
        let len = (dx * dx + dy * dy).max(1e-9);
        self.area((a.0.min(b.0) - r, a.1.min(b.1) - r, a.0.max(b.0) + r, a.1.max(b.1) + r), c, |x, y| {
            let t = (((x - a.0) * dx + (y - a.1) * dy) / len).clamp(0.0, 1.0);
            let d = ((x - a.0 - dx * t).powi(2) + (y - a.1 - dy * t).powi(2)).sqrt();
            (ra + (rb - ra) * t - d) * k + 0.5
        });
    }

    /// A convex polygon, its points in clockwise order.
    fn shape(&mut self, p: &[(f32, f32)], c: Px) {
        let k = self.h as f32;
        let b = p.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, q| (b.0.min(q.0), b.1.min(q.1), b.2.max(q.0), b.3.max(q.1)));
        self.area(b, c, |x, y| {
            let sides = p.iter().zip(p.iter().cycle().skip(1));
            sides.map(|(a, b)| {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                (dx * (y - a.1) - dy * (x - a.0)) / (dx * dx + dy * dy).sqrt()
            }).fold(f32::MAX, f32::min) * k + 0.5
        });
    }

    fn glow(&mut self, (cx, cy): (f32, f32), r: f32, power: f32, c: Px) {
        self.area((cx - r, cy - r, cx + r, cy + r), c, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / r;
            power * (1.0 - d).max(0.0).powi(2)
        });
    }

    /// A conifer; `leaf` is the colour of its branches.
    fn pine(&mut self, root: (f32, f32), high: f32, seed: i32, trunk: Px, leaf: Px) {
        self.line(root, (root.0, root.1 - high * 0.95), high * 0.014, high * 0.003, trunk);
        let rows = 46;
        for i in (0..rows).rev() {
            let t = i as f32 / rows as f32;
            let y = root.1 - high * (1.0 - 0.9 * t);
            // Tiered branches: every few rows they widen, then narrow again.
            let tier = 0.72 + 0.28 * ((t * 11.0).fract());
            for side in [-1.0f32, 1.0] {
                for n in 0..3 {
                    let r = hash(i * 3 + n, seed + side as i32 * 7);
                    let long = high * (0.012 + 0.21 * t.powf(0.8)) * tier * (0.62 + 0.45 * r);
                    let tone = leaf.map(|v| v * (0.55 + 0.4 * r + 0.35 * (1.0 - t)));
                    let mid = (root.0 + side * long * 0.55, y + long * (0.16 + 0.1 * r));
                    self.line((root.0, y), mid, high * 0.009, high * 0.0065, tone);
                    self.line(mid, (root.0 + side * long, y + long * (0.42 + 0.12 * r)), high * 0.0065, high * 0.0012, tone);
                }
            }
        }
    }

    /// A wooden cabin across the lake.
    fn cabin(&mut self, (x, y): (f32, f32), k: f32, s: &Scene) {
        let at = |dx: f32, dy: f32| (x + dx * k, y + dy * k);
        let lamp = [255.0, 194.0, 110.0];
        self.glow(at(0.0, -0.3), k * 3.0, 0.5 * s.dark, lamp);
        self.glow(at(0.0, 0.9), k * 1.6, 0.3 * s.dark, lamp);
        self.shape(&[at(-0.7, -0.62), at(0.7, -0.62), at(0.7, 0.0), at(-0.7, 0.0)], s.lit([126.0, 84.0, 54.0]));
        self.shape(&[at(-0.55, -1.2), at(0.55, -1.2), at(0.92, -0.55), at(-0.92, -0.55)], s.lit([82.0, 54.0, 46.0]));
        for dx in [-0.45, 0.2] {
            self.shape(&[at(dx, -0.45), at(dx + 0.26, -0.45), at(dx + 0.26, -0.17), at(dx, -0.17)], mix(s.lit([56.0, 62.0, 66.0]), lamp, 0.95 * s.dark));
        }
    }
}

/// BGRX pixels from top to bottom.
pub fn render(w: u32, h: u32, sun: Sun) -> Vec<u8> {
    let fh = h as f32;
    let s = Scene::new(w, h, sun);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let shore: Vec<f32> = (0..w).map(|i| s.shore(i as f32 / fh)).collect();
    for j in 0..h {
        let y = j as f32 / fh;
        for i in 0..w {
            let x = i as f32 / fh;
            let d = y - shore[i as usize];
            let c = if y < LINE {
                s.back(x, y, 1.0)
            } else if d < 0.0 {
                s.water(x, y)
            } else {
                mix(s.water(x, y), s.ground(x, y, d), d * fh)
            };
            // Fine grain, so the gradient doesn't band after Windows compresses it.
            let grain = hash(i as i32 + 9000, j as i32) * 1.6 - 0.8;
            let c = c.map(|v| (v + grain + 0.5).clamp(0.0, 255.0));
            out.extend([c[2] as u8, c[1] as u8, c[0] as u8, 0]);
        }
    }
    let mut b = Brush { out: &mut out, w: w as i32, h: h as i32 };
    b.cabin((0.735 * s.wide, 0.622), 0.030, &s);
    // (position, base, height, brightness), farthest first.
    for (n, (u, y, high, k)) in [
        (0.225, 0.915, 0.30, 1.25), (0.80, 0.925, 0.28, 1.25), (0.17, 0.93, 0.42, 1.1), (0.865, 0.93, 0.44, 1.1),
        (0.02, 0.93, 0.66, 0.95), (0.105, 0.96, 0.60, 0.9), (0.975, 0.94, 0.62, 0.95), (0.915, 0.97, 0.70, 0.85),
        (0.055, 1.02, 0.88, 0.7), (1.0, 1.03, 0.92, 0.7),
    ].into_iter().enumerate() {
        b.pine((u * s.wide, y), high, n as i32 * 31 + 5, s.lit([70.0, 56.0, 44.0]), s.lit([46.0, 84.0, 58.0].map(|v| v * k)));
    }
    if s.dark > 0.02 {
        // Fireflies among the trees.
        for n in 0..34 {
            let side = hash(n, 500) * 0.34;
            let at = (if n % 2 == 0 { side } else { 1.0 - side } * s.wide, 0.66 + 0.33 * hash(n, 502));
            let power = s.dark * (0.35 + 0.65 * hash(n, 503));
            b.glow(at, 0.013, 0.5 * power, [206.0, 232.0, 112.0]);
            b.glow(at, 0.0032, 2.0 * power, [246.0, 255.0, 190.0]);
        }
    }
    out
}

/// A 32-bit BMP file from `render`'s pixels.
pub fn bmp(w: u32, h: u32, px: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(54 + px.len());
    out.extend(b"BM");
    for v in [54 + px.len() as u32, 0, 54, 40, w, (-(h as i32)) as u32, 1 | 32 << 16, 0, px.len() as u32, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(px);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 31 Dec 2026 in Jakarta, local time.
    fn at(hour: f64) -> Sun {
        sun(days_from_civil(2026, 12, 31) * 86_400 + ((hour - 7.0) * 3600.0) as i64, -6.2, 106.8)
    }

    #[test]
    fn follows_the_clock() {
        // Sunrise is around 05:40 and sunset around 18:11.
        assert!(at(5.4).alt < 0.0 && at(6.0).alt > 0.0 && at(17.9).alt > 0.0 && at(18.4).alt < 0.0);
        assert!(!at(7.0).pm && at(17.0).pm);
        assert_eq!([6.0, 12.0, 15.5, 17.0, 18.5, 20.0].map(|h| at(h).is_dusk()), [false, false, false, true, true, false]);
        let light = |hour| {
            let px = render(96, 60, at(hour));
            assert_eq!(px.len(), 96 * 60 * 4);
            px.iter().map(|v| *v as u64).sum::<u64>()
        };
        let (night, morning, noon, dusk) = (light(23.0), light(8.0), light(12.0), light(18.0));
        assert!(noon > dusk && morning > dusk && dusk > night, "{night} {morning} {noon} {dusk}");
        // Near the poles the sun may not rise or set; it must still draw.
        for lat in [-90.0, 90.0] {
            assert!(sun(0, lat, 0.0).part.is_finite());
            render(8, 8, sun(0, lat, 0.0));
        }
    }

    /// HOLM_SAMPLES=folder saves a sample of each time of day to look at.
    #[test]
    fn samples() {
        let Some(dir) = std::env::var_os("HOLM_SAMPLES") else { return };
        for hour in [5.3, 6.3, 9.0, 12.0, 16.5, 17.9, 18.4, 22.0] {
            let px = render(960, 600, at(hour));
            std::fs::write(std::path::Path::new(&dir).join(format!("sky-{hour:04.1}.bmp")), bmp(960, 600, &px)).unwrap();
        }
    }
}
