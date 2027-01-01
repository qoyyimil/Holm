//! The song that is playing, through Windows' built-in media controls (GSMTC).
//! On a thread of its own, because a stuck player can make the calls slow.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use crate::post::{News, Post};
use crate::wait::{settle, wait as wait_for};
use windows::core::{Interface, Result, RuntimeType};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Props,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStream};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows_future::IAsyncOperation;

pub const ART: u32 = 256;
const MAX_ART_BYTES: u64 = 8 << 20;
const TIMEOUT: Duration = Duration::from_secs(2);

pub enum Cmd {
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Windows reports that something changed; true when the list of players changed.
    Changed(bool),
}

#[derive(Clone, Default)]
pub struct Media {
    pub present: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_seek: bool,
    /// 100 ns ticks, as they come from Windows.
    pub pos: i64,
    pub end: i64,
    pub updated: i64,
    pub art: Option<Arc<Art>>,
}

impl Media {
    pub fn key(&self) -> String {
        format!("{}\n{}\n{}", self.app, self.title, self.artist)
    }
    pub fn browser(&self) -> bool {
        ["Chrome", "Edge", "Firefox", "Brave", "Opera"].contains(&self.app.as_str())
    }
}

pub struct Art {
    /// ART x ART pixels, PBGRA.
    pub px: Vec<u8>,
    pub accent: (f32, f32, f32),
}

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> {
    wait_for(op, TIMEOUT)
}

/// A subscription to one player's news; stops by itself when dropped.
struct Watch(Session, [Option<i64>; 3]);

impl Watch {
    fn new(s: Session, tx: &Sender<Cmd>) -> Self {
        let (a, b, c) = (tx.clone(), tx.clone(), tx.clone());
        let tokens = [
            s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| tell(&a, false))).ok(),
            s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| tell(&b, false))).ok(),
            s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| tell(&c, false))).ok(),
        ];
        Self(s, tokens)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let [a, b, c] = self.1;
        let _ = a.map(|t| self.0.RemoveMediaPropertiesChanged(t));
        let _ = b.map(|t| self.0.RemovePlaybackInfoChanged(t));
        let _ = c.map(|t| self.0.RemoveTimelinePropertiesChanged(t));
    }
}

fn tell(tx: &Sender<Cmd>, list: bool) -> Result<()> {
    let _ = tx.send(Cmd::Changed(list));
    Ok(())
}

fn watch_all(m: &Manager, tx: &Sender<Cmd>) -> Vec<Watch> {
    m.GetSessions().map_or(Vec::new(), |all| all.into_iter().map(|s| Watch::new(s, tx)).collect())
}

pub fn run(rx: Receiver<Cmd>, tx: Sender<Cmd>, post: Post) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut manager: Option<Manager> = None;
    let mut watches = Vec::new();
    let mut track = String::new();
    let mut polls = 0u32;
    let mut art: Option<Arc<Art>> = None;
    loop {
        if manager.is_none() {
            manager = Manager::RequestAsync().and_then(wait).ok();
            if let Some(m) = &manager {
                let (a, b) = (tx.clone(), tx.clone());
                let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| tell(&a, true)));
                let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| tell(&b, true)));
                watches = watch_all(m, &tx);
            }
        }
        let session = manager.as_ref().and_then(pick);
        let mut now = Media::default();
        if let Some((m, props)) = session.as_ref().and_then(|s| read(s).ok()) {
            now = m;
            let key = now.key();
            if key != track {
                track = key;
                polls = 0;
                art = None;
            }
            // The cover often comes later, and some players briefly give the previous
            // song's cover: try until there is one, then read it once more.
            if (art.is_none() && polls < 10) || polls == 4 {
                if let Ok(a) = cover(&props) {
                    art = Some(Arc::new(a));
                }
            }
            polls = polls.saturating_add(1);
            now.art = art.clone();
        }
        // A new song is read a few times for its cover. After that, wait for news from
        // Windows; the read every 15 seconds is only a fallback for players that forget to report.
        let fresh = now.present && (polls < 5 || art.is_none() && polls < 10);
        post.send(News::Media(now));
        let pause = Duration::from_millis(if fresh { 500 } else { 15_000 });
        let act = |cmd| {
            if let Some(s) = &session {
                let _ = send(s, cmd);
            }
        };
        let mut list = false;
        match rx.recv_timeout(pause) {
            Ok(Cmd::Changed(l)) => list = l,
            Ok(cmd) => act(cmd),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // News comes in bursts: collect it first, then read once.
        let until = Instant::now() + Duration::from_millis(80);
        while let Ok(cmd) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            match cmd {
                Cmd::Changed(l) => list |= l,
                cmd => act(cmd),
            }
        }
        if let (true, Some(m)) = (list, &manager) {
            watches = watch_all(m, &tx);
        }
        let _ = &watches;
    }
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Status::Playing)
}

/// The session Windows picks if it is playing, or another session that is.
fn pick(m: &Manager) -> Option<Session> {
    let current = m.GetCurrentSession().ok();
    if current.as_ref().is_some_and(is_playing) {
        return current;
    }
    let playing = m.GetSessions().ok().and_then(|all| all.into_iter().find(is_playing));
    playing.or(current)
}

fn send(s: &Session, cmd: Cmd) -> Result<bool> {
    wait(match cmd {
        Cmd::Toggle => s.TryTogglePlayPauseAsync()?,
        Cmd::Next => s.TrySkipNextAsync()?,
        Cmd::Prev => s.TrySkipPreviousAsync()?,
        Cmd::Changed(_) => return Ok(false),
        Cmd::Seek(secs) => s.TryChangePlaybackPositionAsync((secs * 1e7) as i64)?,
    })
}

fn read(s: &Session) -> Result<(Media, Props)> {
    let props = wait(s.TryGetMediaPropertiesAsync()?)?;
    let info = s.GetPlaybackInfo()?;
    let mut m = Media {
        title: props.Title()?.to_string(),
        artist: props.Artist()?.to_string(),
        album: props.AlbumTitle()?.to_string(),
        app: app_name(&s.SourceAppUserModelId()?.to_string()),
        playing: info.PlaybackStatus()? == Status::Playing,
        ..Default::default()
    };
    m.present = !m.title.is_empty();
    if let Ok(c) = info.Controls() {
        m.can_prev = c.IsPreviousEnabled().unwrap_or(false);
        m.can_next = c.IsNextEnabled().unwrap_or(false);
        m.can_seek = c.IsPlaybackPositionEnabled().unwrap_or(false);
    }
    if let Ok(t) = s.GetTimelineProperties() {
        let ticks = |r: Result<TimeSpan>| r.map_or(0, |t| t.Duration);
        m.pos = ticks(t.Position());
        m.end = ticks(t.EndTime());
        m.updated = t.LastUpdatedTime().map_or(0, |d| d.UniversalTime);
    }
    Ok((m, props))
}

fn app_name(id: &str) -> String {
    let low = id.to_lowercase();
    let known = [
        ("spotify", "Spotify"), ("applemusic", "Apple Music"), ("chrome", "Chrome"), ("msedge", "Edge"),
        ("firefox", "Firefox"), ("308046b0af4a39cb", "Firefox"), ("brave", "Brave"), ("opera", "Opera"),
        ("zunemusic", "Media Player"), ("vlc", "VLC"),
    ];
    if let Some((_, name)) = known.iter().find(|(k, _)| low.contains(k)) {
        return name.to_string();
    }
    let tail = id.rsplit(['!', '\\', '/']).next().unwrap_or(id);
    tail.strip_suffix(".exe").unwrap_or(tail).to_string()
}

fn cover(props: &Props) -> Result<Art> {
    let stream = wait(props.Thumbnail()?.OpenReadAsync()?)?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_ART_BYTES {
        return Err(E_FAIL.into());
    }
    let reader = DataReader::CreateDataReader(&stream.cast::<IRandomAccessStream>()?.GetInputStreamAt(0)?)?;
    let load = reader.LoadAsync(size as u32)?;
    settle(&load, TIMEOUT)?;
    let mut bytes = vec![0u8; load.GetResults()? as usize];
    reader.ReadBytes(&mut bytes)?;
    decode(&bytes)
}

pub fn decode(bytes: &[u8]) -> Result<Art> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = dec.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let side = w.min(h);
        if side == 0 || w.max(h) > 8192 {
            return Err(E_FAIL.into());
        }
        // Crop the middle to a square (YouTube covers are 16:9), then scale down.
        let clip = wic.CreateBitmapClipper()?;
        clip.Initialize(
            &frame,
            &WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 },
        )?;
        let scale = wic.CreateBitmapScaler()?;
        scale.Initialize(&clip, ART, ART, WICBitmapInterpolationModeFant)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&scale, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0u8; (ART * ART * 4) as usize];
        conv.CopyPixels(std::ptr::null(), ART * 4, &mut px)?;
        let accent = accent(&px);
        Ok(Art { px, accent })
    }
}

/// An average weighted toward the most saturated colour, lifted so it reads on black.
pub fn accent(px: &[u8]) -> (f32, f32, f32) {
    let (mut sum, mut total) = ([0f32; 3], 0f32);
    for p in px.chunks_exact(4).step_by(7) {
        let c = [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0];
        let max = c[0].max(c[1]).max(c[2]);
        let weight = (max - c[0].min(c[1]).min(c[2])).powi(2) * max + 1e-6;
        total += weight;
        for i in 0..3 {
            sum[i] += c[i] * weight;
        }
    }
    let max = sum[0].max(sum[1]).max(sum[2]).max(1e-6);
    let f = |v: f32| 0.25 + 0.75 * v / max;
    if total < 0.05 { (0.92, 0.92, 0.94) } else { (f(sum[0]), f(sum[1]), f(sum[2])) }
}
