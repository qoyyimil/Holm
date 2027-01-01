//! Display language: Indonesian or English, picked once when Holm starts.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static INDONESIAN: AtomicBool = AtomicBool::new(false);

pub fn set_indonesian(on: bool) {
    INDONESIAN.store(on, Relaxed);
}

pub fn indonesian() -> bool {
    INDONESIAN.load(Relaxed)
}

/// `langid` from Windows. Its lowest ten bits are the language, the rest the region.
pub fn is_indonesian(langid: u16) -> bool {
    langid & 0x3FF == 0x21
}

pub fn tr(id: &'static str, en: &'static str) -> &'static str {
    if indonesian() { id } else { en }
}

/// `format!` with two versions of the sentence.
#[macro_export]
macro_rules! trf {
    ($id:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::indonesian() { format!($id $(, $a)*) } else { format!($en $(, $a)*) }
    };
}

/// Weekday name, Sunday = 0.
pub fn day_name(i: usize) -> &'static str {
    const ID: [&str; 7] = ["Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu"];
    const EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    tr(ID[i % 7], EN[i % 7])
}

/// "Kamis, 31 Desember" or "Thursday, December 31". January = 1.
pub fn date(weekday: u16, day: u16, month: u16) -> String {
    const ID: [&str; 12] = [
        "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September",
        "Oktober", "November", "Desember",
    ];
    const EN: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let (name, m) = (day_name(weekday as usize), (month as usize + 11) % 12);
    if indonesian() { format!("{name}, {day} {}", ID[m]) } else { format!("{name}, {} {day}", EN[m]) }
}

pub fn files(n: usize) -> String {
    if n == 1 { "1 file".into() } else { trf!("{n} file", "{n} files") }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The language is shared by the whole process, so this test doesn't turn Indonesian on.
    #[test]
    fn follows_windows() {
        for (langid, want) in [(0x0421, true), (0x0409, false), (0x0809, false), (0x043E, false)] {
            assert_eq!(is_indonesian(langid), want, "{langid:#x}");
        }
        assert_eq!(date(4, 31, 12), "Thursday, December 31");
        assert_eq!(files(2), "2 files");
    }
}
