//! Direct2D to a bitmap with alpha, then to the window through UpdateLayeredWindow.
//! Pixels with alpha 0 pass clicks on to the window below.

use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
use windows_numerics::{Matrix3x2, Vector2};

pub type Rgb = (f32, f32, f32);
// Holm's palette. Slate #3A3F4B is too dark for text on Ink, so secondary text uses `dim`.
/// #F4F1EC
pub const FOAM: Rgb = (0.957, 0.945, 0.925);
/// #111318
pub const INK: Rgb = (0.067, 0.075, 0.094);
/// #FF7A59
pub const EMBER: Rgb = (1.0, 0.478, 0.349);
/// #FFB59A
pub const SHORE: Rgb = (1.0, 0.71, 0.604);
/// #3A3F4B
pub const SLATE: Rgb = (0.227, 0.247, 0.294);
/// White that stays white in light mode; FOAM is drawn as INK there.
pub const PAPER: Rgb = (1.0, 1.0, 1.0);
/// Base of bars and rings: a thin white, so it also shows on glass.
const TRACK: f32 = 0.17;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn has(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    fn round(&self, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT { rect: self.d2d(), radiusX: radius, radiusY: radius }
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A free shape that can be filled many times.
pub type Shape = ID2D1PathGeometry;

/// Where a frame is shown.
pub enum Target {
    /// A layered window at this screen point.
    Layer(HWND, POINT),
    Dc(HDC),
}

/// Where a picture is kept on the graphics side; a new picture replaces the old one.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Art,
    Glass,
    Mirror,
}

pub struct Image<'a> {
    pub slot: Slot,
    /// Changes when its pixels change.
    pub id: u64,
    pub w: u32,
    pub h: u32,
    /// PBGRA.
    pub px: &'a [u8],
}

pub struct Gfx {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    round: ID2D1StrokeStyle,
    formats: HashMap<(u32, bool, bool), IDWriteTextFormat>,
    rt: Option<ID2D1DCRenderTarget>,
    images: HashMap<Slot, (u64, ID2D1Bitmap)>,
    dc: HDC,
    dib: HBITMAP,
    size: (i32, i32),
    /// Multiplied into every colour, to fade the content.
    pub alpha: f32,
    /// Secondary text colour; lighter on glass.
    pub dim: Rgb,
    /// Sunset theme: the main card and whatever is active get a gradient.
    pub sunset: bool,
    /// Light mode: white background, text and thin layers made of Ink.
    pub light: bool,
}

const PBGRA: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

fn matrix(sx: f32, sy: f32, x: f32, y: f32) -> Matrix3x2 {
    Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: x, M32: y }
}

/// A 32-bit picture stored from the top row down.
pub fn dib_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
        ..Default::default()
    }
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self {
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                d2d,
                round,
                formats: HashMap::new(),
                rt: None,
                images: HashMap::new(),
                dc: CreateCompatibleDC(None),
                dib: HBITMAP::default(),
                size: (0, 0),
                alpha: 1.0,
                dim: (0.63, 0.63, 0.66),
                sunset: false,
                light: false,
            })
        }
    }

    fn ensure(&mut self, w: i32, h: i32) -> Result<()> {
        unsafe {
            if w > self.size.0 || h > self.size.1 {
                let (w, h) = (w.max(self.size.0), h.max(self.size.1));
                let mut bits: *mut c_void = std::ptr::null_mut();
                let dib = CreateDIBSection(Some(self.dc), &dib_info(w, h), DIB_RGB_COLORS, &mut bits, None, 0)?;
                SelectObject(self.dc, dib.into());
                let _ = DeleteObject(self.dib.into());
                self.dib = dib;
                self.size = (w, h);
            }
            if self.rt.is_none() {
                self.images.clear();
                self.rt = Some(self.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    // No graphics card: the GPU driver isn't loaded into memory, and
                    // the result needn't be copied back to RAM every frame.
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: PBGRA,
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                })?);
            }
        }
        Ok(())
    }

    /// Draw one frame of `w` x `h` pixels and show it.
    pub fn frame(&mut self, to: Target, w: i32, h: i32, scale: f32, draw: impl FnOnce(&mut Gfx)) -> Result<()> {
        self.ensure(w, h)?;
        let Some(rt) = self.rt.clone() else { return Ok(()) };
        unsafe {
            rt.BindDC(self.dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F::default()));
            rt.SetTransform(&matrix(scale, scale, 0.0, 0.0));
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.alpha = 1.0;
            draw(self);
            if let Err(e) = rt.EndDraw(None, None) {
                // The graphics card was reset: create it again on the next frame.
                self.rt = None;
                return Err(e);
            }
            let (hwnd, at) = match to {
                Target::Layer(hwnd, at) => (hwnd, at),
                Target::Dc(dc) => return BitBlt(dc, 0, 0, w, h, Some(self.dc), 0, 0, SRCCOPY),
            };
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&at),
                Some(&SIZE { cx: w, cy: h }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                }),
                ULW_ALPHA,
            )
        }
    }

    fn with(&self, c: Rgb, a: f32, f: impl FnOnce(&ID2D1DCRenderTarget, &ID2D1SolidColorBrush)) {
        let Some(rt) = &self.rt else { return };
        let c = if self.light && c == FOAM { INK } else { c };
        let color = D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: a * self.alpha };
        if let Ok(b) = unsafe { rt.CreateSolidColorBrush(&color, None) } {
            f(rt, &b);
        }
    }

    /// The accent colour is too pale for text and thin lines on white.
    fn deep(&self, c: Rgb) -> Rgb {
        match c {
            EMBER | SHORE if self.light => (0.72, 0.23, 0.1),
            crate::RED if self.light => (0.78, 0.08, 0.2),
            c => c,
        }
    }

    pub fn paper(&self) -> Rgb {
        if self.light { PAPER } else { INK }
    }

    /// Shrink what `draw` draws toward the point `to`.
    pub fn zoom(&mut self, by: f32, to: (f32, f32), draw: impl FnOnce(&mut Gfx)) {
        let Some(rt) = self.rt.clone() else { return };
        let mut old = Matrix3x2::default();
        unsafe { rt.GetTransform(&mut old) };
        let s = old.M11;
        let rest = 1.0 - by;
        let new = matrix(s * by, s * by, old.M31 + s * to.0 * rest, old.M32 + s * to.1 * rest);
        unsafe { rt.SetTransform(&new) };
        draw(self);
        unsafe { rt.SetTransform(&old) };
    }

    /// The island's shape: attached to the top edge, top corners flaring out by `ear`, bottom corners rounded.
    pub fn outline(&self, r: Rect, ear: f32, radius: f32) -> Option<Shape> {
        let ear = ear.min(r.h * 0.4);
        // The bottom curve starts earlier and gentler than a circle, like corners in macOS.
        let turn = (radius * 1.2).min(r.h - ear).min(r.w / 2.0);
        let (inner, outer) = (ear * 0.45, turn * 0.34);
        let (left, right, low) = (r.x, r.x + r.w, r.y + r.h);
        let at = |x, y| Vector2 { X: x, Y: y };
        let bend = |a, b, c| D2D1_BEZIER_SEGMENT { point1: a, point2: b, point3: c };
        unsafe {
            let g = self.d2d.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            s.BeginFigure(at(left - ear, r.y), D2D1_FIGURE_BEGIN_FILLED);
            s.AddBezier(&bend(at(left - inner, r.y), at(left, r.y + inner), at(left, r.y + ear)));
            s.AddLine(at(left, low - turn));
            s.AddBezier(&bend(at(left, low - outer), at(left + outer, low), at(left + turn, low)));
            s.AddLine(at(right - turn, low));
            s.AddBezier(&bend(at(right - outer, low), at(right, low - outer), at(right, low - turn)));
            s.AddLine(at(right, r.y + ear));
            s.AddBezier(&bend(at(right, r.y + inner), at(right + inner, r.y), at(right + ear, r.y)));
            // Open: the fill stays whole, but the outline doesn't cross the top of the screen.
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            s.Close().ok()?;
            Some(g)
        }
    }

    pub fn wash(&self, shape: &Shape, c: Rgb, a: f32) {
        self.with(c, a, |rt, b| unsafe { rt.FillGeometry(shape, b, None) });
    }

    pub fn edge(&self, shape: &Shape, c: Rgb, a: f32) {
        self.with(c, a, |rt, b| unsafe { rt.DrawGeometry(shape, b, 1.0, None) });
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Rgb, a: f32) {
        self.with(c, a, |rt, b| unsafe { rt.FillRoundedRectangle(&r.round(radius), b) });
    }

    /// A gradient fill from top left to bottom right, or straight down.
    pub fn grad(&self, r: Rect, radius: f32, from: Rgb, to: Rgb, slant: bool) {
        if let (Some(rt), Some(b)) = (&self.rt, self.blend(r, from, to, slant)) {
            unsafe { rt.FillRoundedRectangle(&r.round(radius), &b) };
        }
    }

    fn blend(&self, r: Rect, from: Rgb, to: Rgb, slant: bool) -> Option<ID2D1LinearGradientBrush> {
        let rt = self.rt.as_ref()?;
        let stop = |position, c: Rgb| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: self.alpha } };
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: r.x, Y: r.y },
            endPoint: Vector2 { X: if slant { r.x + r.w } else { r.x }, Y: r.y + r.h },
        };
        unsafe {
            rt.CreateGradientStopCollection(&[stop(0.0, from), stop(1.0, to)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .and_then(|stops| rt.CreateLinearGradientBrush(&line, None, &stops))
                .ok()
        }
    }

    /// The island's background without glass.
    pub fn back(&self, r: Rect, shape: &Shape) {
        // Pure black at the top, to blend with the screen's bezel.
        let top = if self.light { PAPER } else { (0.0, 0.0, 0.0) };
        let low = match (self.sunset, self.light) {
            (true, true) => (1.0, 0.915, 0.875),
            (true, false) => (0.21, 0.085, 0.055),
            _ => self.paper(),
        };
        if let (Some(rt), Some(b)) = (&self.rt, self.blend(r, top, low, false)) {
            unsafe { rt.FillGeometry(shape, &b, None) };
        }
    }

    /// A page's main card.
    pub fn hero(&self, r: Rect, radius: f32) {
        let (top, low) = if self.light { ((1.0, 0.86, 0.79), SHORE) } else { ((0.35, 0.145, 0.105), (0.64, 0.255, 0.155)) };
        if self.sunset { self.grad(r, radius, top, low, false) } else { self.fill(r, radius, FOAM, 0.11) }
    }

    /// Whatever is active; its text is black.
    pub fn hot(&self, r: Rect, radius: f32) {
        if self.sunset { self.grad(r, radius, SHORE, EMBER, true) } else { self.fill(r, radius, EMBER, 1.0) }
    }

    /// Secondary text on top of `hero`.
    pub fn soft(&self) -> Rgb {
        match (self.sunset, self.light) {
            (true, true) => (0.32, 0.17, 0.13),
            (true, false) => (0.97, 0.87, 0.78),
            _ => self.dim,
        }
    }

    pub fn stroke(&self, r: Rect, radius: f32, width: f32, c: Rgb, a: f32) {
        self.with(c, a, |rt, b| unsafe { rt.DrawRoundedRectangle(&r.round(radius), b, width, None) });
    }

    pub fn line(&self, a: (f32, f32), z: (f32, f32), width: f32, c: Rgb) {
        self.with(self.deep(c), 1.0, |rt, b| unsafe {
            rt.DrawLine(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: z.0, Y: z.1 }, b, width, &self.round)
        });
    }

    /// Progress bar, `part` 0..1.
    pub fn bar(&self, r: Rect, part: f32, c: Rgb) {
        self.fill(r, r.h / 2.0, FOAM, TRACK);
        if part > 0.0 {
            self.fill(Rect { w: (r.w * part.min(1.0)).max(r.h), ..r }, r.h / 2.0, c, 1.0);
        }
    }

    /// A pill filled from the left up to `part`; Holm's signature shape.
    pub fn tube(&self, r: Rect, part: f32, c: Rgb, a: f32) {
        self.fill(r, r.h / 2.0, FOAM, 0.08);
        self.clip(Rect { w: r.w * part.clamp(0.0, 1.0), ..r });
        self.fill(r, r.h / 2.0, c, a);
        self.unclip();
    }

    pub fn dot(&self, x: f32, y: f32, r: f32, c: Rgb) {
        self.fill(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r, c, 1.0);
    }

    /// A closed shape from points.
    pub fn shape(&self, pts: &[(f32, f32)]) -> Option<Shape> {
        self.path(pts, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED).ok()
    }

    fn path(&self, pts: &[(f32, f32)], begin: D2D1_FIGURE_BEGIN, end: D2D1_FIGURE_END) -> Result<Shape> {
        let at = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        unsafe {
            let g = self.d2d.CreatePathGeometry()?;
            let s = g.Open()?;
            s.BeginFigure(at(pts[0]), begin);
            for p in &pts[1..] {
                s.AddLine(at(*p));
            }
            s.EndFigure(end);
            s.Close()?;
            Ok(g)
        }
    }

    pub fn poly(&self, pts: &[(f32, f32)], c: Rgb) {
        if let Some(g) = self.shape(pts) {
            self.with(c, 1.0, |rt, b| unsafe {
                rt.FillGeometry(&g, b, None);
                rt.DrawGeometry(&g, b, 1.5, &self.round);
            });
        }
    }

    /// Progress ring, `part` 0..1, starting at 12 o'clock.
    pub fn ring(&self, x: f32, y: f32, r: f32, width: f32, part: f32, c: Rgb) {
        self.stroke(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r, width, FOAM, TRACK);
        let part = part.clamp(0.0, 0.9999);
        if part < 0.002 {
            return;
        }
        // Short lines every 3 degrees: AddArc isn't drawn on Wine, where this is tested.
        let n = (part * 120.0).ceil().max(1.0) as u32;
        let pts: Vec<_> = (0..=n).map(|i| (part * std::f32::consts::TAU * i as f32 / n as f32).sin_cos()).map(|(sin, cos)| (x + r * sin, y - r * cos)).collect();
        if let Ok(g) = self.path(&pts, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN) {
            self.with(c, 1.0, |rt, b| unsafe { rt.DrawGeometry(&g, b, width, &self.round) });
        }
    }

    fn format(&mut self, size: f32, bold: bool, wrap: bool) -> Option<IDWriteTextFormat> {
        let key = (size.to_bits(), bold, wrap);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        let make = || -> Result<IDWriteTextFormat> {
            unsafe {
                let f = self.dwrite.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("id-ID"),
                )?;
                f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
                f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
                let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(
                    &DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 },
                    &dots,
                )?;
                Ok(f)
            }
        };
        let f = make().ok()?;
        self.formats.insert(key, f.clone());
        Some(f)
    }

    fn write(&mut self, s: &str, r: Rect, size: f32, bold: bool, wrap: bool, align: Align, c: Rgb) {
        let Some(f) = self.format(size, bold, wrap) else { return };
        let _ = unsafe {
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })
        };
        let text = HSTRING::from(s);
        self.with(self.deep(c), 1.0, |rt, b| unsafe {
            rt.DrawText(&text, &f, &r.d2d(), b, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL)
        });
    }

    /// One line of text, vertically centred in `r`, cut with an ellipsis.
    pub fn text(&mut self, s: &str, r: Rect, size: f32, bold: bool, align: Align, c: Rgb) {
        self.write(s, r, size, bold, false, align, c);
    }

    /// Several lines of text from the top of `r`.
    pub fn para(&mut self, s: &str, r: Rect, size: f32, bold: bool, c: Rgb) {
        self.write(s, r, size, bold, true, Align::Left, c);
    }

    /// Width of one line of text.
    pub fn measure(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        let Some(f) = self.format(size, bold, false) else { return 0.0 };
        let text: Vec<u16> = s.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = self.dwrite.CreateTextLayout(&text, &f, 4000.0, 100.0).and_then(|l| {
                l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
                l.GetMetrics(&mut m)
            });
        }
        m.widthIncludingTrailingWhitespace
    }

    pub fn image(&mut self, i: Image, r: Rect, radius: f32) {
        if let (Some(b), Some(rt)) = (self.picture(i, r), &self.rt) {
            unsafe { rt.FillRoundedRectangle(&r.round(radius), &b) };
        }
    }

    /// Picture `i` sized to `at`, visible only inside `shape`.
    pub fn glass(&mut self, i: Image, at: Rect, shape: &Shape) {
        if let (Some(b), Some(rt)) = (self.picture(i, at), &self.rt) {
            unsafe { rt.FillGeometry(shape, &b, None) };
        }
    }

    fn picture(&mut self, i: Image, at: Rect) -> Option<ID2D1BitmapBrush> {
        let rt = self.rt.clone()?;
        if i.px.len() < (i.w * i.h * 4) as usize {
            return None;
        }
        unsafe {
            if self.images.get(&i.slot).map(|a| a.0) != Some(i.id) {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: PBGRA,
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let size = D2D_SIZE_U { width: i.w, height: i.h };
                let Ok(b) = rt.CreateBitmap(size, Some(i.px.as_ptr().cast()), i.w * 4, &props) else { return None };
                self.images.insert(i.slot, (i.id, b));
            }
            let Some((_, bmp)) = self.images.get(&i.slot) else { return None };
            rt.CreateBitmapBrush(
                bmp,
                None,
                Some(&D2D1_BRUSH_PROPERTIES {
                    opacity: self.alpha,
                    transform: matrix(at.w / i.w as f32, at.h / i.h as f32, at.x, at.y),
                }),
            )
            .ok()
        }
    }

    pub fn clip(&self, r: Rect) {
        if let Some(rt) = &self.rt {
            unsafe { rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        }
    }

    pub fn unclip(&self) {
        if let Some(rt) = &self.rt {
            unsafe { rt.PopAxisAlignedClip() }
        }
    }
}
