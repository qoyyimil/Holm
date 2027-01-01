//! Prayer times for the Prayer times add-on: the five daily prayers plus Imsak
//! and Sunrise for one place, the next and current prayer, and the qibla.
//!
//! Indonesian places use Kemenag RI's (Bimas Islam) rules, the engine Oyen
//! Umroh runs, checked here against Kemenag's published 2026 schedule for
//! all 517 of its locations:
//! - Fajr: sun 20° below the horizon; Isha: 18° below (21° and 19° in six
//!   Papua highland regencies, as Kemenag computes them).
//! - Asr: a shadow as long as the object plus its noon shadow (Syafi'i).
//! - Sunrise and Maghrib: the sun's centre at the place's `h0` (-1°, or -2° in
//!   highland places where Kemenag uses a lower horizon); Dhuhr: transit.
//! - Ihtiyat: round up to the whole minute, then add 2 minutes (Dhuhr 3);
//!   Sunrise drops the seconds, then takes 2 off. Imsak = Fajr - 10 minutes.
//!
//! With Muhammadiyah followed (`settings.prayer.follow`), Indonesian places
//! use Majelis Tarjih's rules instead ([`MUHAMMADIYAH`]): Fajr and Isha at
//! 18°, Sunrise and Maghrib at -1.07°, 1 minute added before rounding up
//! (Sunrise: rounded down, then 2 minutes off). They match
//! khgt.muhammadiyah.or.id's own times to the minute or within one.
//!
//! Makkah, Madinah and Jeddah use Umm al-Qura, the times the Haram follows:
//! Fajr at 18.5°, Isha 90 minutes after Maghrib (120 in Ramadan), nearest
//! minute.
//!
//! Every moment is UTC seconds since 1970 and falls on a whole minute. A
//! place's own date decides the day, through its clock, which keeps one offset
//! all year for every place in the list.

pub mod adhan;
mod names;

use crate::lang::tr;

use serde::Deserialize;

use crate::datetime::civil_from_days;
pub use adhan::qibla;
use adhan::{HighLatitudeRule, Params};

/// One place in the add-on's place list (`addons/sholat/places.json`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Place {
    /// Stable id; settings keep the chosen place by it.
    pub id: String,
    /// As Kemenag writes it: "Kota Bandung", "Kab. Bandung Barat".
    pub label: String,
    /// Province, or the country for places abroad.
    #[serde(default)]
    pub prov: String,
    pub lat: f64,
    pub lng: f64,
    /// IANA time zone; see [`utc_offset_min`].
    pub tz: String,
    /// Sun altitude for Sunrise and Maghrib (Kemenag places only).
    #[serde(default = "default_h0")]
    pub h0: f64,
    /// Degrees below the horizon for Fajr (Kemenag places only). Kemenag
    /// uses 21 in six Papua highland regencies.
    #[serde(default = "default_fajr_angle")]
    pub fajr_angle: f64,
    /// Degrees below the horizon for Isha (Kemenag places only; 19 in those six).
    #[serde(default = "default_isha_angle")]
    pub isha_angle: f64,
    #[serde(default)]
    pub method: Method,
}

fn default_h0() -> f64 {
    -1.0
}

fn default_fajr_angle() -> f64 {
    KEMENAG_FAJR_ANGLE
}

fn default_isha_angle() -> f64 {
    KEMENAG_ISHA_ANGLE
}

impl Place {
    /// What the engine needs, or `None` when the time zone isn't one we know.
    pub fn site(&self) -> Option<Site> {
        Some(Site {
            lat: self.lat,
            lng: self.lng,
            offset_min: utc_offset_min(&self.tz)?,
            h0: self.h0,
            fajr_angle: self.fajr_angle,
            isha_angle: self.isha_angle,
            method: self.method,
        })
    }

    /// What the engine needs when the person follows `follow`: Muhammadiyah's
    /// times replace Kemenag's for Indonesian places; elsewhere the place's
    /// own method stays.
    pub fn site_for(&self, follow: crate::settings::PrayerFollow) -> Option<Site> {
        let mut site = self.site()?;
        if follow == crate::settings::PrayerFollow::Muhammadiyah && site.method == Method::Kemenag {
            site.method = Method::Muhammadiyah;
        }
        Some(site)
    }
}

/// The add-on's place list file.
#[derive(Clone, Debug, Deserialize)]
pub struct PlaceList {
    pub places: Vec<Place>,
}

impl PlaceList {
    pub fn parse(json: &str) -> Result<PlaceList, String> {
        serde_json::from_str(json).map_err(|e| format!("place list: {e}"))
    }

    pub fn find(&self, id: &str) -> Option<&Place> {
        self.places.iter().find(|p| p.id == id)
    }

    /// The listed place nearest to a point, and how far it is (km).
    pub fn nearest(&self, lat: f64, lng: f64) -> Option<(&Place, f64)> {
        self.places.iter().map(|p| (p, distance_km(lat, lng, p.lat, p.lng))).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Places whose name holds what was typed, best first: the whole name
    /// (with or without "Kab." / "Kota"), a word of it starting with it, then
    /// anywhere in it. Case, accents and the dots of "Kab." don't matter. At
    /// most `limit`.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&Place> {
        let q = &names::fold(query);
        if q.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<(u8, String, &Place)> = self
            .places
            .iter()
            .filter_map(|p| {
                let name = names::fold(&p.label);
                // Sorted by the name without "Kab." / "Kota", so Bandung's kab and kota sit together.
                let bare = name.strip_prefix("kab ").or_else(|| name.strip_prefix("kota ")).unwrap_or(&name).to_string();
                let rank = [names::match_rank(&name, q), names::match_rank(&bare, q)].into_iter().flatten().min()?;
                Some((rank, bare, p))
            })
            .collect();
        hits.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.label.cmp(&b.2.label)));
        hits.into_iter().take(limit).map(|h| h.2).collect()
    }
}

/// Great-circle distance in km (haversine).
pub fn distance_km(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let r = |d: f64| d.to_radians();
    let a = (r(lat2 - lat1) / 2.0).sin().powi(2) + r(lat1).cos() * r(lat2).cos() * (r(lng2 - lng1) / 2.0).sin().powi(2);
    2.0 * 6371.0088 * a.sqrt().min(1.0).asin()
}

/// Farther than this from every listed place, a location picks none: the
/// times there would be minutes off.
pub const NEAREST_MAX_KM: f64 = 250.0;

/// How a place's times are worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// Kemenag RI (Bimas Islam), for Indonesia.
    #[default]
    Kemenag,
    /// Muhammadiyah's Majelis Tarjih, for Indonesian places when the
    /// Muhammadiyah choice is on (`settings.prayer.follow`).
    Muhammadiyah,
    /// Umm al-Qura, for Saudi Arabia.
    UmmAlQura,
}

/// UTC offset in minutes for the zones the place list uses. All of them keep
/// one offset all year.
pub fn utc_offset_min(tz: &str) -> Option<i32> {
    match tz {
        "Asia/Jakarta" | "Asia/Pontianak" => Some(7 * 60),
        "Asia/Makassar" => Some(8 * 60),
        "Asia/Jayapura" => Some(9 * 60),
        "Asia/Riyadh" => Some(3 * 60),
        _ => None,
    }
}

/// A place reduced to what the engine needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub lat: f64,
    pub lng: f64,
    /// Minutes east of UTC on the place's clock.
    pub offset_min: i32,
    pub h0: f64,
    pub fajr_angle: f64,
    pub isha_angle: f64,
    pub method: Method,
}

impl Site {
    /// The place's own date (days since 1970-01-01) at a UTC moment.
    pub fn local_day(&self, utc: i64) -> i64 {
        (utc + self.offset_min as i64 * 60).div_euclid(86_400)
    }

    /// "HH:MM" on the place's own clock.
    pub fn hhmm(&self, utc: i64) -> String {
        let m = (utc + self.offset_min as i64 * 60).div_euclid(60).rem_euclid(24 * 60);
        format!("{:02}:{:02}", m / 60, m % 60)
    }

    /// UTC seconds of the place's midnight that starts `day`.
    pub fn midnight(&self, day: i64) -> i64 {
        day * 86_400 - self.offset_min as i64 * 60
    }
}

/// The five daily prayers, named as Kemenag writes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prayer {
    Fajr,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

impl Prayer {
    pub const ALL: [Prayer; 5] = [Prayer::Fajr, Prayer::Dhuhr, Prayer::Asr, Prayer::Maghrib, Prayer::Isha];

    pub fn name(self) -> &'static str {
        Time::from(self).name()
    }
}

/// Every time a day's schedule lists, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Time {
    Imsak,
    Fajr,
    Sunrise,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

impl Time {
    pub const ALL: [Time; 7] = [Time::Imsak, Time::Fajr, Time::Sunrise, Time::Dhuhr, Time::Asr, Time::Maghrib, Time::Isha];

    pub fn name(self) -> &'static str {
        match self {
            Time::Imsak => "Imsak",
            Time::Fajr => tr("Subuh", "Fajr"),
            Time::Sunrise => tr("Terbit", "Sunrise"),
            Time::Dhuhr => tr("Dzuhur", "Dhuhr"),
            Time::Asr => tr("Ashar", "Asr"),
            Time::Maghrib => "Maghrib",
            Time::Isha => tr("Isya", "Isha"),
        }
    }
}

impl From<Prayer> for Time {
    fn from(p: Prayer) -> Time {
        match p {
            Prayer::Fajr => Time::Fajr,
            Prayer::Dhuhr => Time::Dhuhr,
            Prayer::Asr => Time::Asr,
            Prayer::Maghrib => Time::Maghrib,
            Prayer::Isha => Time::Isha,
        }
    }
}

/// One date's schedule at one place, UTC seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayTimes {
    pub imsak: i64,
    pub fajr: i64,
    pub sunrise: i64,
    pub dhuhr: i64,
    pub asr: i64,
    pub maghrib: i64,
    pub isha: i64,
}

impl DayTimes {
    pub fn get(&self, t: Time) -> i64 {
        match t {
            Time::Imsak => self.imsak,
            Time::Fajr => self.fajr,
            Time::Sunrise => self.sunrise,
            Time::Dhuhr => self.dhuhr,
            Time::Asr => self.asr,
            Time::Maghrib => self.maghrib,
            Time::Isha => self.isha,
        }
    }

    pub fn prayer(&self, p: Prayer) -> i64 {
        self.get(p.into())
    }
}

const MIN_MS: i64 = 60_000;
pub const IMSAK_BEFORE_FAJR_MIN: i64 = 10;
/// Kemenag's twilight angles, degrees below the horizon.
const KEMENAG_FAJR_ANGLE: f64 = 20.0;
const KEMENAG_ISHA_ANGLE: f64 = 18.0;

fn ceil_minute(ms: i64) -> i64 {
    (ms + MIN_MS - 1).div_euclid(MIN_MS) * MIN_MS
}

fn floor_minute(ms: i64) -> i64 {
    ms.div_euclid(MIN_MS) * MIN_MS
}

/// JavaScript's `Math.round(t / 60000) * 60000`: half a minute rounds up.
fn nearest_minute(ms: i64) -> i64 {
    (ms + MIN_MS / 2).div_euclid(MIN_MS) * MIN_MS
}

/// The schedule for the place's date `day` (days since 1970-01-01). `None`
/// only where a time can't be found at all.
pub fn day_times(site: &Site, day: i64) -> Option<DayTimes> {
    let (y, m, d) = civil_from_days(day);
    let ms = match site.method {
        Method::Kemenag => {
            let rules = Rules { fajr_angle: site.fajr_angle, isha_angle: site.isha_angle, horizon: site.h0, after: 2, dhuhr_after: 3, sunrise_before: 2 };
            indonesian(site, y, m, d, &rules)?
        }
        Method::Muhammadiyah => indonesian(site, y, m, d, &MUHAMMADIYAH)?,
        Method::UmmAlQura => umm_al_qura(site, day, y, m, d)?,
    };
    Some(DayTimes {
        imsak: (ms[0] - IMSAK_BEFORE_FAJR_MIN * MIN_MS) / 1000,
        fajr: ms[0] / 1000,
        sunrise: ms[1] / 1000,
        dhuhr: ms[2] / 1000,
        asr: ms[3] / 1000,
        maghrib: ms[4] / 1000,
        isha: ms[5] / 1000,
    })
}

/// How an Indonesian authority works its times out.
struct Rules {
    fajr_angle: f64,
    isha_angle: f64,
    /// Altitude of the sun's centre for Sunrise and Maghrib: semidiameter,
    /// refraction and the dip of a horizon seen from some height.
    horizon: f64,
    /// Ihtiyat in minutes: added before rounding up (Sunrise: taken off after
    /// rounding down).
    after: i64,
    dhuhr_after: i64,
    sunrise_before: i64,
}

/// Majelis Tarjih, Pedoman Hisab Muhammadiyah (Fajr moved to 18° by Munas
/// Tarjih XXXI, 2020), fitted to khgt.muhammadiyah.or.id's own times for
/// November 2026 (Jakarta and Yogyakarta every day, three other cities one day).
const MUHAMMADIYAH: Rules = Rules { fajr_angle: 18.0, isha_angle: 18.0, horizon: -1.07, after: 1, dhuhr_after: 1, sunrise_before: 2 };

/// Fajr, Sunrise, Dhuhr, Asr, Maghrib, Isha in UTC milliseconds.
fn indonesian(site: &Site, y: i32, m: u8, d: u8, r: &Rules) -> Option<[i64; 6]> {
    let base = Params {
        fajr_angle: r.fajr_angle,
        isha_angle: r.isha_angle,
        isha_interval_min: 0.0,
        high_latitude: HighLatitudeRule::recommended(site.lat),
    };
    let t = adhan::moments(y, m, d, site.lat, site.lng, &base)?;
    // Sunrise and Maghrib: the morning and evening moments with the sun at the horizon.
    let horizon = Params { fajr_angle: -r.horizon, isha_angle: -r.horizon, ..base };
    let hz = adhan::moments(y, m, d, site.lat, site.lng, &horizon)?;
    Some([
        ceil_minute(t.fajr + r.after * MIN_MS),
        floor_minute(hz.fajr) - r.sunrise_before * MIN_MS,
        ceil_minute(t.dhuhr + r.dhuhr_after * MIN_MS),
        ceil_minute(t.asr + r.after * MIN_MS),
        ceil_minute(hz.isha + r.after * MIN_MS),
        ceil_minute(t.isha + r.after * MIN_MS),
    ])
}

fn umm_al_qura(site: &Site, day: i64, y: i32, m: u8, d: u8) -> Option<[i64; 6]> {
    let p = Params {
        fajr_angle: 18.5,
        isha_angle: 0.0,
        isha_interval_min: if is_ramadan_umm_al_qura(day) { 120.0 } else { 90.0 },
        high_latitude: HighLatitudeRule::MiddleOfTheNight,
    };
    let t = adhan::moments(y, m, d, site.lat, site.lng, &p)?;
    Some([t.fajr, t.sunrise, t.dhuhr, t.asr, t.sunset, t.isha].map(nearest_minute))
}

/// Ramadan in the Umm al-Qura calendar: (first day as days since 1970, length).
/// From ICU's islamic-umalqura calendar, which Oyen Umroh's engine reads
/// through `Intl`; 1440-1501 AH.
const RAMADAN_UMM_AL_QURA: [(i64, i64); 62] = [
    (18022, 29), (18376, 30), (18730, 30), (19084, 30), (19438, 29), (19792, 30), (20147, 29), (20502, 30), (20857, 29), (21211, 30),
    (21565, 30), (21919, 29), (22273, 30), (22628, 29), (22983, 29), (23337, 30), (23692, 29), (24046, 30), (24400, 30), (24754, 30),
    (25109, 29), (25463, 30), (25817, 29), (26172, 29), (26526, 30), (26881, 29), (27235, 30), (27590, 29), (27944, 30), (28298, 30),
    (28653, 29), (29007, 30), (29361, 29), (29716, 29), (30070, 30), (30425, 30), (30779, 30), (31133, 30), (31488, 29), (31842, 30),
    (32196, 30), (32550, 30), (32905, 29), (33259, 30), (33614, 29), (33968, 30), (34322, 30), (34677, 29), (35031, 30), (35385, 30),
    (35740, 29), (36095, 29), (36449, 30), (36803, 30), (37158, 29), (37512, 30), (37866, 30), (38221, 29), (38575, 30), (38929, 30),
    (39283, 30), (39637, 30),
];

/// Is `day` (days since 1970-01-01) in Ramadan by Umm al-Qura?
fn is_ramadan_umm_al_qura(day: i64) -> bool {
    RAMADAN_UMM_AL_QURA.iter().any(|&(start, len)| day >= start && day < start + len)
}

/// One of the five prayers on one date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrayerMoment {
    pub prayer: Prayer,
    /// UTC seconds.
    pub at: i64,
}

/// The next of the five prayers strictly after `utc` (tomorrow's Fajr after Isha).
pub fn next_prayer(site: &Site, utc: i64) -> Option<PrayerMoment> {
    let today = site.local_day(utc);
    (today - 1..=today + 1)
        .filter_map(|day| day_times(site, day))
        .flat_map(|t| Prayer::ALL.map(|prayer| PrayerMoment { prayer, at: t.prayer(prayer) }))
        .find(|m| m.at > utc)
}

/// Whole minutes from `now` until `at`, counting a started minute as one.
pub fn minutes_until(now: i64, at: i64) -> i64 {
    (at - now + 59).div_euclid(60)
}

/// What to do about a prayer time that passed at `at`, seen at `now`: on
/// time (within 2 minutes) it rings; after a sleep or a restart (within 30
/// minutes) it shows without a sound; later than that it is left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Ring,
    Quiet,
    Skip,
}

pub fn due(at: i64, now: i64) -> Due {
    match now - at {
        late if late < 0 => Due::Skip,
        late if late <= 120 => Due::Ring,
        late if late <= 30 * 60 => Due::Quiet,
        _ => Due::Skip,
    }
}
