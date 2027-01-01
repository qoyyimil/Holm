//! Events from an iCalendar (.ics) file, repeating ones included.

use crate::datetime::{civil_from_days, days_from_civil, days_in_month, weekday_from_days};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub title: String,
    /// UTC seconds.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

/// Time on its own zone's clock, and that zone's offset from UTC in seconds.
#[derive(Clone, Copy)]
struct Stamp {
    local: i64,
    offset: i64,
    date_only: bool,
}

impl Stamp {
    fn utc(&self) -> i64 {
        self.local - self.offset
    }
}

#[derive(Default)]
struct Raw {
    uid: String,
    title: String,
    start: Option<Stamp>,
    end: Option<Stamp>,
    length: Option<i64>,
    rule: Option<String>,
    skip: HashSet<i64>,
    replaces: Option<i64>,
    cancelled: bool,
}

/// Events that touch the range `from..to` (UTC seconds), in time order.
/// `offset`: the PC zone's offset from UTC in seconds, for times without a zone.
pub fn parse(text: &str, from: i64, to: i64, offset: i64) -> Option<Vec<Event>> {
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().starts_with("BEGIN:VCALENDAR") {
        return None;
    }
    // Long lines are folded: the continuation starts with a space or a tab.
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let lines: Vec<_> = text.lines().filter_map(split).collect();
    let zones = zones(&lines);
    let mut all = Vec::new();
    let mut now: Option<Raw> = None;
    // An alarm inside an event has a DURATION and SUMMARY of its own.
    let mut inner = 0;
    for (name, params, value) in &lines {
        match (name.as_str(), *value) {
            ("BEGIN", "VEVENT") => now = Some(Raw::default()),
            ("END", "VEVENT") => all.extend(now.take()),
            ("BEGIN", _) if now.is_some() => inner += 1,
            ("END", _) if now.is_some() => inner -= 1,
            _ => {}
        }
        let Some(e) = now.as_mut().filter(|_| inner == 0) else { continue };
        let at = |v: &str| stamp(v, params, &zones, offset);
        match name.as_str() {
            "UID" => e.uid = value.to_string(),
            "SUMMARY" => e.title = unescape(value),
            "DTSTART" => e.start = at(value),
            "DTEND" => e.end = at(value),
            "DURATION" => e.length = duration(value),
            "RRULE" => e.rule = Some(value.to_ascii_uppercase()),
            "EXDATE" => e.skip.extend(value.split(',').filter_map(at).map(|s| s.utc())),
            "RECURRENCE-ID" => e.replaces = at(value).map(|s| s.utc()),
            "STATUS" => e.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    let moved: HashSet<(String, i64)> = all.iter().filter_map(|e| Some((e.uid.clone(), e.replaces?))).collect();
    let mut out = Vec::new();
    for e in all.iter().filter(|e| !e.cancelled) {
        let Some(s) = e.start else { continue };
        let long = e.end.map(|x| x.utc() - s.utc()).or(e.length).unwrap_or(if s.date_only { 86_400 } else { 0 }).max(0);
        let mut add = |start: i64| {
            if start < to && (start + long > from || start >= from) {
                out.push(Event { title: e.title.clone(), start, end: start + long, all_day: s.date_only });
            }
        };
        match e.rule.as_deref().filter(|_| e.replaces.is_none()).and_then(|r| Rule::parse(r, &s)) {
            None => add(s.utc()),
            Some(rule) => {
                let day = s.local.div_euclid(86_400);
                let clock = s.local.rem_euclid(86_400);
                let mut left = rule.count.unwrap_or(u32::MAX);
                for d in day..=(to + s.offset).div_euclid(86_400) {
                    if d != day && !rule.on(day, d) {
                        continue;
                    }
                    let start = d * 86_400 + clock - s.offset;
                    if left == 0 || rule.until.is_some_and(|u| start > u) {
                        break;
                    }
                    left -= 1;
                    if !e.skip.contains(&start) && !moved.contains(&(e.uid.clone(), start)) {
                        add(start);
                    }
                }
            }
        }
    }
    out.sort_by_key(|e| e.start);
    Some(out)
}

type Line<'a> = (String, Vec<(String, String)>, &'a str);

/// `NAME;PARAM=x:value`. A colon inside quotes belongs to the parameter.
fn split(line: &str) -> Option<Line<'_>> {
    let mut quoted = false;
    let cut = line.find(|c| {
        quoted ^= c == '"';
        c == ':' && !quoted
    })?;
    let mut head = line[..cut].split(';');
    let name = head.next()?.to_ascii_uppercase();
    let params = head.filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_string())).collect();
    Some((name, params, line[cut + 1..].trim_end()))
}

/// The standard-time offset of each VTIMEZONE.
// shortcut: summer time is ignored, so events from a DST zone can be off by 1 hour; read the DAYLIGHT rules when that is needed.
fn zones(lines: &[Line]) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    let (mut id, mut standard) = (String::new(), false);
    for (name, _, value) in lines {
        match (name.as_str(), *value) {
            ("TZID", v) => id = v.to_string(),
            ("BEGIN", v) => standard = v == "STANDARD",
            ("TZOFFSETTO", v) if standard => {
                if let Some(o) = offset_of(v) {
                    out.insert(id.clone(), o);
                }
            }
            _ => {}
        }
    }
    out
}

fn offset_of(v: &str) -> Option<i64> {
    let n: i64 = v.get(1..5)?.parse().ok()?;
    let secs = n / 100 * 3600 + n % 100 * 60;
    Some(if v.starts_with('-') { -secs } else { secs })
}

fn stamp(v: &str, params: &[(String, String)], zones: &HashMap<String, i64>, offset: i64) -> Option<Stamp> {
    let num = |a: usize, b: usize| v.get(a..b)?.parse::<u32>().ok();
    let (y, m, d) = (num(0, 4)? as i32, num(4, 6)? as u8, num(6, 8)? as u8);
    if !(1..=12).contains(&m) || !(1..=days_in_month(y, m)).contains(&d) {
        return None;
    }
    let day = days_from_civil(y, m, d) * 86_400;
    if v.len() == 8 {
        return Some(Stamp { local: day, offset, date_only: true });
    }
    let secs = num(9, 11)? * 3600 + num(11, 13)? * 60 + num(13, 15).unwrap_or(0);
    let zone = params.iter().find(|p| p.0 == "TZID").and_then(|p| {
        zones.get(&p.1).copied().or_else(|| crate::prayer::utc_offset_min(&p.1).map(|m| m as i64 * 60))
    });
    let offset = if v.ends_with('Z') { 0 } else { zone.unwrap_or(offset) };
    Some(Stamp { local: day + secs as i64, offset, date_only: false })
}

/// `P1DT2H30M`
fn duration(v: &str) -> Option<i64> {
    let (mut total, mut n) = (0i64, 0i64);
    for c in v.trim_start_matches('+').strip_prefix('P')?.chars() {
        let unit = match c {
            '0'..='9' => {
                n = n.checked_mul(10)?.checked_add(c as i64 - 48)?;
                continue;
            }
            'W' => 604_800,
            'D' => 86_400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            'T' => 0,
            _ => return None,
        };
        total = total.checked_add(n.checked_mul(unit)?)?;
        n = 0;
    }
    Some(total)
}

fn unescape(v: &str) -> String {
    v.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

struct Rule {
    freq: char,
    every: i64,
    count: Option<u32>,
    until: Option<i64>,
    /// (position in the month, weekday with Sunday = 0); position 0 means every one.
    days: Vec<(i64, u8)>,
    dates: Vec<i64>,
}

impl Rule {
    fn parse(rule: &str, s: &Stamp) -> Option<Rule> {
        let mut r = Rule { freq: ' ', every: 1, count: None, until: None, days: Vec::new(), dates: Vec::new() };
        for (k, v) in rule.split(';').filter_map(|p| p.split_once('=')) {
            match k {
                "FREQ" => {
                    r.freq = match v {
                        "DAILY" => 'D',
                        "WEEKLY" => 'W',
                        "MONTHLY" => 'M',
                        "YEARLY" => 'Y',
                        _ => return None,
                    }
                }
                "INTERVAL" => r.every = v.parse().ok().filter(|n| *n > 0)?,
                "COUNT" => r.count = v.parse().ok(),
                // An UNTIL that is a date lasts to the end of that day.
                "UNTIL" => {
                    r.until = stamp(v, &[], &HashMap::new(), s.offset).map(|u| u.utc() + if u.date_only { 86_399 } else { 0 })
                }
                "BYMONTHDAY" => r.dates = v.split(',').filter_map(|n| n.parse().ok()).collect(),
                "BYDAY" => {
                    r.days = v
                        .split(',')
                        .filter_map(|d| {
                            let (n, name) = d.split_at_checked(d.len().checked_sub(2)?)?;
                            let day = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].iter().position(|x| *x == name)?;
                            Some((if n.is_empty() { 0 } else { n.parse().ok()? }, day as u8))
                        })
                        .collect()
                }
                _ => {}
            }
        }
        (r.freq != ' ').then_some(r)
    }

    /// An event that starts on day `first` also falls on day `d`.
    fn on(&self, first: i64, d: i64) -> bool {
        let ((y0, m0, d0), (y, m, dom)) = (civil_from_days(first), civil_from_days(d));
        let wd = weekday_from_days(d);
        let last = days_in_month(y, m) as i64;
        let dom = dom as i64;
        let listed = |days: &[(i64, u8)]| {
            days.iter().any(|(n, w)| *w == wd && (*n == 0 || *n == (dom + 6) / 7 || *n == -((last - dom) / 7 + 1)))
        };
        let in_month = || match (self.days.is_empty(), self.dates.is_empty()) {
            (true, true) => dom == d0 as i64,
            (false, true) => listed(&self.days),
            (_, false) => self.dates.iter().any(|n| *n == dom || *n == dom - last - 1) && (self.days.is_empty() || listed(&self.days)),
        };
        let every = |n: i64| n % self.every == 0;
        match self.freq {
            'D' => every(d - first) && (self.days.is_empty() || listed(&self.days)),
            'W' => {
                // Weeks start on Monday; 1 January 1970 was a Thursday.
                let week = |d: i64| (d + 3).div_euclid(7);
                let same = self.days.is_empty() && wd == weekday_from_days(first);
                every(week(d) - week(first)) && (same || self.days.iter().any(|x| x.1 == wd))
            }
            'M' => every((y as i64 * 12 + m as i64) - (y0 as i64 * 12 + m0 as i64)) && in_month(),
            _ => every((y - y0) as i64) && m == m0 && in_month(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIB: i64 = 7 * 3600;

    fn wib(y: i32, m: u8, d: u8, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600 + min * 60 - WIB
    }

    fn week(body: &str) -> Vec<Event> {
        let text = format!("BEGIN:VCALENDAR\r\n{body}\r\nEND:VCALENDAR\r\n");
        // Monday 4 January 2027 to Sunday 10 January.
        parse(&text, wib(2027, 1, 4, 0, 0), wib(2027, 1, 11, 0, 0), WIB).unwrap()
    }

    #[test]
    fn single_events() {
        let e = week(
            "BEGIN:VEVENT\r\nSUMMARY:Rapat\\, ming\r\n guan\r\nDTSTART:20270104T083000Z\r\nDTEND:20270104T093000Z\r\n\
             BEGIN:VALARM\r\nSUMMARY:Alarm\r\nEND:VALARM\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nSUMMARY:Libur\r\nDTSTART;VALUE=DATE:20270106\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nSUMMARY:Batal\r\nSTATUS:CANCELLED\r\nDTSTART:20270105T083000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nSUMMARY:Lewat\r\nDTSTART:20260105T083000Z\r\nDURATION:PT1H\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nSUMMARY:Rusak\r\nDTSTART:2027é\r\nEND:VEVENT",
        );
        assert_eq!(e.len(), 2, "{e:?}");
        assert_eq!((e[0].title.as_str(), e[0].start, e[0].end), ("Rapat, mingguan", wib(2027, 1, 4, 15, 30), wib(2027, 1, 4, 16, 30)));
        assert!(e[1].all_day && e[1].start == wib(2027, 1, 6, 0, 0) && e[1].end == wib(2027, 1, 7, 0, 0));
        assert_eq!(parse("<html>", 0, 1, 0), None);
    }

    #[test]
    fn repeating_events() {
        let at = |rule: &str| -> Vec<i64> {
            // Starts Tuesday 1 December 2026, 09:00 in Jakarta.
            let e = week(&format!("BEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID=Asia/Jakarta:20261201T090000\r\n{rule}\r\nEND:VEVENT"));
            e.iter().map(|e| (e.start + WIB).div_euclid(86_400) - days_from_civil(2027, 1, 3)).collect()
        };
        assert_eq!(at("RRULE:FREQ=DAILY"), [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(at("RRULE:FREQ=WEEKLY;BYDAY=MO,FR"), [1, 5]);
        assert_eq!(at("RRULE:FREQ=WEEKLY;INTERVAL=2"), [] as [i64; 0]);
        assert_eq!(at("RRULE:FREQ=WEEKLY;COUNT=5"), [] as [i64; 0]);
        assert_eq!(at("RRULE:FREQ=WEEKLY;COUNT=6"), [2]);
        assert_eq!(at("RRULE:FREQ=DAILY;UNTIL=20270105T020000Z"), [1, 2]);
        assert_eq!(at("RRULE:FREQ=MONTHLY;BYDAY=1WE"), [3]);
        assert_eq!(at("RRULE:FREQ=MONTHLY;BYMONTHDAY=7"), [4]);
        assert_eq!(at("RRULE:FREQ=WEEKLY\r\nEXDATE;TZID=Asia/Jakarta:20270105T090000"), [] as [i64; 0]);
        let moved = "RRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Asia/Jakarta:20270105T090000\r\n\
                     DTSTART;TZID=Asia/Jakarta:20270107T100000";
        assert_eq!(at(moved), [4]);
    }
}
