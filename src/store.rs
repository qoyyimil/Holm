//! Settings, tasks, and the shelf list in one file: %APPDATA%\Holm\holm.json

use engine::lang::tr;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// The aliases are the values files from before version 0.6 hold.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Theme {
    #[serde(alias = "Kaca")]
    Glass,
    #[serde(alias = "Senja")]
    Sunset,
    /// Sunset around sunset, otherwise Solid.
    #[serde(alias = "Otomatis")]
    Auto,
    /// Also any theme that no longer exists, instead of failing the whole file.
    #[default]
    #[serde(other)]
    Solid,
}

/// How fast the island opens and closes.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Speed {
    #[serde(alias = "Instan")]
    Instant,
    #[default]
    #[serde(alias = "Cepat")]
    Fast,
    #[serde(alias = "Santai")]
    Relaxed,
}

/// How large the island is drawn.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Size {
    XS,
    S,
    /// Also the larger sizes that no longer exist.
    #[default]
    #[serde(other)]
    M,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::XS, Size::S, Size::M];
    pub fn scale(self) -> f32 {
        [0.8, 0.9, 1.0][self as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Idle {
    #[default]
    #[serde(alias = "Jam")]
    Clock,
    Minimal,
    #[serde(alias = "Sembunyi")]
    Hidden,
    #[serde(alias = "Mata")]
    Eyes,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Sound {
    #[serde(alias = "Senyap")]
    Silent,
    #[default]
    #[serde(alias = "Nada")]
    Chime,
    #[serde(alias = "Adzan")]
    Adhan,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Page {
    Music,
    Today,
    Prayer,
    Shelf,
    Tasks,
    Focus,
    System,
    Sky,
}

impl Page {
    pub const ALL: [Page; 8] =
        [Page::Music, Page::Today, Page::Prayer, Page::Shelf, Page::Tasks, Page::Focus, Page::System, Page::Sky];
    pub fn label(self) -> &'static str {
        match self {
            Page::Music => tr("Musik", "Music"),
            Page::Today => tr("Hari ini", "Today"),
            Page::Prayer => tr("Shalat", "Prayer"),
            Page::Shelf => tr("Rak", "Shelf"),
            Page::Tasks => tr("Tugas", "Tasks"),
            Page::Focus => tr("Fokus", "Focus"),
            Page::System => tr("Kondisi PC", "PC status"),
            Page::Sky => tr("Langit", "Sky"),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Task {
    pub text: String,
    pub done: bool,
}

/// Wallpapers from before Holm replaced them: (monitor, file).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OldWallpaper {
    pub position: i32,
    pub files: Vec<(String, String)>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub theme: Theme,
    /// How opaque the glass is, in percent.
    pub opacity: u8,
    pub speed: Speed,
    pub size: Size,
    /// Open with a click, not when the cursor comes near.
    pub click_open: bool,
    /// The music bars in the pill move.
    pub bars: bool,
    pub idle: Idle,
    /// The island's centre as a part of the screen width.
    pub x: f32,
    pub hide_fullscreen: bool,
    pub hide_maximized: bool,
    pub off: Vec<Page>,
    /// Tab order from the left; always holds every page.
    pub order: Vec<Page>,
    pub notify_power: bool,
    pub notify_bluetooth: bool,
    pub lyrics: bool,
    /// Folder for files from the phone; None means Downloads\Holm.
    pub inbox: Option<PathBuf>,
    pub auto_place: bool,
    pub place: Option<String>,
    pub muhammadiyah: bool,
    pub sound: Sound,
    pub tasks: Vec<Task>,
    pub shelf: Vec<PathBuf>,
    pub note: String,
    pub weather: bool,
    /// The user's secret iCal link.
    pub calendar: Option<String>,
    pub widget: bool,
    /// The widget's position in percent: 0 left or top, 50 centre, 100 right or bottom.
    pub widget_x: u8,
    pub widget_y: u8,
    /// Some while the wallpaper follows the clock.
    pub wallpaper: Option<OldWallpaper>,
    /// Some while the lock screen follows the clock: the address of its old picture.
    pub lock: Option<String>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            theme: Theme::Solid,
            opacity: 65,
            speed: Speed::Fast,
            size: Size::M,
            click_open: false,
            bars: false,
            idle: Idle::Clock,
            x: 0.5,
            hide_fullscreen: true,
            hide_maximized: true,
            off: Vec::new(),
            order: Page::ALL.into(),
            notify_power: true,
            notify_bluetooth: true,
            lyrics: false,
            inbox: None,
            auto_place: true,
            place: None,
            muhammadiyah: false,
            sound: Sound::Chime,
            tasks: Vec::new(),
            shelf: Vec::new(),
            note: String::new(),
            weather: false,
            calendar: None,
            widget: false,
            widget_x: 50,
            widget_y: 50,
            wallpaper: None,
            lock: None,
        }
    }
}

pub const MIN_OPACITY: u8 = 20;
pub const MAX_TASKS: usize = 50;
pub const MAX_SHELF: usize = 24;
pub const MAX_NOTE: usize = 200;

impl Data {
    pub fn on(&self, p: Page) -> bool {
        !self.off.contains(&p)
    }
    pub fn toggle_page(&mut self, p: Page) {
        if self.on(p) {
            // At least one tab stays on, so the island always has something to show.
            if self.off.len() + 1 < Page::ALL.len() {
                self.off.push(p);
            }
        } else {
            self.off.retain(|q| *q != p);
        }
    }
    /// Tabs that are on, from the left.
    pub fn tabs(&self) -> impl Iterator<Item = Page> + '_ {
        self.order.iter().copied().filter(|p| self.on(*p))
    }
    /// Move `p` to position `to`. true when the order changed.
    pub fn move_page(&mut self, p: Page, to: usize) -> bool {
        let to = to.min(self.order.len() - 1);
        match self.order.iter().position(|q| *q == p) {
            Some(i) if i != to => {
                self.order.remove(i);
                self.order.insert(to, p);
                true
            }
            _ => false,
        }
    }
    /// Newest first, without duplicates.
    pub fn shelve(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for p in paths {
            self.shelf.retain(|q| *q != p);
            self.shelf.insert(0, p);
        }
        self.shelf.truncate(MAX_SHELF);
    }
    fn clean(mut self) -> Self {
        self.x = if self.x.is_finite() { self.x.clamp(0.0, 1.0) } else { 0.5 };
        self.opacity = self.opacity.clamp(MIN_OPACITY, 100);
        self.widget_x = self.widget_x.min(100);
        self.widget_y = self.widget_y.min(100);
        self.off.dedup();
        let saved = std::mem::take(&mut self.order);
        for p in saved.into_iter().chain(Page::ALL) {
            if !self.order.contains(&p) {
                self.order.push(p);
            }
        }
        if Page::ALL.iter().all(|p| !self.on(*p)) {
            self.off.clear();
        }
        self
    }
}

pub fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Holm").join("holm.json"))
}

/// Settings from this app's old names, used once if the new file doesn't exist yet.
pub fn load_or_adopt(path: &Path) -> Data {
    let old = path.parent().and_then(Path::parent).and_then(|p| {
        // Newest first: the Pulau folder is still around on PCs that once used Nangkring.
        [p.join("Nangkring/nangkring.json"), p.join("Pulau/pulau.json")].into_iter().find(|f| f.exists())
    });
    match old {
        Some(old) if !path.exists() => {
            let d = load(&old);
            let _ = save(path, &d);
            d
        }
        _ => load(path),
    }
}

pub fn load(path: &Path) -> Data {
    let Ok(text) = std::fs::read(path) else { return Data::default() };
    match serde_json::from_slice::<Data>(&text) {
        Ok(d) => d.clean(),
        Err(_) => {
            // Keep the broken file: the user's tasks may be in it.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Data::default()
        }
    }
}

pub fn save(path: &Path, d: &Data) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Write to another file first, so a power cut doesn't empty the old one.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(d)?)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_place_defaults_to_the_middle() {
        let old: Data = serde_json::from_str(r#"{"widget":true}"#).unwrap();
        assert_eq!((old.widget_x, old.widget_y), (50, 50));
        let odd: Data = serde_json::from_str(r#"{"widget_x":200}"#).unwrap();
        assert_eq!(odd.clean().widget_x, 100);
        let size = |s: &str| serde_json::from_str::<Data>(&format!(r#"{{"size":"{s}"}}"#)).unwrap().size;
        assert_eq!((old.size, size("XS"), size("XL")), (Size::M, Size::XS, Size::M));
    }

    #[test]
    fn keeps_data_and_survives_damage() {
        let dir = std::env::temp_dir().join(format!("holm-test-{}", std::process::id()));
        let file = dir.join("pulau.json");
        let mut d = Data::default();
        d.tasks.push(Task { text: "Buy coffee".into(), done: false });
        d.shelve((0..30).map(|i| PathBuf::from(format!("{i}.txt"))));
        d.shelve([PathBuf::from("10.txt")]);
        assert_eq!((d.shelf.len(), d.shelf[0].to_str()), (MAX_SHELF, Some("10.txt")));
        d.theme = Theme::Auto;
        d.wallpaper = Some(OldWallpaper { position: 4, files: vec![("m".into(), "C:\\a.jpg".into())] });
        save(&file, &d).unwrap();
        assert_eq!(load(&file), d);
        std::fs::write(&file, br#"{"x": 9.0, "new": 1}"#).unwrap();
        assert_eq!(load(&file).x, 1.0);
        std::fs::write(&file, b"{broken").unwrap();
        assert_eq!(load(&file), Data::default());
        assert!(dir.join("pulau.broken.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn adopts_the_old_name_and_theme() {
        let dir = std::env::temp_dir().join(format!("holm-move-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Pulau")).unwrap();
        let old = br#"{"theme":"Diorama","notify_volume":true,"tasks":[{"text":"Pay rent","done":false}]}"#;
        std::fs::write(dir.join("Pulau/pulau.json"), old).unwrap();
        let new = dir.join("Holm/holm.json");
        let d = load_or_adopt(&new);
        assert_eq!((d.theme, d.tasks[0].text.as_str()), (Theme::Solid, "Pay rent"));
        assert_eq!(load(&new), d);
        std::fs::remove_file(&new).unwrap();
        std::fs::create_dir_all(dir.join("Nangkring")).unwrap();
        std::fs::write(dir.join("Nangkring/nangkring.json"), br#"{"phone":true,"opacity":20,"lyrics":true}"#).unwrap();
        let d = load_or_adopt(&new);
        assert_eq!((d.opacity, d.lyrics, d.tasks.len()), (20, true, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_the_old_indonesian_values() {
        for (theme, speed, idle, sound, want) in [
            ("Hitam", "Instan", "Jam", "Senyap", (Theme::Solid, Speed::Instant, Idle::Clock, Sound::Silent)),
            ("Kaca", "Cepat", "Sembunyi", "Nada", (Theme::Glass, Speed::Fast, Idle::Hidden, Sound::Chime)),
            ("Senja", "Santai", "Mata", "Adzan", (Theme::Sunset, Speed::Relaxed, Idle::Eyes, Sound::Adhan)),
            ("Otomatis", "Cepat", "Minimal", "Nada", (Theme::Auto, Speed::Fast, Idle::Minimal, Sound::Chime)),
        ] {
            let old = format!(r#"{{"theme":"{theme}","speed":"{speed}","idle":"{idle}","sound":"{sound}"}}"#);
            let d: Data = serde_json::from_str(&old).unwrap();
            assert_eq!((d.theme, d.speed, d.idle, d.sound), want);
            assert_eq!(serde_json::from_str::<Data>(&serde_json::to_string(&d).unwrap()).unwrap(), d);
        }
    }

    #[test]
    fn tabs_keep_their_order() {
        let mut d: Data = serde_json::from_str(r#"{"order":["Tasks","Today","Tasks"],"off":["Tasks"]}"#).unwrap();
        d = d.clean();
        assert_eq!((d.order.len(), &d.order[..3]), (Page::ALL.len(), &[Page::Tasks, Page::Today, Page::Music][..]));
        assert_eq!(d.tabs().next(), Some(Page::Today));
        assert!(d.move_page(Page::Music, 0) && !d.move_page(Page::Music, 0));
        assert!(d.move_page(Page::Today, 99));
        assert_eq!((d.tabs().next(), d.order[1], d.order[7], d.order.len()), (Some(Page::Music), Page::Tasks, Page::Today, 8));
    }

    #[test]
    fn one_tab_always_stays() {
        let mut d = Data::default();
        for p in Page::ALL {
            d.toggle_page(p);
        }
        assert_eq!(Page::ALL.iter().filter(|p| d.on(**p)).count(), 1);
    }
}
