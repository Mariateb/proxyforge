//! Small image toolkit on top of tiny-skia (premultiplied RGBA) and fast_image_resize.

use fast_image_resize as fr;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

pub type Img = Pixmap;

/// A single-channel 8-bit image (masks).
#[derive(Clone)]
pub struct Gray {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl Gray {
    pub fn new(w: u32, h: u32, v: u8) -> Gray {
        Gray { w, h, data: vec![v; (w * h) as usize] }
    }
    #[inline]
    pub fn get(&self, x: u32, y: u32) -> u8 {
        self.data[(y * self.w + x) as usize]
    }
}

pub fn new_img(w: u32, h: u32) -> Img {
    Pixmap::new(w.max(1), h.max(1)).unwrap()
}

pub fn filled(w: u32, h: u32, rgba: [u8; 4]) -> Img {
    let mut p = new_img(w, h);
    p.fill(tiny_skia::Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]));
    p
}

/// Decode PNG/JPEG/WebP/... into a premultiplied pixmap.
pub fn decode(bytes: &[u8]) -> Option<Img> {
    let im = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(from_rgba(im.width(), im.height(), im.into_raw()))
}

pub fn from_rgba(w: u32, h: u32, mut data: Vec<u8>) -> Img {
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(w.max(1), h.max(1)).unwrap()).unwrap_or_else(|| new_img(w, h))
}

/// Straight (non-premultiplied) RGBA bytes.
pub fn to_rgba(p: &Img) -> Vec<u8> {
    let mut v = p.data().to_vec();
    for px in v.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    v
}

pub fn to_rgb(p: &Img) -> Vec<u8> {
    // composite over black (cards are opaque anyway)
    let mut out = Vec::with_capacity((p.width() * p.height() * 3) as usize);
    for px in p.data().chunks_exact(4) {
        out.extend_from_slice(&px[..3]);
    }
    out
}

fn resizer_opts() -> fr::ResizeOptions {
    fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::Lanczos3)).use_alpha(false)
}

/// High-quality resize (Lanczos3, SIMD).
pub fn resize(src: &Img, w: u32, h: u32) -> Img {
    resize_region(src, 0.0, 0.0, src.width() as f64, src.height() as f64, w, h)
}

/// Resize the region (x, y, rw, rh) of `src` to (w, h).
pub fn resize_region(src: &Img, x: f64, y: f64, rw: f64, rh: f64, w: u32, h: u32) -> Img {
    let (w, h) = (w.max(1), h.max(1));
    let s = fr::images::ImageRef::new(src.width(), src.height(), src.data(), fr::PixelType::U8x4).unwrap();
    let mut d = fr::images::Image::new(w, h, fr::PixelType::U8x4);
    let opts = resizer_opts().crop(x, y, rw.max(0.01), rh.max(0.01));
    let mut r = fr::Resizer::new();
    if r.resize(&s, &mut d, &opts).is_err() {
        return new_img(w, h);
    }
    Pixmap::from_vec(d.into_vec(), tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap()
}

pub fn resize_gray(src: &Gray, w: u32, h: u32) -> Gray {
    let (w, h) = (w.max(1), h.max(1));
    let s = fr::images::ImageRef::new(src.w, src.h, &src.data, fr::PixelType::U8).unwrap();
    let mut d = fr::images::Image::new(w, h, fr::PixelType::U8);
    let mut r = fr::Resizer::new();
    let _ = r.resize(&s, &mut d, &resizer_opts());
    Gray { w, h, data: d.into_vec() }
}

pub fn crop(src: &Img, x: u32, y: u32, w: u32, h: u32) -> Img {
    let mut out = new_img(w, h);
    out.draw_pixmap(-(x as i32), -(y as i32), src.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    out
}

/// Draw `src` over `dst` at (x, y).
pub fn over(dst: &mut Img, src: &Img, x: i32, y: i32) {
    dst.draw_pixmap(x, y, src.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// Multiply every pixel of `img` (premultiplied) by the mask value.
pub fn apply_mask(img: &mut Img, mask: &Gray) {
    let w = img.width().min(mask.w) as usize;
    let h = img.height().min(mask.h) as usize;
    let iw = img.width() as usize;
    let data = img.data_mut();
    for y in 0..h {
        for x in 0..w {
            let m = mask.data[y * mask.w as usize + x] as u32;
            if m == 255 {
                continue;
            }
            let i = (y * iw + x) * 4;
            for c in 0..4 {
                data[i + c] = ((data[i + c] as u32 * m + 127) / 255) as u8;
            }
        }
    }
}

pub fn alpha(img: &Img) -> Gray {
    Gray { w: img.width(), h: img.height(), data: img.data().chunks_exact(4).map(|p| p[3]).collect() }
}

/// Luminance × alpha (how MSE masks with an alpha channel are read).
pub fn luma_times_alpha(img: &Img) -> Gray {
    let data = img
        .data()
        .chunks_exact(4)
        .map(|p| {
            // premultiplied: luminance of premultiplied color == luma * alpha
            ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8
        })
        .collect();
    Gray { w: img.width(), h: img.height(), data }
}

/// A solid-color layer whose alpha is the mask (scaled by `opacity`).
pub fn color_layer(mask: &Gray, rgb: [u8; 3], opacity: f32) -> Img {
    let mut data = Vec::with_capacity((mask.w * mask.h * 4) as usize);
    for &m in &mask.data {
        let a = (m as f32 * opacity).round().clamp(0.0, 255.0) as u32;
        data.push(((rgb[0] as u32 * a + 127) / 255) as u8);
        data.push(((rgb[1] as u32 * a + 127) / 255) as u8);
        data.push(((rgb[2] as u32 * a + 127) / 255) as u8);
        data.push(a as u8);
    }
    Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(mask.w.max(1), mask.h.max(1)).unwrap()).unwrap()
}

/// Fast approximate Gaussian blur (3 box passes).
pub fn blur(g: &Gray, sigma: f32) -> Gray {
    if sigma < 0.5 {
        return g.clone();
    }
    let r = ((sigma * (12.0f32 / 3.0 + 1.0).sqrt() - 1.0) / 2.0).max(1.0).round() as usize;
    let (w, h) = (g.w as usize, g.h as usize);
    let mut a: Vec<f32> = g.data.iter().map(|&v| v as f32).collect();
    let mut b = vec![0f32; w * h];
    for _ in 0..3 {
        box_h(&a, &mut b, w, h, r);
        box_v(&b, &mut a, w, h, r);
    }
    Gray { w: g.w, h: g.h, data: a.iter().map(|v| v.round().clamp(0.0, 255.0) as u8).collect() }
}

fn box_h(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize) {
    let n = (2 * r + 1) as f32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut acc = 0f32;
        for i in 0..=r.min(w - 1) {
            acc += row[i];
        }
        acc += row[0] * r as f32;
        for x in 0..w {
            dst[y * w + x] = acc / n;
            let add = row[(x + r + 1).min(w - 1)];
            let sub = row[x.saturating_sub(r)];
            acc += add - sub;
        }
    }
}

fn box_v(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize) {
    let n = (2 * r + 1) as f32;
    for x in 0..w {
        let mut acc = 0f32;
        for i in 0..=r.min(h - 1) {
            acc += src[i * w + x];
        }
        acc += src[x] * r as f32;
        for y in 0..h {
            dst[y * w + x] = acc / n;
            let add = src[(y + r + 1).min(h - 1) * w + x];
            let sub = src[y.saturating_sub(r) * w + x];
            acc += add - sub;
        }
    }
}

/// Antialiased polygon / rounded rectangle masks.
pub fn polygon_mask(w: u32, h: u32, pts: &[(f32, f32)]) -> Gray {
    let mut p = new_img(w, h);
    let mut pb = PathBuilder::new();
    if let Some(&(x, y)) = pts.first() {
        pb.move_to(x, y);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        pb.close();
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        paint.anti_alias = true;
        p.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    alpha(&p)
}

pub fn rounded_rect_path(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
    pb.close();
    pb.finish()
}

pub fn rounded_rect_mask(w: u32, h: u32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Gray {
    let mut p = new_img(w, h);
    if let Some(path) = rounded_rect_path(x0, y0, x1, y1, r) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        paint.anti_alias = true;
        p.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    alpha(&p)
}

pub fn fill_rect(img: &mut Img, x: f32, y: f32, w: f32, h: f32, rgba: [u8; 4]) {
    if let Some(r) = Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        img.fill_rect(r, &paint, Transform::identity(), None);
    }
}

pub fn stroke_polyline(img: &mut Img, pts: &[(f32, f32)], width: f32, rgba: [u8; 4], close: bool) {
    let mut pb = PathBuilder::new();
    if let Some(&(x, y)) = pts.first() {
        pb.move_to(x, y);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        if close {
            pb.close();
        }
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke { width, ..Default::default() };
        img.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

pub fn line(img: &mut Img, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, rgba: [u8; 4]) {
    stroke_polyline(img, &[(x0, y0), (x1, y1)], width, rgba, false);
}

/// Bounding box of non-transparent pixels.
pub fn bbox(img: &Img) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = (img.width(), img.height());
    let d = img.data();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if d[((y * w + x) * 4 + 3) as usize] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 > x0 { Some((x0, y0, x1, y1)) } else { None }
}

/// Recolor an image to `rgb`, keeping its shading: the frame's typical mid tone becomes
/// exactly `rgb`, darker pixels go toward black and lighter ones toward white.
pub fn tint(src: &Img, rgb: [u8; 3]) -> Img {
    let mut out = src.clone();
    let d = out.data_mut();
    let luma = |r: f32, g: f32, b: f32| 0.299 * r + 0.587 * g + 0.114 * b;
    // reference tone: median luma of the mid-tone pixels (the colored border of a frame)
    let mut hist = [0u32; 256];
    let mut n = 0u32;
    for px in d.chunks_exact(4).step_by(3) {
        let a = px[3] as f32;
        if a < 200.0 {
            continue;
        }
        let l = luma(px[0] as f32, px[1] as f32, px[2] as f32) * 255.0 / a;
        if (20.0..=190.0).contains(&l) {
            hist[l as usize] += 1;
            n += 1;
        }
    }
    let mut lref = 128.0f32;
    if n > 0 {
        let mut acc = 0;
        for (i, c) in hist.iter().enumerate() {
            acc += c;
            if acc * 2 >= n {
                lref = i as f32;
                break;
            }
        }
    }
    let lref = lref.clamp(40.0, 200.0);
    let col = [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32];
    for px in d.chunks_exact_mut(4) {
        let a = px[3] as f32;
        if a == 0.0 {
            continue;
        }
        let k = 255.0 / a;
        let l = luma(px[0] as f32 * k, px[1] as f32 * k, px[2] as f32 * k);
        for c in 0..3 {
            let v = if l <= lref { col[c] * l / lref } else { col[c] + (255.0 - col[c]) * ((l - lref) / (255.0 - lref)) };
            px[c] = (v.clamp(0.0, 255.0) * a / 255.0).round() as u8;
        }
    }
    out
}

/// Brightness, contrast and saturation, each -1..1 (0 = unchanged). For opaque images.
pub fn adjust(img: &mut Img, brightness: f32, contrast: f32, saturation: f32) {
    if brightness == 0.0 && contrast == 0.0 && saturation == 0.0 {
        return;
    }
    let b = brightness.clamp(-1.0, 1.0) * 110.0;
    let c = 1.0 + contrast.clamp(-1.0, 1.0) * if contrast > 0.0 { 1.2 } else { 0.85 };
    let s = 1.0 + saturation.clamp(-1.0, 1.0);
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = (((i as f32 - 128.0) * c + 128.0) + b).clamp(0.0, 255.0) as u8;
    }
    for px in img.data_mut().chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        let (mut r, mut g, mut bl) = (lut[px[0] as usize] as f32, lut[px[1] as usize] as f32, lut[px[2] as usize] as f32);
        if s != 1.0 {
            let l = 0.299 * r + 0.587 * g + 0.114 * bl;
            r = l + (r - l) * s;
            g = l + (g - l) * s;
            bl = l + (bl - l) * s;
        }
        let am = a as f32;
        px[0] = r.clamp(0.0, am) as u8;
        px[1] = g.clamp(0.0, am) as u8;
        px[2] = bl.clamp(0.0, am) as u8;
    }
}

/// The image turned a quarter turn counterclockwise (a sideways layout onto a portrait card).
pub fn rotate_ccw(src: &Img) -> Img {
    let (w, h) = (src.width(), src.height());
    let mut out = new_img(h, w);
    let s = src.data();
    let d = out.data_mut();
    for y in 0..h {
        for x in 0..w {
            // source (x, y) lands at (y, w - 1 - x)
            let si = ((y * w + x) * 4) as usize;
            let di = (((w - 1 - x) * h + y) * 4) as usize;
            d[di..di + 4].copy_from_slice(&s[si..si + 4]);
        }
    }
    out
}

/// Make a rectangle of the image partly transparent: `keep` = 1 leaves it, 0 clears it.
pub fn fade_rect(img: &mut Img, x: f32, y: f32, w: f32, h: f32, keep: f32) {
    let (iw, ih) = (img.width() as i64, img.height() as i64);
    let (x0, y0) = ((x.round() as i64).clamp(0, iw), (y.round() as i64).clamp(0, ih));
    let (x1, y1) = (((x + w).round() as i64).clamp(0, iw), ((y + h).round() as i64).clamp(0, ih));
    let k = keep.clamp(0.0, 1.0);
    let d = img.data_mut();
    for yy in y0..y1 {
        for xx in x0..x1 {
            let i = ((yy * iw + xx) * 4) as usize;
            // premultiplied: scale every channel
            for c in 0..4 {
                d[i + c] = (d[i + c] as f32 * k).round() as u8;
            }
        }
    }
}
