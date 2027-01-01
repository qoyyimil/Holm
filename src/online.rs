//! Weather from Open-Meteo and events from an iCal link. Each is only fetched when turned on.

use engine::{lang::{day_name, tr}, trf};
use crate::post::{News, Post};
use crate::{net, sys};
pub use engine::agenda::Event;
use engine::datetime::weekday_from_days;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(30 * 60);
const AGENDA: Duration = Duration::from_secs(5 * 60);
/// Shortest gap between calendar fetches when the island is opened again and again.
const REST: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(3 * 60);
const DAYS: i64 = 7;

#[derive(Clone, PartialEq, Debug)]
pub struct Weather {
    pub temp: i32,
    pub text: &'static str,
}

#[derive(Clone, PartialEq, Default)]
pub struct Want {
    /// The chosen city's point, not the PC's.
    pub place: Option<(f64, f64)>,
    pub calendar: Option<String>,
}

pub fn run(rx: Receiver<Want>, post: Post) {
    let mut want = Want::default();
    let (mut weather_at, mut agenda_at) = (None::<Instant>, None::<Instant>);
    let mut agenda_read = Instant::now();
    loop {
        let due = [weather_at, agenda_at].into_iter().flatten().min();
        let pause = due.map_or(EVERY, |t| t.saturating_duration_since(Instant::now()));
        match rx.recv_timeout(pause) {
            Ok(mut new) => {
                while let Ok(newer) = rx.try_recv() {
                    new = newer;
                }
                let now = Instant::now();
                if new.place != want.place {
                    weather_at = new.place.map(|_| now);
                }
                if new.calendar != want.calendar {
                    agenda_at = new.calendar.as_ref().map(|_| now);
                } else {
                    agenda_at = sooner(agenda_at, agenda_read);
                }
                want = new;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = Instant::now();
        if let Some(at) = want.place.filter(|_| weather_at.is_some_and(|t| t <= now)) {
            let found = weather(at);
            weather_at = Some(now + if found.is_some() { EVERY } else { RETRY });
            post.send(News::Weather(found));
        }
        if let Some(url) = want.calendar.as_deref().filter(|_| agenda_at.is_some_and(|t| t <= now)) {
            let found = agenda(url);
            agenda_read = now;
            agenda_at = Some(now + if found.is_ok() { AGENDA } else { RETRY });
            post.send(News::Agenda(found));
        }
    }
}

/// The island was just opened: bring the schedule forward, but never closer together than `REST`.
fn sooner(due: Option<Instant>, read: Instant) -> Option<Instant> {
    due.map(|t| t.min(read + REST))
}

fn weather((lat, lng): (f64, f64)) -> Option<Weather> {
    read_weather(&net::get("api.open-meteo.com", &format!("/v1/forecast?latitude={lat:.2}&longitude={lng:.2}&current=temperature_2m,weather_code"))?)
}

fn read_weather(text: &str) -> Option<Weather> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let now = &v["current"];
    let text = match now["weather_code"].as_u64()? {
        0 => tr("Cerah", "Clear"),
        1 | 2 => tr("Cerah berawan", "Partly cloudy"),
        3 => tr("Mendung", "Overcast"),
        45 | 48 => tr("Berkabut", "Foggy"),
        51..=57 => tr("Gerimis", "Drizzle"),
        61..=67 | 80..=82 => tr("Hujan", "Rain"),
        71..=77 | 85 | 86 => tr("Salju", "Snow"),
        95..=99 => tr("Hujan petir", "Thunderstorm"),
        _ => return None,
    };
    Some(Weather { temp: now["temperature_2m"].as_f64()?.round() as i32, text })
}

fn agenda(url: &str) -> Result<Vec<Event>, &'static str> {
    let (host, path) = address(url).ok_or(tr("Link kalendernya nggak valid.", "That calendar link isn't valid."))?;
    let text = net::get(host, path).ok_or(tr("Kalendernya nggak bisa dibuka. Cek internet atau link-nya.", "Couldn't open the calendar. Check your internet or the link."))?;
    let now = sys::unix();
    engine::agenda::parse(&text, now, now + DAYS * 86_400, sys::utc_offset()).ok_or(tr("Link itu bukan kalender iCal.", "That link isn't an iCal calendar."))
}

/// (host, rest of the address) from an `https://` or `webcal://` link.
pub fn address(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("webcal://"))?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let ok = host.contains('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    (ok && path.chars().all(|c| c.is_ascii_graphic())).then_some((host, path))
}

/// "in 20 min · 15:30", "Tomorrow 09:00", and so on.
pub fn when(e: &Event, utc: i64, offset: i64) -> String {
    let day = |t: i64| (t + offset).div_euclid(86_400);
    let clock = (e.start + offset).rem_euclid(86_400) / 60;
    let clock = format!("{:02}:{:02}", clock / 60, clock % 60);
    let away = day(e.start) - day(utc);
    let name = match away {
        i64::MIN..=0 => tr("Hari ini", "Today"),
        1 => tr("Besok", "Tomorrow"),
        _ => day_name(weekday_from_days(day(e.start)) as usize),
    };
    let left = (e.start - utc + 59).div_euclid(60);
    if e.all_day {
        name.into()
    } else if left <= 0 {
        tr("Lagi berlangsung", "Happening now").into()
    } else if left <= 60 {
        trf!("{left} menit lagi · {clock}", "In {left} min · {clock}")
    } else {
        format!("{name} {clock}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_answers_and_links() {
        let w = read_weather(r#"{"current":{"temperature_2m":28.6,"weather_code":2}}"#);
        assert_eq!(w, Some(Weather { temp: 29, text: "Partly cloudy" }));
        assert_eq!(read_weather(r#"{"error":true}"#), None);
        assert_eq!(address("webcal://a.example.com/x.ics?k=1"), Some(("a.example.com", "/x.ics?k=1")));
        for bad in ["http://a.com/x", "https://a.com", "https://u@a.com/x", "https://a.com:81/x", "https://a.com/x y", "file:///c"] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn opening_brings_the_next_read_forward() {
        let read = Instant::now();
        assert_eq!(sooner(Some(read + AGENDA), read), Some(read + REST));
        assert_eq!(sooner(Some(read), read), Some(read));
        assert_eq!(sooner(None, read), None);
    }

    /// Needs the internet: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn live_weather() {
        println!("{:?}", weather((-6.2, 106.8)).unwrap());
    }

    #[test]
    fn says_when() {
        // Thursday 1 January 1970, 10:00 in Jakarta.
        let (now, wib) = (3 * 3600, 7 * 3600);
        let e = |start, all_day| Event { title: String::new(), start, end: start + 3600, all_day };
        assert_eq!(when(&e(now + 1200, false), now, wib), "In 20 min · 10:20");
        assert_eq!(when(&e(now - 60, false), now, wib), "Happening now");
        assert_eq!(when(&e(now + 7200, false), now, wib), "Today 12:00");
        assert_eq!(when(&e(now + 86_400, false), now, wib), "Tomorrow 10:00");
        assert_eq!(when(&e(2 * 86_400 - wib, true), now, wib), "Saturday");
    }
}
