//! Glass theme: copy the screen area behind the island, shrink it, then blur it.
//! The copy stays in memory and is overwritten every time.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// One pixel of the copy stands for this many screen pixels.
const SHRINK: i32 = 6;

/// Keep a window out of screen captures, so the copy doesn't contain the window itself.
/// false: this Windows can't (before Windows 10 2004), so don't copy the screen.
pub fn exclude(hwnd: HWND, on: bool) -> bool {
    unsafe {
        let want = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        let mut got = 0;
        SetWindowDisplayAffinity(hwnd, want).is_ok() && GetWindowDisplayAffinity(hwnd, &mut got).is_ok() && got == want.0
    }
}

pub struct Blur {
    /// The screen area that was copied.
    pub at: (i32, i32, i32, i32),
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

pub fn grab(at: (i32, i32, i32, i32)) -> Option<Blur> {
    let (x, y, w, h) = at;
    let (sw, sh) = ((w / SHRINK).max(4), (h / SHRINK).max(4));
    let mut px = vec![0u8; (sw * sh * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, sw, sh);
        let old = SelectObject(dc, bmp.into());
        SetStretchBltMode(dc, HALFTONE);
        let ok = StretchBlt(dc, 0, 0, sw, sh, Some(screen), x, y, w, h, SRCCOPY).as_bool();
        SelectObject(dc, old);
        let mut info = crate::gfx::dib_info(sw, sh);
        let rows = GetDIBits(dc, bmp, 0, sh as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        if !ok || rows == 0 {
            return None;
        }
    }
    let (w, h) = (sw as usize, sh as usize);
    for _ in 0..2 {
        px = blur(&px, w, h, 4, w * 4);
        px = blur(&px, h, w, w * 4, 4);
    }
    for p in px.chunks_exact_mut(4) {
        p[3] = 255;
    }
    Some(Blur { at, w: w as u32, h: h as u32, px })
}

/// Average of 5 pixels along one direction: `n` pixels `step` apart, for `lines` rows `skip` apart.
fn blur(src: &[u8], n: usize, lines: usize, step: usize, skip: usize) -> Vec<u8> {
    let mut out = src.to_vec();
    for l in 0..lines {
        for i in 0..n {
            for c in 0..3 {
                let sum: u32 = (-2i32..=2).map(|d| {
                    let j = (i as i32 + d).clamp(0, n as i32 - 1) as usize;
                    src[l * skip + j * step + c] as u32
                }).sum();
                out[l * skip + i * step + c] = (sum / 5) as u8;
            }
        }
    }
    out
}
