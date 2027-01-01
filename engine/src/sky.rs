//! The sun and moon for one day at one place.

use crate::hijri::astro::{day_to_jd, moon, next_full_moon, sun, sun_crossing, SUNSET_ALT, UNIX_EPOCH_JD};

/// Golden hour: the sun between these two altitudes, degrees.
const GOLDEN: (f64, f64) = (-4.0, 6.0);

/// All times in UTC seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    pub rise: i64,
    pub set: i64,
    /// Morning and evening: (start, end).
    pub golden: [(i64, i64); 2],
    /// The next full moon, counted from the start of today.
    pub full: i64,
}

fn jd(utc: i64) -> f64 {
    UNIX_EPOCH_JD + utc as f64 / 86_400.0
}

impl Sky {
    /// `day`: the local date since 1970; `midnight`: the start of that date. None near the poles, when the sun doesn't rise or set.
    pub fn new(day: i64, midnight: i64, lat: f64, lng: f64) -> Option<Sky> {
        let at = |alt, rising| sun_crossing(day_to_jd(day), lat, lng, alt, rising).map(crate::hijri::astro::jd_to_unix);
        let (rise, set) = (at(SUNSET_ALT, true)?, at(SUNSET_ALT, false)?);
        let golden = [(at(GOLDEN.0, true)?, at(GOLDEN.1, true)?), (at(GOLDEN.1, false)?, at(GOLDEN.0, false)?)];
        Some(Sky { rise, set, golden, full: crate::hijri::astro::jd_to_unix(next_full_moon(jd(midnight))) })
    }
}

/// The moon's age as an angle from the sun: 0 new, 90 half, 180 full.
pub fn moon_phase(utc: i64) -> f64 {
    (moon(jd(utc)).lon - sun(jd(utc)).lon).rem_euclid(360.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime::days_from_civil;

    const JAKARTA: (f64, f64) = (-6.2, 106.8);

    fn jakarta(y: i32, m: u8, d: u8) -> Sky {
        let day = days_from_civil(y, m, d);
        Sky::new(day, day * 86_400 - 7 * 3600, JAKARTA.0, JAKARTA.1).unwrap()
    }

    fn utc(y: i32, m: u8, d: u8, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600 + min * 60
    }

    #[test]
    fn a_day_in_jakarta() {
        let s = jakarta(2026, 12, 31);
        // Sunrise is around 05:41 and sunset around 18:11 in Jakarta.
        assert!((s.rise - utc(2026, 12, 30, 22, 41)).abs() < 240 && (s.set - utc(2026, 12, 31, 11, 11)).abs() < 240, "{s:?}");
        let [(a, b), (c, d)] = s.golden;
        assert!(a < s.rise && s.rise < b && b < c && c < s.set && s.set < d);
        assert!(Sky::new(days_from_civil(2026, 12, 31), 0, 80.0, 20.0).is_none());
    }

    #[test]
    fn finds_the_full_moon() {
        // Total lunar eclipse of 3 March 2026, full moon 11:38 UTC.
        let full = utc(2026, 3, 3, 11, 38);
        assert!((jakarta(2026, 2, 20).full - full).abs() < 300);
        assert!((jakarta(2026, 3, 3).full - full).abs() < 300);
        assert!(jakarta(2026, 3, 4).full > full + 28 * 86_400);
        assert!((moon_phase(full) - 180.0).abs() < 0.1);
        assert!(moon_phase(utc(2026, 2, 20, 0, 0)) < 90.0);
    }
}
