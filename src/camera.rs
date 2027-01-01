//! Camera mirror. The picture only passes through memory: never saved and never sent anywhere.

use crate::post::{News, Post};
use engine::{lang::tr, trf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::core::{Error, Interface, Result, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

/// The mirror's size in the island; the camera picture is cropped to this ratio.
pub const W: usize = 310;
pub const H: usize = 172;

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// A camera opened again must wait until the previous one is fully released.
static ONE: Mutex<()> = Mutex::new(());

/// PBGRA, already flipped left to right.
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// The camera stays on as long as this exists.
#[derive(Default)]
pub struct Camera {
    stop: Arc<AtomicBool>,
}

impl Camera {
    pub fn start(post: Post) -> Self {
        let me = Self::default();
        let stop = me.stop.clone();
        std::thread::spawn(move || {
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(why) = run(&stop, &post) {
                if !stop.load(Relaxed) {
                    post.send(News::Camera(Err(why)));
                }
            }
        });
        me
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

fn run(stop: &AtomicBool, post: &Post) -> std::result::Result<(), String> {
    let mut last = None;
    let tried = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE).and_then(|_| {
            let all = devices()?;
            for (_, device) in &all {
                if stop.load(Relaxed) {
                    break;
                }
                last = watch(device, stop, post).err();
                let _ = device.ShutdownObject();
                if last.is_none() {
                    break;
                }
            }
            Ok(all.len())
        })
    };
    let _ = unsafe { MFShutdown() };
    match (tried, last) {
        (Ok(0), _) => Err(tr("Kameranya nggak ketemu", "No camera found").into()),
        (Err(e), _) | (_, Some(e)) if e.code() == E_ACCESSDENIED => Err(tr("Kamera diblokir di Windows", "Camera is blocked in Windows").into()),
        (Err(e), _) | (_, Some(e)) => Err(trf!("Kamera gagal. Klik lagi.\n{:#010X}", "Camera failed. Retry?\n{:#010X}", e.code().0)),
        _ => Ok(()),
    }
}

/// (name, device). Infrared cameras for Windows Hello go last.
unsafe fn devices() -> Result<Vec<(String, IMFActivate)>> {
    let mut want = None;
    MFCreateAttributes(&mut want, 1)?;
    let want = want.ok_or(Error::from(E_FAIL))?;
    want.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
    let (mut list, mut n) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
    MFEnumDeviceSources(&want, &mut list, &mut n)?;
    let mut all = Vec::new();
    for i in 0..n as usize {
        if let Some(d) = list.add(i).read() {
            let (mut name, mut len) = (PWSTR::null(), 0);
            let _ = d.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut name, &mut len);
            let text = if name.is_null() { String::new() } else { name.to_string().unwrap_or_default() };
            CoTaskMemFree(Some(name.0.cast()));
            all.push((text, d));
        }
    }
    CoTaskMemFree(Some(list.cast()));
    all.sort_by_key(|(name, _)| infrared(name));
    Ok(all)
}

fn infrared(name: &str) -> bool {
    name.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case("ir") || w.eq_ignore_ascii_case("infrared"))
}

unsafe fn watch(device: &IMFActivate, stop: &AtomicBool, post: &Post) -> Result<()> {
    let source: IMFMediaSource = device.ActivateObject()?;
    let mut how = None;
    MFCreateAttributes(&mut how, 1)?;
    let how = how.ok_or(Error::from(E_FAIL))?;
    // The camera gives YUV or MJPG; this makes Windows convert it to RGB.
    how.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
    let reader = MFCreateSourceReaderFromMediaSource(&source, &how)?;
    let mut best: Option<((bool, bool, u64), IMFMediaType)> = None;
    let mut i = 0;
    while let Ok(t) = reader.GetNativeMediaType(STREAM, i) {
        i += 1;
        let (w, h) = size(&t)?;
        let rate = t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
        let fps = (rate >> 32) / (rate & 0xFFFF_FFFF).max(1);
        // The smallest that is still sharp and smooth.
        let rank = (w < 2 * W || h < 2 * H, fps < 20, (w * h) as u64);
        if best.as_ref().is_none_or(|b| rank < b.0) {
            best = Some((rank, t));
        }
    }
    if let Some((_, t)) = best {
        reader.SetCurrentMediaType(STREAM, None, &t)?;
    }
    let rgb = MFCreateMediaType()?;
    rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
    reader.SetCurrentMediaType(STREAM, None, &rgb)?;
    while !stop.load(Relaxed) {
        let (mut flags, mut sample) = (0u32, None);
        reader.ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample))?;
        if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
            return Err(E_FAIL.into());
        }
        if let Some(s) = sample {
            let now = reader.GetCurrentMediaType(STREAM)?;
            let (w, h) = size(&now)?;
            post.send(News::Camera(Ok(picture(&s, w, h, stride(&now, w)?)?)));
        }
    }
    let _ = source.Shutdown();
    Ok(())
}

unsafe fn size(t: &IMFMediaType) -> Result<(usize, usize)> {
    let s = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
    Ok(((s >> 32) as usize, (s & 0xFFFF_FFFF) as usize))
}

/// Distance between rows; negative means the picture is stored bottom up.
unsafe fn stride(t: &IMFMediaType, w: usize) -> Result<i32> {
    // Windows stores it as UINT32, though it is signed.
    t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).or_else(|_| MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, w as u32))
}

unsafe fn picture(s: &IMFSample, w: usize, h: usize, stride: i32) -> Result<Frame> {
    let b = s.ConvertToContiguousBuffer()?;
    let (mut top, mut pitch) = (std::ptr::null_mut(), 0);
    // A 2D buffer knows its own top row and direction. Many cameras give a plain buffer.
    if let Ok(b) = b.cast::<IMF2DBuffer>() {
        b.Lock2D(&mut top, &mut pitch)?;
        let len = b.GetContiguousLength().unwrap_or(0) as usize;
        let out = (len >= w * h * 4).then(|| rows(top, pitch, w, h)).flatten();
        let _ = b.Unlock2D();
        return out.ok_or(MF_E_BUFFERTOOSMALL.into());
    }
    let mut len = 0;
    b.Lock(&mut top, None, Some(&mut len))?;
    let line = stride.unsigned_abs() as usize;
    let first = if stride < 0 { line * h.saturating_sub(1) } else { 0 };
    let out = (len as usize >= line * h).then(|| rows(top.add(first), stride, w, h)).flatten();
    let _ = b.Unlock();
    out.ok_or(MF_E_BUFFERTOOSMALL.into())
}

/// `top` is the top row; the caller guarantees that every row is in memory.
unsafe fn rows(top: *const u8, pitch: i32, w: usize, h: usize) -> Option<Frame> {
    let fits = w >= W && h >= H && pitch.unsigned_abs() as usize >= w * 4;
    fits.then(|| mirror(w, h, |y| std::slice::from_raw_parts(top.offset(y as isize * pitch as isize), w * 4)))
}

/// Crop the middle to W:H, scale it down, and flip it left to right.
fn mirror<'a>(w: usize, h: usize, row: impl Fn(usize) -> &'a [u8]) -> Frame {
    let (cw, ch) = if w * H > h * W { (h * W / H, h) } else { (w, w * H / W) };
    let (x0, y0) = ((w - cw) / 2, (h - ch) / 2);
    let step = (cw / (2 * W)).max(1);
    let (ow, oh) = (cw / step, ch / step);
    let mut px = Vec::with_capacity(ow * oh * 4);
    for y in 0..oh {
        let line = row(y0 + y * step);
        for x in 0..ow {
            let at = (x0 + cw - 1 - x * step) * 4;
            px.extend_from_slice(&[line[at], line[at + 1], line[at + 2], 255]);
        }
    }
    Frame { w: ow as u32, h: oh as u32, px }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flips_and_crops() {
        for (w, h) in [(1920, 1080), (640, 480), (640, 360), (720, 1280)] {
            // Blue = column, green = row, in hundredths.
            let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 100 / w) as u8, (i / w * 100 / h) as u8, 0, 0]).collect();
            let f = mirror(w, h, |y| &px[y * w * 4..][..w * 4]);
            let (fw, fh) = (f.w as usize, f.h as usize);
            assert_eq!(f.px.len(), fw * fh * 4);
            assert!((fw as f32 / fh as f32 - W as f32 / H as f32).abs() < 0.02, "{w}x{h} to {fw}x{fh}");
            let last = &f.px[f.px.len() - 4..];
            assert!(f.px[0] > last[0] && f.px[1] < last[1], "left and right flipped, top and bottom not");
            assert_eq!(f.px[3], 255);
        }
        assert!(infrared("USB2.0 IR UVC WebCam") && !infrared("USB2.0 FHD UVC WebCam") && !infrared("Mirror Cam"));
    }

    #[test]
    fn reads_plain_buffers() {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
            let (w, h) = (640, 360);
            let b = MFCreateMemoryBuffer((w * h * 4) as u32).unwrap();
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None).unwrap();
            // Row brightness falls from the start of memory.
            for (i, c) in std::slice::from_raw_parts_mut(p, w * h * 4).iter_mut().enumerate() {
                *c = (200 - i / (w * 4) * 200 / h) as u8;
            }
            b.Unlock().unwrap();
            b.SetCurrentLength((w * h * 4) as u32).unwrap();
            let s = MFCreateSample().unwrap();
            s.AddBuffer(&b).unwrap();
            for (stride, bright_top) in [(w as i32 * 4, true), (w as i32 * -4, false)] {
                let f = picture(&s, w, h, stride).unwrap();
                assert_eq!(f.px[0] > f.px[f.px.len() - 4], bright_top, "{stride}");
            }
            assert!(picture(&s, w, h * 2, w as i32 * 4).is_err(), "must not read past the end of the buffer");
        }
    }

    /// Only lists them, no camera is turned on: `cargo test lists_cameras -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn lists_cameras() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
            println!("{:?}", devices().unwrap().iter().map(|d| &d.0).collect::<Vec<_>>());
        }
    }
}
