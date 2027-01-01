//! Prayer times for one place, worked out on this PC.

use engine::lang::tr;
use crate::store::{Data, Sound};
use crate::wait::{settle, wait};
use engine::hijri::{self, Calendar};
use engine::prayer::{self, DayTimes, Place, PlaceList, Prayer, PrayerMoment, Site};
use engine::settings::PrayerFollow;
use engine::sky::Sky;
use std::time::Duration;
use windows::core::{h, Interface, Result};
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Foundation::TimeSpan;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlaybackState, MediaPlayer};
use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

static ADHAN: &[u8] = include_bytes!("../assets/adhan.m4a");
/// The countdown shows in the pill this many minutes before the time.
pub const BEFORE_MIN: u32 = 10;

pub struct Schedule {
    pub list: PlaceList,
    pub place: Option<Place>,
    pub note: &'static str,
    pub today: Option<DayTimes>,
    pub next: Option<PrayerMoment>,
    pub hijri: String,
    pub qibla: f64,
    pub sky: Option<Sky>,
    site: Option<Site>,
    player: Option<MediaPlayer>,
}

impl Schedule {
    pub fn new() -> Self {
        let list = PlaceList::parse(include_str!("../assets/places.json")).unwrap_or(PlaceList { places: Vec::new() });
        Self {
            list,
            place: None,
            note: "",
            today: None,
            next: None,
            hijri: String::new(),
            qibla: 0.0,
            sky: None,
            site: None,
            player: None,
        }
    }

    /// Settings or the day changed: work it out again.
    pub fn refresh(&mut self, d: &Data, utc: i64) {
        self.place = d.place.as_deref().and_then(|id| self.list.find(id)).cloned();
        let follow = if d.muhammadiyah { PrayerFollow::Muhammadiyah } else { PrayerFollow::Kemenag };
        self.site = self.place.as_ref().and_then(|p| p.site_for(follow));
        let Some(site) = &self.site else {
            (self.today, self.next, self.sky) = (None, None, None);
            return;
        };
        let day = site.local_day(utc);
        self.today = prayer::day_times(site, day);
        self.next = prayer::next_prayer(site, utc);
        self.hijri = hijri::date(if d.muhammadiyah { Calendar::Khgt } else { Calendar::Kemenag }, day).label();
        self.qibla = prayer::qibla(site.lat, site.lng);
        self.sky = Sky::new(day, site.midnight(day), site.lat, site.lng);
    }

    /// The prayer whose time has just come, and whether it may make a sound.
    pub fn tick(&mut self, d: &Data, utc: i64) -> Option<(Prayer, bool)> {
        let site = self.site.as_ref()?;
        let next = self.next?;
        // The PC's clock can be set back, and midnight changes the schedule.
        let stale = self.today.is_none_or(|t| site.local_day(t.fajr) != site.local_day(utc)) || next.at - utc > 86_400;
        if utc < next.at {
            if stale {
                self.refresh(d, utc);
            }
            return None;
        }
        self.refresh(d, utc);
        match prayer::due(next.at, utc) {
            prayer::Due::Ring => Some((next.prayer, true)),
            prayer::Due::Quiet => Some((next.prayer, false)),
            prayer::Due::Skip => None,
        }
    }

    pub fn countdown(&self, utc: i64) -> Option<(Prayer, i64)> {
        let n = self.next?;
        let left = prayer::minutes_until(utc, n.at);
        (0..=BEFORE_MIN as i64).contains(&left).then_some((n.prayer, left))
    }

    pub fn hhmm(&self, utc: i64) -> String {
        self.site.as_ref().map_or(String::new(), |s| s.hhmm(utc))
    }

    /// Difference in dates at that place.
    pub fn days_until(&self, at: i64, now: i64) -> i64 {
        self.site.as_ref().map_or(0, |s| s.local_day(at) - s.local_day(now))
    }

    /// Pick the place nearest to a point. The point itself is not saved.
    pub fn locate(&mut self, d: &mut Data, found: std::result::Result<(f64, f64), &'static str>) {
        self.note = match found {
            Ok((lat, lng)) => match self.list.nearest(lat, lng) {
                Some((p, km)) if km <= prayer::NEAREST_MAX_KM => {
                    d.place = Some(p.id.clone());
                    ""
                }
                _ => tr("Lokasimu di luar Indonesia. Pilih kota sendiri, ya.", "You're outside Indonesia. Choose a city yourself."),
            },
            Err(why) => why,
        };
    }

    /// true when the adhan recording starts playing.
    pub fn ring(&mut self, sound: Sound, p: Prayer) -> bool {
        self.stop();
        // The recording lacks "ash-shalatu khairum minan naum", so Fajr uses the chime.
        if sound == Sound::Adhan && p != Prayer::Fajr {
            self.player = play().ok();
        }
        if self.player.is_none() && sound != Sound::Silent {
            crate::sys::beep();
        }
        self.player.is_some()
    }

    /// The adhan recording is still sounding; once over, its player's state is Paused.
    pub fn playing(&self) -> bool {
        let state = self.player.as_ref().and_then(|p| p.PlaybackSession().ok()?.PlaybackState().ok());
        state.is_some_and(|s| s != MediaPlaybackState::Paused)
    }

    pub fn stop(&mut self) {
        if let Some(p) = self.player.take() {
            let _ = p.Pause();
            let _ = p.Close();
        }
    }
}

fn play() -> Result<MediaPlayer> {
    let stream = InMemoryRandomAccessStream::new()?;
    let out = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    out.WriteBytes(ADHAN)?;
    let store = out.StoreAsync()?;
    settle(&store, Duration::from_secs(10))?;
    store.GetResults()?;
    let player = MediaPlayer::new()?;
    // Not a song: keep it out of Windows' media controls and the Music page.
    player.CommandManager()?.SetIsEnabled(false)?;
    player.SetSource(&MediaSource::CreateFromStream(&stream.cast::<IRandomAccessStream>()?, h!("audio/mp4"))?)?;
    player.Play()?;
    Ok(player)
}

/// Ask Windows for the location. Called on a background thread.
pub fn ask_location() -> std::result::Result<(f64, f64), &'static str> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let ask = || -> Result<(f64, f64)> {
        let access = wait(Geolocator::RequestAccessAsync()?, Duration::from_secs(60))?;
        if access == GeolocationAccessStatus::Denied {
            return Err(E_ACCESSDENIED.into());
        }
        let hour = TimeSpan { Duration: 36_000_000_000 };
        let limit = TimeSpan { Duration: 200_000_000 };
        let at = wait(Geolocator::new()?.GetGeopositionAsyncWithAgeAndTimeout(hour, limit)?, Duration::from_secs(25))?;
        let p = at.Coordinate()?.Point()?.Position()?;
        Ok((p.Latitude, p.Longitude))
    };
    match ask() {
        Ok(p) if p.0.is_finite() && p.1.is_finite() => Ok(p),
        Err(e) if e.code() == E_ACCESSDENIED => Err(tr("Lokasi di Windows lagi mati. Nyalain dulu, atau pilih kota sendiri.", "Location is off in Windows. Turn it on, or choose a city yourself.")),
        _ => Err(tr("Lokasinya nggak ketemu. Pilih kota sendiri dulu, ya.", "Couldn't find your location. Choose a city yourself for now.")),
    }
}
