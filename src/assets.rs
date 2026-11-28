//! Assets embedded in the executable (frames, fonts, symbols), decoded once and cached.

use crate::gfx::{self, Gray, Img};
use include_dir::{Dir, include_dir};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

static ASSETS: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/assets");

pub fn bytes(path: &str) -> Option<&'static [u8]> {
    ASSETS.get_file(path).map(|f| f.contents())
}

pub fn exists(path: &str) -> bool {
    ASSETS.get_file(path).is_some()
}

static IMAGES: LazyLock<Mutex<HashMap<String, Arc<Img>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static SCALED: LazyLock<Mutex<HashMap<(String, u32, u32), Arc<Img>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static TINTED: LazyLock<Mutex<HashMap<(String, u32, u32, [u8; 3]), Arc<Img>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static GRAYS: LazyLock<Mutex<HashMap<(String, u32, u32), Arc<Gray>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// An embedded image at its native size.
pub fn image(path: &str) -> Arc<Img> {
    if let Some(i) = IMAGES.lock().unwrap().get(path) {
        return i.clone();
    }
    let img = bytes(path).and_then(gfx::decode).unwrap_or_else(|| gfx::Img::new(1, 1).unwrap());
    let a = Arc::new(img);
    IMAGES.lock().unwrap().insert(path.to_string(), a.clone());
    a
}

/// An embedded image resized to (w, h), cached (frames are reused for every card).
pub fn scaled(path: &str, w: u32, h: u32) -> Arc<Img> {
    let key = (path.to_string(), w, h);
    if let Some(i) = SCALED.lock().unwrap().get(&key) {
        return i.clone();
    }
    let src = image(path);
    let out = Arc::new(gfx::resize(&src, w, h));
    let mut m = SCALED.lock().unwrap();
    if m.len() > 400 {
        m.clear();
    }
    m.insert(key, out.clone());
    out
}

/// An embedded image scaled to (w, h) and recolored to a custom frame color.
pub fn scaled_tinted(path: &str, w: u32, h: u32, rgb: [u8; 3]) -> Arc<Img> {
    let key = (path.to_string(), w, h, rgb);
    if let Some(i) = TINTED.lock().unwrap().get(&key) {
        return i.clone();
    }
    let out = Arc::new(gfx::tint(&scaled(path, w, h), rgb));
    let mut m = TINTED.lock().unwrap();
    if m.len() > 64 {
        m.clear();
    }
    m.insert(key, out.clone());
    out
}

/// An embedded image's luminance×alpha as a gray mask at (w, h).
pub fn gray_scaled(path: &str, w: u32, h: u32) -> Arc<Gray> {
    let key = (path.to_string(), w, h);
    if let Some(i) = GRAYS.lock().unwrap().get(&key) {
        return i.clone();
    }
    let src = image(path);
    let g = gfx::luma_times_alpha(&src);
    let out = Arc::new(if g.w == w && g.h == h { g } else { gfx::resize_gray(&g, w, h) });
    GRAYS.lock().unwrap().insert(key, out.clone());
    out
}
