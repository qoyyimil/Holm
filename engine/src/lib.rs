//! Pure modules from oyenza-studio (MIT, see LICENSE). Changes: the phone page's branding and
//! language, phones can send text, and tests that need large fixtures were removed. `agenda`, `lang`, and `sky` are Holm's own.

pub mod agenda;
pub mod lang;
pub mod datetime;
pub mod hijri;
pub mod lrc;
pub mod lrclib;
pub mod phonedrop;
pub mod prayer;
pub mod sky;
pub mod urlenc;

pub mod settings {
    /// Which prayer schedule and Hijri calendar to follow.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum PrayerFollow {
        #[default]
        Kemenag,
        Muhammadiyah,
    }
}
