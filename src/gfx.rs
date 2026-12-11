//! A tiny software renderer: anti-aliased rounded rectangles, lines and text
//! drawn straight into a pixel buffer. Using this instead of a GUI toolkit or
//! a web view is what keeps the app light, and because it is plain Rust the
//! exact same pixels can be produced and checked on any OS.
//!
//! All coordinates passed in are *logical* units; `scale` converts to device
//! pixels (DPI scaling). Pixels are stored as 0x00RRGGBB, which is exactly the
//! memory layout of a 32-bit Windows DIB (B,G,R,X in little-endian bytes).

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

pub type Color = [u8; 4];

pub const fn rgb(hex: u32) -> Color {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

pub fn alpha(c: Color, a: u8) -> Color {
    [c[0], c[1], c[2], ((c[3] as u32 * a as u32) / 255) as u8]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// A program icon: straight (non-premultiplied) ARGB pixels, 0xAARRGGBB.
pub struct Icon {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// Blends color `c` with coverage `cov` into one pixel of an 0x00RRGGBB buffer.
#[inline]
fn blend_px(
    px: &mut [u32],
    w: usize,
    clip: (i32, i32, i32, i32),
    x: i32,
    y: i32,
    c: Color,
    cov: f32,
) {
    if x < clip.0 || x >= clip.2 || y < clip.1 || y >= clip.3 {
        return;
    }
    let a = cov * (c[3] as f32 / 255.0);
    if a <= 0.003 {
        return;
    }
    let i = y as usize * w + x as usize;
    if a >= 0.997 {
        px[i] = pack(c);
        return;
    }
    let d = px[i];
    let (dr, dg, db) = ((d >> 16) & 255, (d >> 8) & 255, d & 255);
    let mix = |s: u8, d: u32| (d as f32 + (s as f32 - d as f32) * a).round() as u32;
    px[i] = (d & 0xff00_0000) | (mix(c[0], dr) << 16) | (mix(c[1], dg) << 8) | mix(c[2], db);
}

// ------------------------------------------------------------------ fonts --

/// Size and placement of one rasterized glyph (device pixels, y up).
#[derive(Clone, Copy)]
pub struct Metrics {
    pub xmin: i32,
    pub ymin: i32,
    pub width: usize,
    pub height: usize,
    pub advance_width: f32,
}

/// Fonts are kept as raw file bytes and parsed lazily, one glyph at a time.
/// (A full font loader would turn every glyph of the font into memory, tens
/// of megabytes; this keeps the cost close to the size of the font files.)
pub struct Fonts {
    regular: Option<Vec<u8>>,
    bold: Option<Vec<u8>>,
    cache: HashMap<(char, u32, bool), (Metrics, Vec<u8>)>,
}

fn read_first(paths: &[String]) -> Option<Vec<u8>> {
    paths
        .iter()
        .find_map(|p| std::fs::read(p).ok())
        .filter(|b| Face::parse(b, 0).is_ok())
}

/// Collects an outline as straight line segments in glyph pixel space.
struct Flatten {
    lines: Vec<((f32, f32), (f32, f32))>,
    s: f32,
    ox: f32,
    top: f32,
    start: (f32, f32),
    cur: (f32, f32),
}

impl Flatten {
    fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.s - self.ox, self.top - y * self.s)
    }
    fn line(&mut self, p: (f32, f32)) {
        self.lines.push((self.cur, p));
        self.cur = p;
    }
}

impl OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cur = self.pt(x, y);
        self.start = self.cur;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.line(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (c, e) = (self.pt(x1, y1), self.pt(x, y));
        let p0 = self.cur;
        let n = 6;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.line((
                u * u * p0.0 + 2.0 * u * t * c.0 + t * t * e.0,
                u * u * p0.1 + 2.0 * u * t * c.1 + t * t * e.1,
            ));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1, c2, e) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        let p0 = self.cur;
        let n = 8;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.line((
                a * p0.0 + b * c1.0 + c * c2.0 + d * e.0,
                a * p0.1 + b * c1.1 + c * c2.1 + d * e.1,
            ));
        }
    }
    fn close(&mut self) {
        let p = self.start;
        if self.cur != p {
            self.line(p);
        }
    }
}

/// Adds one edge to the signed-area accumulation buffer (stride `w + 2`).
fn accumulate(a: &mut [f32], stride: usize, h: usize, p0: (f32, f32), p1: (f32, f32)) {
    if p0.1 == p1.1 {
        return;
    }
    let (dir, p0, p1) = if p0.1 < p1.1 {
        (1.0, p0, p1)
    } else {
        (-1.0, p1, p0)
    };
    let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
    let mut x = p0.0;
    if p0.1 < 0.0 {
        x -= p0.1 * dxdy;
    }
    let maxx = (stride - 2) as f32;
    let y0 = p0.1.max(0.0) as usize;
    for y in y0..h.min(p1.1.ceil().max(0.0) as usize) {
        let row = y * stride;
        let dy = ((y + 1) as f32).min(p1.1) - (y as f32).max(p0.1);
        let xnext = x + dxdy * dy;
        let d = dy * dir;
        let (x0, x1) = if x < xnext { (x, xnext) } else { (xnext, x) };
        let (x0, x1) = (x0.clamp(0.0, maxx), x1.clamp(0.0, maxx));
        let x0f = x0.floor();
        let x0i = x0f as usize;
        let x1c = x1.ceil();
        let x1i = x1c as usize;
        if x1i <= x0i + 1 {
            let xmf = 0.5 * (x0 + x1) - x0f;
            a[row + x0i] += d - d * xmf;
            a[row + x0i + 1] += d * xmf;
        } else {
            let sl = 1.0 / (x1 - x0);
            let x0r = x0 - x0f;
            let a0 = 0.5 * sl * (1.0 - x0r) * (1.0 - x0r);
            let x1r = x1 - x1c + 1.0;
            let am = 0.5 * sl * x1r * x1r;
            a[row + x0i] += d * a0;
            if x1i == x0i + 2 {
                a[row + x0i + 1] += d * (1.0 - a0 - am);
            } else {
                let a1 = sl * (1.5 - x0r);
                a[row + x0i + 1] += d * (a1 - a0);
                for xi in x0i + 2..x1i - 1 {
                    a[row + xi] += d * sl;
                }
                let a2 = a1 + (x1i - x0i - 3) as f32 * sl;
                a[row + x1i - 1] += d * (1.0 - a2 - am);
            }
            a[row + x1i] += d * am;
        }
        x = xnext;
    }
}

fn rasterize(data: &[u8], ch: char, px: f32) -> Option<(Metrics, Vec<u8>)> {
    let face = Face::parse(data, 0).ok()?;
    let s = px / face.units_per_em() as f32;
    let gid = face.glyph_index(ch).unwrap_or(GlyphId(0));
    let advance = face.glyph_hor_advance(gid).unwrap_or(0) as f32 * s;
    let empty = Metrics {
        xmin: 0,
        ymin: 0,
        width: 0,
        height: 0,
        advance_width: advance,
    };
    let Some(bb) = face.glyph_bounding_box(gid) else {
        return Some((empty, Vec::new()));
    };
    let ox = (bb.x_min as f32 * s).floor();
    let oy = (bb.y_min as f32 * s).floor();
    let w = ((bb.x_max as f32 * s).ceil() - ox).max(0.0) as usize;
    let h = ((bb.y_max as f32 * s).ceil() - oy).max(0.0) as usize;
    if w == 0 || h == 0 || w > 400 || h > 400 {
        return Some((empty, Vec::new()));
    }
    let mut fl = Flatten {
        lines: Vec::new(),
        s,
        ox,
        top: oy + h as f32,
        start: (0.0, 0.0),
        cur: (0.0, 0.0),
    };
    face.outline_glyph(gid, &mut fl)?;
    let stride = w + 2;
    let mut acc = vec![0f32; stride * h + 2];
    for (p0, p1) in &fl.lines {
        accumulate(&mut acc, stride, h, *p0, *p1);
    }
    let mut bmp = vec![0u8; w * h];
    for y in 0..h {
        let mut sum = 0.0f32;
        for x in 0..w {
            sum += acc[y * stride + x];
            bmp[y * w + x] = (sum.abs().min(1.0) * 255.0 + 0.5) as u8;
        }
    }
    Some((
        Metrics {
            xmin: ox as i32,
            ymin: oy as i32,
            width: w,
            height: h,
            advance_width: advance,
        },
        bmp,
    ))
}

impl Fonts {
    /// Loads fonts from the operating system at runtime, so nothing is
    /// embedded in the executable. Windows: Segoe UI (Arial as fallback).
    pub fn load() -> Fonts {
        #[cfg(windows)]
        let (reg, bold): (Vec<String>, Vec<String>) = {
            let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
            let f = |n: &str| format!("{dir}\\Fonts\\{n}");
            (
                vec![f("segoeui.ttf"), f("arial.ttf"), f("tahoma.ttf")],
                vec![f("segoeuib.ttf"), f("arialbd.ttf"), f("tahomabd.ttf")],
            )
        };
        #[cfg(not(windows))]
        let (reg, bold): (Vec<String>, Vec<String>) = (
            vec![
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf".into(),
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into(),
            ],
            vec![
                "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf".into(),
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".into(),
            ],
        );
        Fonts {
            regular: read_first(&reg),
            bold: read_first(&bold),
            cache: HashMap::new(),
        }
    }

    fn data(&self, bold: bool) -> Option<&Vec<u8>> {
        if bold {
            self.bold.as_ref().or(self.regular.as_ref())
        } else {
            self.regular.as_ref()
        }
    }

    /// Distance from the top of a text line to its baseline, in pixels.
    fn ascent(&self, bold: bool, px: f32) -> Option<f32> {
        let face = Face::parse(self.data(bold)?, 0).ok()?;
        Some(face.ascender() as f32 * px / face.units_per_em() as f32)
    }

    fn glyph(&mut self, ch: char, px: u32, bold: bool) -> Option<&(Metrics, Vec<u8>)> {
        if !self.cache.contains_key(&(ch, px, bold)) {
            let g = rasterize(self.data(bold)?, ch, px as f32)?;
            // Keep glyph memory bounded. Clearing at a small fixed ceiling is
            // intentionally simple and avoids an allocator-heavy LRU structure.
            if self.cache.len() >= 512 {
                self.cache.clear();
            }
            self.cache.insert((ch, px, bold), g);
        }
        self.cache.get(&(ch, px, bold))
    }
}

// ----------------------------------------------------------------- canvas --

/// Pixel storage can either be owned (headless renderer/tests) or borrowed
/// from the Windows DIB section. Borrowed storage removes the second full-size
/// framebuffer and the frame-by-frame memcpy previously needed by win.rs.
pub enum PixelBuffer {
    Owned(Vec<u32>),
    Borrowed { ptr: NonNull<u32>, len: usize },
}

impl Deref for PixelBuffer {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        match self {
            Self::Owned(v) => v,
            Self::Borrowed { ptr, len } => unsafe {
                std::slice::from_raw_parts(ptr.as_ptr(), *len)
            },
        }
    }
}

impl DerefMut for PixelBuffer {
    fn deref_mut(&mut self) -> &mut [u32] {
        match self {
            Self::Owned(v) => v,
            Self::Borrowed { ptr, len } => unsafe {
                std::slice::from_raw_parts_mut(ptr.as_ptr(), *len)
            },
        }
    }
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub scale: f32,
    pub px: PixelBuffer,
    clip: (i32, i32, i32, i32),
    fonts: Fonts,
}

impl Canvas {
    pub fn new(w: usize, h: usize, scale: f32) -> Canvas {
        Canvas {
            w,
            h,
            scale,
            px: PixelBuffer::Owned(vec![0; w.saturating_mul(h)]),
            clip: (0, 0, w as i32, h as i32),
            fonts: Fonts::load(),
        }
    }

    /// Construct a canvas over a caller-owned pixel buffer.
    ///
    /// # Safety
    /// `pixels` must be valid for `w * h` writable u32 values and must remain
    /// alive and at the same address until this Canvas is dropped.
    pub unsafe fn with_buffer(w: usize, h: usize, scale: f32, pixels: *mut u32) -> Canvas {
        let len = w.saturating_mul(h);
        let ptr = NonNull::new(pixels).expect("Canvas pixel buffer must not be null");
        Canvas {
            w,
            h,
            scale,
            px: PixelBuffer::Borrowed { ptr, len },
            clip: (0, 0, w as i32, h as i32),
            fonts: Fonts::load(),
        }
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        if w != self.w || h != self.h {
            let len = w.saturating_mul(h);
            if let PixelBuffer::Owned(pixels) = &mut self.px {
                pixels.resize(len, 0);
            } else {
                // The Windows host recreates both the DIB and Canvas on resize.
                assert!(
                    self.px.len() >= len,
                    "borrowed Canvas buffer must be recreated on resize"
                );
            }
            self.w = w;
            self.h = h;
        }
        self.clip = (0, 0, w as i32, h as i32);
    }

    pub fn logical_size(&self) -> (f32, f32) {
        (self.w as f32 / self.scale, self.h as f32 / self.scale)
    }

    pub fn set_clip(&mut self, r: Option<Rect>) {
        self.clip = match r {
            None => (0, 0, self.w as i32, self.h as i32),
            Some(r) => (
                ((r.x * self.scale).round() as i32).max(0),
                ((r.y * self.scale).round() as i32).max(0),
                (((r.x + r.w) * self.scale).round() as i32).min(self.w as i32),
                (((r.y + r.h) * self.scale).round() as i32).min(self.h as i32),
            ),
        };
    }

    pub fn clear(&mut self, c: Color) {
        let v = pack(c);
        self.px.iter_mut().for_each(|p| *p = v);
    }

    #[inline]
    fn blend(&mut self, x: i32, y: i32, c: Color, cov: f32) {
        blend_px(&mut self.px, self.w, self.clip, x, y, c, cov);
    }

    pub fn fill_rect(&mut self, r: Rect, c: Color) {
        let s = self.scale;
        let x0 = ((r.x * s).round() as i32).max(self.clip.0);
        let y0 = ((r.y * s).round() as i32).max(self.clip.1);
        let x1 = (((r.x + r.w) * s).round() as i32).min(self.clip.2);
        let y1 = (((r.y + r.h) * s).round() as i32).min(self.clip.3);
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, c, 1.0);
            }
        }
    }

    /// Rounded rectangle with individual corner radii [top-left, top-right,
    /// bottom-right, bottom-left], anti-aliased via a signed-distance field.
    pub fn rrect4(&mut self, r: Rect, radii: [f32; 4], c: Color) {
        self.rrect_core(r, radii, c, c);
    }

    /// Rounded rectangle filled with a top-to-bottom gradient.
    pub fn rrect_grad(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        self.rrect_core(r, [radius; 4], top, bottom);
    }

    fn rrect_core(&mut self, r: Rect, radii: [f32; 4], c0: Color, c1: Color) {
        let s = self.scale;
        let (x0, y0, x1, y1) = (r.x * s, r.y * s, (r.x + r.w) * s, (r.y + r.h) * s);
        let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let (cx, cy) = (x0 + hw, y0 + hh);
        let max_r = hw.min(hh);
        let rad = radii.map(|v| (v * s).min(max_r).max(0.0));
        let flat = c0 == c1;
        let bx0 = (x0.floor() as i32 - 1).max(self.clip.0);
        let by0 = (y0.floor() as i32 - 1).max(self.clip.1);
        let bx1 = (x1.ceil() as i32 + 1).min(self.clip.2);
        let by1 = (y1.ceil() as i32 + 1).min(self.clip.3);
        let span = (y1 - y0).max(1.0);
        for y in by0..by1 {
            let col = if flat {
                c0
            } else {
                let t = ((y as f32 + 0.5 - y0) / span).clamp(0.0, 1.0);
                let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
                [
                    l(c0[0], c1[0]),
                    l(c0[1], c1[1]),
                    l(c0[2], c1[2]),
                    l(c0[3], c1[3]),
                ]
            };
            for x in bx0..bx1 {
                let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let r_here = match (px < 0.0, py < 0.0) {
                    (true, true) => rad[0],
                    (false, true) => rad[1],
                    (false, false) => rad[2],
                    (true, false) => rad[3],
                };
                let qx = px.abs() - (hw - r_here);
                let qy = py.abs() - (hh - r_here);
                let d = if qx <= 0.0 && qy <= 0.0 {
                    qx.max(qy) - r_here
                } else {
                    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0)
                        - r_here
                };
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, col, cov);
                }
            }
        }
    }

    /// Outline of a rounded rectangle, drawn just inside its edge.
    pub fn rrect_stroke(&mut self, r: Rect, radius: f32, thick: f32, c: Color) {
        let s = self.scale;
        let (x0, y0, x1, y1) = (r.x * s, r.y * s, (r.x + r.w) * s, (r.y + r.h) * s);
        let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let (cx, cy) = (x0 + hw, y0 + hh);
        let rad = (radius * s).min(hw.min(hh)).max(0.0);
        let t = thick * s;
        let bx0 = (x0.floor() as i32 - 1).max(self.clip.0);
        let by0 = (y0.floor() as i32 - 1).max(self.clip.1);
        let bx1 = (x1.ceil() as i32 + 1).min(self.clip.2);
        let by1 = (y1.ceil() as i32 + 1).min(self.clip.3);
        for y in by0..by1 {
            for x in bx0..bx1 {
                let (px, py) = ((x as f32 + 0.5 - cx).abs(), (y as f32 + 0.5 - cy).abs());
                let qx = px - (hw - rad);
                let qy = py - (hh - rad);
                if qx < -t - 2.0 && qy < -t - 2.0 {
                    continue; // deep inside: nothing to draw
                }
                let d =
                    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad;
                // coverage of the band  -t <= d <= 0
                let cov = (0.5 - d).clamp(0.0, 1.0) * (d + t + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, c, cov);
                }
            }
        }
    }

    pub fn rrect(&mut self, r: Rect, radius: f32, c: Color) {
        self.rrect4(r, [radius; 4], c);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, rad: f32, c: Color) {
        self.rrect(Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0), rad, c);
    }

    /// Ring (outline circle) of the given thickness.
    pub fn ring(&mut self, cx: f32, cy: f32, rad: f32, thick: f32, c: Color) {
        let s = self.scale;
        let (ccx, ccy, rr, t) = (cx * s, cy * s, rad * s, thick * s);
        let b = ((rr + t).ceil() as i32) + 1;
        for y in (ccy as i32 - b).max(self.clip.1)..(ccy as i32 + b).min(self.clip.3) {
            for x in (ccx as i32 - b).max(self.clip.0)..(ccx as i32 + b).min(self.clip.2) {
                let d = (((x as f32 + 0.5 - ccx).powi(2) + (y as f32 + 0.5 - ccy).powi(2)).sqrt()
                    - rr)
                    .abs();
                let cov = (t / 2.0 + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, c, cov);
                }
            }
        }
    }

    /// Anti-aliased line with round caps.
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, thick: f32, c: Color) {
        let s = self.scale;
        let (ax, ay, bx, by, t) = (x1 * s, y1 * s, x2 * s, y2 * s, thick * s);
        let pad = t / 2.0 + 1.5;
        let (minx, maxx) = (ax.min(bx) - pad, ax.max(bx) + pad);
        let (miny, maxy) = (ay.min(by) - pad, ay.max(by) + pad);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for y in (miny.floor() as i32).max(self.clip.1)..(maxy.ceil() as i32).min(self.clip.3) {
            for x in (minx.floor() as i32).max(self.clip.0)..(maxx.ceil() as i32).min(self.clip.2) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let u = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
                let d = ((px - (ax + u * dx)).powi(2) + (py - (ay + u * dy)).powi(2)).sqrt();
                let cov = (t / 2.0 + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, c, cov);
                }
            }
        }
    }

    /// Filled polygon (logical coordinates), anti-aliased by 4x vertical
    /// sampling with exact horizontal coverage.
    pub fn fill_poly(&mut self, pts: &[(f32, f32)], c: Color) {
        if pts.len() < 3 {
            return;
        }
        let s = self.scale;
        let p: Vec<(f32, f32)> = pts.iter().map(|q| (q.0 * s, q.1 * s)).collect();
        let miny = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor() as i32;
        let maxy = p.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil() as i32;
        let (cx0, cx1) = (self.clip.0, self.clip.2);
        const SS: usize = 4;
        let mut cover = vec![0f32; self.w + 2];
        let mut xs: Vec<f32> = Vec::with_capacity(16);
        for y in miny.max(self.clip.1)..maxy.min(self.clip.3) {
            cover.iter_mut().for_each(|v| *v = 0.0);
            let (mut lo, mut hi) = (i32::MAX, i32::MIN);
            for sub in 0..SS {
                let sy = y as f32 + (sub as f32 + 0.5) / SS as f32;
                xs.clear();
                for i in 0..p.len() {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                        xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
                xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                for pair in xs.chunks(2) {
                    if pair.len() < 2 {
                        continue;
                    }
                    let (xa, xb) = (pair[0].max(cx0 as f32), pair[1].min(cx1 as f32));
                    if xb <= xa {
                        continue;
                    }
                    let (ia, ib) = (xa.floor() as i32, xb.ceil() as i32);
                    lo = lo.min(ia);
                    hi = hi.max(ib);
                    for px in ia..ib {
                        let ov = (xb.min(px as f32 + 1.0) - xa.max(px as f32)).max(0.0);
                        cover[px as usize] += ov / SS as f32;
                    }
                }
            }
            if lo <= hi {
                for px in lo.max(0)..hi.min(self.w as i32) {
                    let cv = cover[px as usize];
                    if cv > 0.0 {
                        self.blend(px, y, c, cv.min(1.0));
                    }
                }
            }
        }
    }

    /// A segment of a ring (donut slice) between angles a0..a1 (radians,
    /// 0 = 3 o'clock, increasing clockwise on screen). Logical coordinates.
    pub fn ring_arc(
        &mut self,
        cx: f32,
        cy: f32,
        r_in: f32,
        r_out: f32,
        a0: f32,
        a1: f32,
        c: Color,
    ) {
        use std::f32::consts::TAU;
        let s = self.scale;
        let (ccx, ccy, ri, ro) = (cx * s, cy * s, r_in * s, r_out * s);
        let span = (a1 - a0).clamp(0.0, TAU);
        let full = span >= TAU - 1e-3;
        let b = ro.ceil() as i32 + 2;
        let (ix, iy) = (ccx as i32, ccy as i32);
        for y in (iy - b).max(self.clip.1)..(iy + b).min(self.clip.3) {
            for x in (ix - b).max(self.clip.0)..(ix + b).min(self.clip.2) {
                let (dx, dy) = (x as f32 + 0.5 - ccx, y as f32 + 0.5 - ccy);
                let r = (dx * dx + dy * dy).sqrt();
                let cov_r = (ro - r + 0.5).clamp(0.0, 1.0) * (r - ri + 0.5).clamp(0.0, 1.0);
                if cov_r <= 0.0 {
                    continue;
                }
                let cov_a = if full {
                    1.0
                } else {
                    let t = (dy.atan2(dx) - a0).rem_euclid(TAU);
                    if t <= span {
                        ((t.min(span - t)) * r + 0.5).clamp(0.0, 1.0)
                    } else {
                        let out = (t - span).min(TAU - t);
                        (0.5 - out * r).clamp(0.0, 1.0)
                    }
                };
                if cov_a > 0.0 {
                    self.blend(x, y, c, cov_r * cov_a);
                }
            }
        }
    }

    /// Stroked arc built from short round-capped lines.
    pub fn arc_stroke(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, thick: f32, c: Color) {
        let steps = (((a1 - a0).abs() * r) / 1.2).ceil().max(4.0) as usize;
        let mut prev = (cx + r * a0.cos(), cy + r * a0.sin());
        for i in 1..=steps {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            let q = (cx + r * a.cos(), cy + r * a.sin());
            self.line(prev.0, prev.1, q.0, q.1, thick, c);
            prev = q;
        }
    }

    /// Draws a program icon scaled into `r` (logical units), smoothly.
    pub fn draw_icon(&mut self, r: Rect, icon: &Icon) {
        if icon.w == 0 || icon.h == 0 {
            return;
        }
        let s = self.scale;
        let (x0, y0, dw, dh) = (r.x * s, r.y * s, r.w * s, r.h * s);
        let (sx, sy) = (icon.w as f32 / dw, icon.h as f32 / dh);
        let tex = |tx: i32, ty: i32| -> [f32; 4] {
            let tx = tx.clamp(0, icon.w as i32 - 1) as usize;
            let ty = ty.clamp(0, icon.h as i32 - 1) as usize;
            let p = icon.px[ty * icon.w + tx];
            let a = (p >> 24) as f32 / 255.0;
            [
                ((p >> 16) & 255) as f32 * a,
                ((p >> 8) & 255) as f32 * a,
                (p & 255) as f32 * a,
                a * 255.0,
            ]
        };
        let bilinear = |u: f32, v: f32| -> [f32; 4] {
            let (fu, fv) = (u - 0.5, v - 0.5);
            let (iu, iv) = (fu.floor(), fv.floor());
            let (du, dv) = (fu - iu, fv - iv);
            let (a, b, c, d) = (
                tex(iu as i32, iv as i32),
                tex(iu as i32 + 1, iv as i32),
                tex(iu as i32, iv as i32 + 1),
                tex(iu as i32 + 1, iv as i32 + 1),
            );
            let mut o = [0f32; 4];
            for k in 0..4 {
                o[k] = (a[k] * (1.0 - du) + b[k] * du) * (1.0 - dv)
                    + (c[k] * (1.0 - du) + d[k] * du) * dv;
            }
            o
        };
        for y in (y0.floor() as i32).max(self.clip.1)..((y0 + dh).ceil() as i32).min(self.clip.3) {
            for x in
                (x0.floor() as i32).max(self.clip.0)..((x0 + dw).ceil() as i32).min(self.clip.2)
            {
                let mut acc = [0f32; 4];
                for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let u = (x as f32 + ox - x0) * sx;
                    let v = (y as f32 + oy - y0) * sy;
                    let t = bilinear(u, v);
                    for k in 0..4 {
                        acc[k] += t[k] * 0.25;
                    }
                }
                let a = acc[3];
                if a < 1.0 {
                    continue;
                }
                // un-premultiply, then blend with the icon's own alpha
                let col = [
                    (acc[0] * 255.0 / a).round().clamp(0.0, 255.0) as u8,
                    (acc[1] * 255.0 / a).round().clamp(0.0, 255.0) as u8,
                    (acc[2] * 255.0 / a).round().clamp(0.0, 255.0) as u8,
                    255,
                ];
                self.blend(x, y, col, a / 255.0);
            }
        }
    }

    /// Makes the buffer ready for a per-pixel-alpha window: every pixel opaque
    /// except the four rounded corners, which get smooth (premultiplied) alpha.
    pub fn round_corners(&mut self, radius: f32) {
        let (w, h) = (self.w, self.h);
        for p in self.px.iter_mut() {
            *p = (*p & 0x00ff_ffff) | 0xff00_0000;
        }
        let r = radius * self.scale;
        if r < 1.0 {
            return;
        }
        let n = r.ceil() as usize + 1;
        for cy in 0..n.min(h) {
            for cx in 0..n.min(w) {
                let (dx, dy) = (r - (cx as f32 + 0.5), r - (cy as f32 + 0.5));
                if dx <= 0.0 || dy <= 0.0 {
                    continue;
                }
                let cov = (0.5 - ((dx * dx + dy * dy).sqrt() - r)).clamp(0.0, 1.0);
                if cov >= 1.0 {
                    continue;
                }
                for (x, y) in [
                    (cx, cy),
                    (w - 1 - cx, cy),
                    (cx, h - 1 - cy),
                    (w - 1 - cx, h - 1 - cy),
                ] {
                    let i = y * w + x;
                    let p = self.px[i];
                    let a = (cov * 255.0).round() as u32;
                    let pm = |v: u32| (v * a + 127) / 255;
                    self.px[i] = (a << 24)
                        | (pm((p >> 16) & 255) << 16)
                        | (pm((p >> 8) & 255) << 8)
                        | pm(p & 255);
                }
            }
        }
    }

    pub fn dashed_hline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        thick: f32,
        dash: f32,
        gap: f32,
        c: Color,
    ) {
        let mut cx = x;
        while cx < x + w {
            let seg = dash.min(x + w - cx);
            self.fill_rect(Rect::new(cx, y - thick / 2.0, seg, thick), c);
            cx += dash + gap;
        }
    }

    // ------------------------------------------------------------- text --

    fn px_size(&self, size: f32) -> u32 {
        ((size * self.scale).round() as u32).max(6)
    }

    /// Width in logical units.
    pub fn text_width(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        let px = self.px_size(size);
        let scale = self.scale;
        let mut w = 0.0;
        for ch in s.chars() {
            if let Some((m, _)) = self.fonts.glyph(ch, px, bold) {
                w += m.advance_width;
            }
        }
        w / scale
    }

    /// Draws text with its top at `y`. Returns the width drawn (logical).
    pub fn text(&mut self, x: f32, y: f32, s: &str, size: f32, bold: bool, c: Color) -> f32 {
        let px_size = self.px_size(size);
        let scale = self.scale;
        let ascent = self
            .fonts
            .ascent(bold, px_size as f32)
            .unwrap_or(px_size as f32 * 0.8);
        let base = y * scale + ascent;
        let mut pen = x * scale;
        let Canvas {
            px, w, clip, fonts, ..
        } = self;
        for ch in s.chars() {
            let Some((m, bmp)) = fonts.glyph(ch, px_size, bold) else {
                continue;
            };
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (base - m.height as f32 - m.ymin as f32).round() as i32;
            for row in 0..m.height {
                for col in 0..m.width {
                    let cov = bmp[row * m.width + col];
                    if cov > 0 {
                        blend_px(
                            px,
                            *w,
                            *clip,
                            gx + col as i32,
                            gy + row as i32,
                            c,
                            cov as f32 / 255.0,
                        );
                    }
                }
            }
            pen += m.advance_width;
        }
        (pen - x * scale) / scale
    }

    pub fn text_right(&mut self, right: f32, y: f32, s: &str, size: f32, bold: bool, c: Color) {
        let w = self.text_width(s, size, bold);
        self.text(right - w, y, s, size, bold, c);
    }

    pub fn text_center(&mut self, cx: f32, y: f32, s: &str, size: f32, bold: bool, c: Color) {
        let w = self.text_width(s, size, bold);
        self.text(cx - w / 2.0, y, s, size, bold, c);
    }

    /// Shortens `s` with "..." so it fits in `max_w` logical units.
    pub fn fit(&mut self, s: &str, max_w: f32, size: f32, bold: bool) -> String {
        if self.text_width(s, size, bold) <= max_w {
            return s.to_string();
        }
        let mut out: Vec<char> = s.chars().collect();
        while !out.is_empty() {
            out.pop();
            let t: String = out.iter().collect::<String>() + "...";
            if self.text_width(&t, size, bold) <= max_w {
                return t;
            }
        }
        String::new()
    }

    /// Dumps the buffer as a binary PPM (used by the headless snapshot test).
    #[allow(dead_code)]
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.w, self.h).into_bytes();
        for p in self.px.iter() {
            out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
        }
        out
    }
}

#[inline]
fn pack(c: Color) -> u32 {
    ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_and_text_draw() {
        let mut c = Canvas::new(200, 100, 1.0);
        c.clear(rgb(0xffffff));
        c.rrect(Rect::new(10.0, 10.0, 80.0, 40.0), 8.0, rgb(0x0a84ff));
        assert_eq!(c.px[30 * 200 + 50], 0x000a84ff);
        assert_eq!(c.px[10 * 200 + 10], 0x00ffffff); // rounded corner stays white
        let w = c.text(100.0, 10.0, "Hello", 14.0, true, rgb(0));
        assert!(w > 20.0, "text should have measurable width, got {w}");
        assert!(c.px.iter().any(|&p| p == 0));
    }

    #[test]
    fn clip_is_respected() {
        let mut c = Canvas::new(50, 50, 1.0);
        c.clear(rgb(0xffffff));
        c.set_clip(Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
        c.fill_rect(Rect::new(0.0, 0.0, 50.0, 50.0), rgb(0));
        assert_eq!(c.px[40 * 50 + 40], 0x00ffffff);
        assert_eq!(c.px[5 * 50 + 5], 0);
    }

    #[test]
    fn fit_truncates() {
        let mut c = Canvas::new(10, 10, 1.0);
        let s = c.fit("a very long application name indeed", 80.0, 13.0, false);
        assert!(s.ends_with("...") && c.text_width(&s, 13.0, false) <= 80.0);
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;

    #[test]
    fn polygon_and_arc() {
        let mut c = Canvas::new(100, 100, 1.0);
        c.clear(rgb(0xffffff));
        c.fill_poly(&[(10.0, 10.0), (60.0, 10.0), (35.0, 60.0)], rgb(0));
        assert_eq!(c.px[20 * 100 + 35], 0, "inside triangle");
        assert_eq!(c.px[80 * 100 + 80], 0x00ffffff, "outside triangle");
        c.ring_arc(
            50.0,
            50.0,
            20.0,
            30.0,
            0.0,
            std::f32::consts::PI,
            rgb(0xff0000),
        );
        assert_eq!(
            c.px[75 * 100 + 50],
            0x00ff0000,
            "bottom half of the ring (y grows downward)"
        );
        assert_ne!(c.px[25 * 100 + 50], 0x00ff0000, "top half stays empty");
    }

    #[test]
    fn corners_become_transparent() {
        let mut c = Canvas::new(60, 60, 1.0);
        c.clear(rgb(0x336699));
        c.round_corners(12.0);
        assert_eq!(c.px[0] >> 24, 0, "very corner is see-through");
        assert_eq!(c.px[30 * 60 + 30] >> 24, 255, "middle is opaque");
    }

    #[test]
    fn icon_draws_with_alpha() {
        let mut c = Canvas::new(40, 40, 1.0);
        c.clear(rgb(0xffffff));
        let icon = Icon {
            w: 4,
            h: 4,
            px: vec![0xffff0000; 16],
        };
        c.draw_icon(Rect::new(10.0, 10.0, 20.0, 20.0), &icon);
        assert_eq!(c.px[20 * 40 + 20], 0x00ff0000);
        assert_eq!(c.px[2 * 40 + 2], 0x00ffffff);
    }
}
