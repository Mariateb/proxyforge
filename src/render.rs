//! Card renderer: M15 frames, art and text composed on the 375 × 523 MSE grid × scale.

use crate::assets;
use crate::gfx::{self, Gray, Img};
use crate::model::{Card, Crop};
use crate::symbols;
use crate::text::{self, FontKind, Run, RunKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

pub const BASE_W: f32 = 375.0;
pub const BASE_H: f32 = 523.0;
pub const PT_TO_PX: f32 = 4.0 / 3.0;
const CORNER_RADIUS: f32 = 18.0;

type BoxF = (f32, f32, f32, f32);

// ---- layout constants (left, top, width, height) ----------------------------
const N_ART: BoxF = (29.0, 59.0, 316.0, 231.0);
const N_NAME: BoxF = (32.0, 28.0, 0.0, 23.0);
const N_COST: (f32, f32, f32) = (346.0, 28.0, 23.0); // right, top, h
const N_TYPE: BoxF = (32.0, 297.0, 310.0, 20.0);
const N_RARITY: (f32, f32, f32) = (345.0, 297.0, 19.0);
const N_TEXT: BoxF = (35.0, 327.0, 304.0, 154.0);
const N_PT_BOX: BoxF = (273.0, 466.0, 81.0, 42.0);
const N_PT_TEXT: BoxF = (286.0, 469.0, 60.0, 28.0);
const N_ORIG_Y: f32 = 55.5;
const FULL_ART: BoxF = (0.0, 0.0, 375.0, 523.0);

const D_ART: BoxF = (-10.0, -5.0, 395.0, 537.0);
const D_NAME: BoxF = (30.0, 294.0, 315.0, 29.0);
const D_TEXT: BoxF = (35.0, 331.0, 303.0, 150.0);
const D_RARITY: (f32, f32, f32) = (347.0, 298.0, 20.0);
const D_ORIG_Y: f32 = 322.0;

// Saga: text on the left, tall art on the right, type line at the bottom.
const S_PANEL: BoxF = (29.0, 57.0, 158.0, 392.0);
const S_ART: BoxF = (190.0, 57.0, 156.0, 392.0);
const S_TYPE: BoxF = (32.0, 457.0, 310.0, 20.0);
const S_RARITY_TOP: f32 = 457.0;
const S_BAR_SRC: (f32, f32) = (289.0, 324.0); // the normal frame's type bar rows
const S_BAR_DST: f32 = 449.0;
// Dungeon: rooms map over the whole body.
const DG_BODY: BoxF = (22.0, 65.0, 331.0, 391.0);

const T_ART_TEXT: BoxF = (29.0, 62.0, 317.0, 289.0);
const T_ART_FULL: BoxF = (29.0, 62.0, 317.0, 363.0);
const T_NAME: BoxF = (30.0, 27.5, 315.0, 23.0);
const T_TYPE_TEXT: BoxF = (32.0, 356.0, 311.0, 20.0);
const T_TYPE_FULL: BoxF = (32.0, 431.0, 311.0, 20.0);
const T_RARITY_RIGHT: f32 = 343.0;
const T_RARITY_TOP_TEXT: f32 = 357.0;
const T_RARITY_TOP_FULL: f32 = 432.0;
const T_TEXT_TEXT: BoxF = (37.0, 388.0, 301.0, 94.0);
const T_ORIG_Y: f32 = 54.5;

struct PwLayout {
    art: BoxF,
    name: BoxF,
    cost_top: f32,
    type3: BoxF,
    type4: BoxF,
    rarity_top3: f32,
    rarity_top4: f32,
    rows3: (f32, f32),
    rows4: (f32, f32),
    orig_y: f32,
}
const PW_TEXT_LEFT: f32 = 69.0;
const PW_TEXT_W: f32 = 272.0;
const PW_COST_RIGHT: f32 = 347.0;
const PW_COST_H: f32 = 23.0;
const PW_RARITY_RIGHT: f32 = 345.0;
const PW_RARITY_H: f32 = 19.0;
const PW_LOYALTY: BoxF = (302.0, 460.0, 60.0, 38.0);
const PW: PwLayout = PwLayout {
    art: (25.0, 52.0, 324.0, 427.5),
    name: (31.0, 21.0, 0.0, 23.0),
    cost_top: 21.0,
    type3: (33.0, 297.5, 304.0, 20.0),
    type4: (33.0, 263.5, 304.0, 20.0),
    rarity_top3: 298.0,
    rarity_top4: 263.0,
    rows3: (328.4, 150.6),
    rows4: (291.6, 187.4),
    orig_y: 50.5,
};
const PW_BL: PwLayout = PwLayout {
    art: (25.0, 52.0, 324.0, 427.5),
    name: (31.0, 19.5, 0.0, 23.0),
    cost_top: 19.5,
    type3: (33.0, 297.5, 304.0, 20.0),
    type4: (33.0, 262.3, 304.0, 20.0),
    rarity_top3: 298.0,
    rarity_top4: 262.0,
    rows3: (328.5, 150.0),
    rows4: (294.0, 184.5),
    orig_y: 49.5,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Corners {
    Black,
    /// Corners filled with this color (the print sheet's background).
    Color([u8; 3]),
    Transparent,
    Square,
}

#[derive(Clone)]
pub struct Opts {
    pub scale: f32,
    pub corners: Corners,
    pub bleed_px: u32,
    /// 0 = stretch the edge, 1 = mirror the edge, 2 = black.
    pub bleed_style: u8,
    pub default_symbol: bool,
    /// Downscale very large art first (faster previews).
    pub art_max: Option<u32>,
    pub folder: Option<PathBuf>,
}

impl Opts {
    pub fn new(scale: f32, folder: Option<PathBuf>) -> Opts {
        Opts { scale, corners: Corners::Black, bleed_px: 0, bleed_style: 0, default_symbol: true, art_max: None, folder }
    }
}

pub struct Rendered {
    pub img: Img,
    /// smallest rules-text size / normal size (1.0 = not shrunk)
    pub text_ratio: f32,
}

// ---- caches -------------------------------------------------------------------
type ArtKey = (PathBuf, u128, u32);
static ART: LazyLock<Mutex<(HashMap<ArtKey, Arc<Img>>, Vec<ArtKey>)>> = LazyLock::new(|| Mutex::new((HashMap::new(), Vec::new())));
static BLENDS: LazyLock<Mutex<HashMap<String, Arc<Img>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static MASKS: LazyLock<Mutex<HashMap<String, Arc<Gray>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static LAYERS: LazyLock<Mutex<HashMap<String, Arc<Img>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn mtime(p: &Path) -> Option<u128> {
    let m = std::fs::metadata(p).ok()?;
    Some(m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() ^ (m.len() as u128))
}

/// Decoded art (optionally shrunk so its long side is at most `max`), cached by path + mtime.
pub fn load_art(path: &Path, max: Option<u32>) -> Option<Arc<Img>> {
    if path.as_os_str().is_empty() || !path.exists() {
        return None;
    }
    let key = (path.to_path_buf(), mtime(path)?, max.unwrap_or(0));
    {
        let g = ART.lock().unwrap();
        if let Some(i) = g.0.get(&key) {
            return Some(i.clone());
        }
    }
    let bytes = std::fs::read(path).ok()?;
    let mut img = gfx::decode(&bytes)?;
    if let Some(m) = max {
        let long = img.width().max(img.height());
        if long > m {
            let k = m as f32 / long as f32;
            img = gfx::resize(&img, (img.width() as f32 * k).round() as u32, (img.height() as f32 * k).round() as u32);
        }
    }
    let a = Arc::new(img);
    let mut g = ART.lock().unwrap();
    g.0.insert(key.clone(), a.clone());
    g.1.push(key);
    while g.1.len() > 40 {
        let old = g.1.remove(0);
        g.0.remove(&old);
    }
    Some(a)
}

/// Native size of an image file without keeping it (for the art info line).
pub fn art_size(path: &Path) -> Option<(u32, u32)> {
    image::image_dimensions(path).ok()
}

/// The crop used when the card has none: centered, or for whole-card pictures with a print
/// bleed, the card inside the bleed (1/8" on every side of a 63 x 88 mm card).
pub fn card_default_crop(card: &Card, img_w: f32, img_h: f32, box_w: f32, box_h: f32) -> Crop {
    if card.full_image && card.image_bleed {
        let (bw, bh) = (3.175 / (63.0 + 6.35), 3.175 / (88.0 + 6.35));
        let inner = Crop { x: bw, y: bh, w: 1.0 - 2.0 * bw, h: 1.0 - 2.0 * bh };
        return fit_crop(inner, img_w, img_h, box_w, box_h);
    }
    default_crop(img_w, img_h, box_w, box_h)
}

pub fn default_crop(img_w: f32, img_h: f32, box_w: f32, box_h: f32) -> Crop {
    let target = box_w / box_h;
    let src = img_w / img_h;
    if src > target {
        let w = target / src;
        Crop { x: (1.0 - w) / 2.0, y: 0.0, w, h: 1.0 }
    } else {
        let h = src / target;
        Crop { x: 0.0, y: (1.0 - h) / 2.0, w: 1.0, h }
    }
}

/// Keep a saved crop usable when the art box changes shape.
pub fn fit_crop(c: Crop, img_w: f32, img_h: f32, box_w: f32, box_h: f32) -> Crop {
    let want = box_w / box_h;
    let have = (c.w * img_w) / (c.h * img_h).max(1e-6);
    if (have / want - 1.0).abs() < 0.02 {
        return c;
    }
    let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
    let (mut w, mut h) = (c.w, c.h);
    if have > want {
        h = c.w * img_w / want / img_h;
        if h > 1.0 {
            h = 1.0;
            w = want * img_h / img_w;
        }
    } else {
        w = c.h * img_h * want / img_w;
        if w > 1.0 {
            w = 1.0;
            h = img_w / want / img_h;
        }
    }
    let x = (cx - w / 2.0).max(0.0).min(1.0 - w);
    let y = (cy - h / 2.0).max(0.0).min(1.0 - h);
    Crop { x, y, w, h }
}

pub fn frame_key(color: &str, land: bool) -> String {
    let mut c = if color.is_empty() { "c".to_string() } else { color.to_lowercase() };
    if land {
        if c == "a" {
            c = "c".into();
        }
        return c + "l";
    }
    c
}

/// Which options make sense for a card's frame look (the editor greys out the rest).
#[derive(Clone, Copy, Debug)]
pub struct Support {
    /// Showcase frame art can replace the standard frame.
    pub skin: bool,
    pub color: bool,
    pub crown: bool,
    pub land: bool,
    pub big_symbol: bool,
    pub inverted: bool,
    pub icon: bool,
}

pub fn support(card: &Card) -> Support {
    let tok = card.token;
    match card.frame.as_str() {
        "planeswalker" => Support { skin: false, color: true, crown: false, land: false, big_symbol: false, inverted: false, icon: true },
        "saga" => Support { skin: true, color: true, crown: true, land: true, big_symbol: false, inverted: true, icon: true },
        "class" | "case" => Support { skin: true, color: true, crown: true, land: false, big_symbol: false, inverted: true, icon: true },
        "battle" => Support { skin: false, color: true, crown: false, land: false, big_symbol: false, inverted: false, icon: true },
        "split" | "room" | "aftermath" => Support { skin: false, color: true, crown: false, land: false, big_symbol: false, inverted: false, icon: false },
        "adventure" | "omen" => Support { skin: true, color: true, crown: true, land: false, big_symbol: false, inverted: true, icon: true },
        "dungeon" => Support { skin: false, color: true, crown: false, land: false, big_symbol: false, inverted: false, icon: false },
        "designation" => Support { skin: false, color: false, crown: false, land: false, big_symbol: false, inverted: false, icon: false },
        _ => Support { skin: !tok, color: true, crown: true, land: !tok, big_symbol: !tok || token_has_text(card), inverted: !tok, icon: true },
    }
}

/// Showcase frame sets: (id, name shown in the editor).
pub const SKINS: [(&str, &str); 5] = [("", "Standard"), ("praetor", "Praetor showcase"), ("snow", "Snow"), ("classic", "Classic shifted"), ("paradox", "Paradox")];

fn skin_white_text(_skin: &str) -> bool {
    false
}

/// Folder of the normal frames: a showcase set, the darker back-face set, or the standard one.
fn normal_folder(cx: &Ctx) -> String {
    let sk = cx.card.skin.trim();
    if !sk.is_empty() && SKINS.iter().any(|(k, _)| *k == sk) && support(cx.card).skin {
        return format!("skins/{sk}");
    }
    if cx.card.inverted { "inverted".into() } else { "frames".into() }
}

pub fn token_has_text(card: &Card) -> bool {
    !card.rules_text.trim().is_empty() || !card.flavor_text.trim().is_empty()
}

pub fn art_box(card: &Card) -> BoxF {
    if card.full_image {
        return FULL_ART;
    }
    match card.frame.as_str() {
        "designation" => D_ART,
        _ if card.borderless => FULL_ART,
        "saga" => S_ART,
        "class" | "case" => C_ART,
        "battle" => B_ART,
        "aftermath" => B_ART,
        "split" | "room" => N_ART,
        "dungeon" => (0.0, 0.0, 0.0, 0.0),
        "planeswalker" => PW.art,
        _ if card.token || card.frame == "token" => {
            if token_has_text(card) {
                T_ART_TEXT
            } else {
                T_ART_FULL
            }
        }
        _ => N_ART,
    }
}

const BASIC_TYPES: [(&str, &str); 6] = [("plains", "W"), ("island", "U"), ("swamp", "B"), ("mountain", "R"), ("forest", "G"), ("wastes", "C")];

pub fn big_symbol_code(card: &Card) -> String {
    let tl = card.type_line.to_lowercase();
    let found: Vec<&str> = BASIC_TYPES.iter().filter(|(n, _)| tl.contains(n)).map(|(_, c)| *c).collect();
    if found.len() == 1 {
        return found[0].into();
    }
    let rt = card.rules_text.replace("{T}", "");
    let mut best: Option<(usize, &str)> = None;
    for c in ["W", "U", "B", "R", "G", "C"] {
        if let Some(i) = rt.find(&format!("{{{c}}}")) {
            if best.map(|(j, _)| i < j).unwrap_or(true) {
                best = Some((i, c));
            }
        }
    }
    best.map(|(_, c)| c.to_string()).or_else(|| found.first().map(|c| c.to_string())).unwrap_or_default()
}

// ---- helpers --------------------------------------------------------------------
struct Ctx<'a> {
    card: &'a Card,
    s: f32,
    w: u32,
    h: u32,
    opts: &'a Opts,
    ratio: f32,
    /// Color of the type line (and default for the rest): white on dark frames.
    ink: [u8; 4],
    /// Name color (None = the look's own color).
    name_ink: Option<[u8; 4]>,
    /// Rules text color.
    text_ink: [u8; 4],
}

fn r(v: f32) -> i32 {
    v.round() as i32
}

fn split_ramp(w: u32, h: u32) -> Gray {
    let mut g = Gray::new(w, h, 0);
    for x in 0..w {
        let t = if w > 1 { x as f32 / (w - 1) as f32 } else { 0.0 };
        let v = if t <= 0.4 {
            0.0
        } else if t >= 0.6 {
            255.0
        } else {
            255.0 * (t - 0.4) / 0.2
        };
        for y in 0..h {
            g.data[(y * w + x) as usize] = v as u8;
        }
    }
    g
}

fn blend(a: &Img, b: &Img) -> Img {
    let mut out = a.clone();
    let mut top = b.clone();
    gfx::apply_mask(&mut top, &split_ramp(a.width(), a.height()));
    // "paste with mask": out = a*(1-m) + b*m
    let m = split_ramp(a.width(), a.height());
    let od = out.data_mut();
    let td = top.data();
    for i in 0..(m.w * m.h) as usize {
        let k = m.data[i] as u32;
        for c in 0..4 {
            let j = i * 4 + c;
            od[j] = (((od[j] as u32 * (255 - k) + 127) / 255) as u8).saturating_add(td[j]);
        }
    }
    out
}

/// One color's layer from an asset folder: a stock frame, or the colorless one recolored
/// when the color is a custom "#RRGGBB".
fn color_asset(folder: &str, suffix: &str, color: &str, land: bool, w: u32, h: u32) -> Option<Arc<Img>> {
    if let Some(rgb) = crate::model::parse_hex(color) {
        let p = format!("{folder}/{}{suffix}", frame_key("", land));
        let p = if assets::exists(&p) { p } else { format!("{folder}/c{suffix}") };
        return assets::exists(&p).then(|| assets::scaled_tinted(&p, w, h, rgb));
    }
    let p = format!("{folder}/{}{suffix}", frame_key(color, land));
    assets::exists(&p).then(|| assets::scaled(&p, w, h))
}

fn blend_cached(key: String, a: &Img, b: &Img) -> Arc<Img> {
    if let Some(i) = BLENDS.lock().unwrap().get(&key) {
        return i.clone();
    }
    let out = Arc::new(blend(a, b));
    let mut m = BLENDS.lock().unwrap();
    if m.len() > 64 {
        m.clear();
    }
    m.insert(key, out.clone());
    out
}

fn frame_layers(cx: &Ctx, folder: &str, suffix: &str, land_ok: bool) -> Arc<Img> {
    let card = cx.card;
    let land = card.land && land_ok;
    let a = color_asset(folder, suffix, &card.color, land, cx.w, cx.h)
        .or_else(|| color_asset(folder, suffix, &card.color, false, cx.w, cx.h))
        .or_else(|| color_asset(folder, suffix, "C", land, cx.w, cx.h))
        .unwrap_or_else(|| assets::scaled(&format!("{folder}/c{suffix}"), cx.w, cx.h));
    if !card.color2.is_empty() && card.color2 != card.color {
        if let Some(b) = color_asset(folder, suffix, &card.color2, land, cx.w, cx.h).or_else(|| color_asset(folder, suffix, &card.color2, false, cx.w, cx.h)) {
            return blend_cached(format!("{folder}/{suffix}|{}|{}|{land}|{}x{}", card.color, card.color2, cx.w, cx.h), &a, &b);
        }
    }
    a
}

fn placeholder(w: u32, h: u32) -> Img {
    let mut im = gfx::filled(w, h, [60, 64, 72, 255]);
    let step = (w / 30).max(6) as i32;
    let lw = (w / 120).max(1) as f32;
    let mut i = 0;
    while i < (w + h) as i32 {
        gfx::line(&mut im, i as f32, 0.0, (i - h as i32) as f32, h as f32, lw, [70, 75, 84, 255]);
        i += step;
    }
    let size = (h as f32 * 0.07).max(8.0);
    text::draw_anchored(&mut im, FontKind::Name, size, w as f32 / 2.0, h as f32 / 2.0, "Load art", [170, 175, 185, 255], 'm', 'm');
    im
}

fn art(cx: &Ctx, img: &mut Img, b: BoxF, mask: Option<&Gray>) {
    let (l, t, w, h) = b;
    let s = cx.s;
    let (bw, bh) = ((w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32);
    let path = crate::model::resolve_in(cx.opts.folder.as_deref(), &cx.card.art_path);
    let src = if cx.card.art_path.is_empty() { None } else { load_art(&path, cx.opts.art_max) };
    let mut a = match src {
        None => placeholder(bw, bh),
        Some(src) => {
            let (sw, sh) = (src.width() as f32, src.height() as f32);
            let c = cx.card.crop.unwrap_or_else(|| card_default_crop(cx.card, sw, sh, w, h));
            let c = fit_crop(c, sw, sh, w, h);
            gfx::resize_region(&src, (c.x * sw) as f64, (c.y * sh) as f64, (c.w * sw) as f64, (c.h * sh) as f64, bw, bh)
        }
    };
    let c = cx.card;
    gfx::adjust(&mut a, c.art_brightness, c.art_contrast, c.art_saturation);
    if let Some(m) = mask {
        let mm = if m.w == bw && m.h == bh { m.clone() } else { gfx::resize_gray(m, bw, bh) };
        gfx::apply_mask(&mut a, &mm);
    }
    gfx::over(img, &a, r(l * s), r(t * s));
}

fn cost(cx: &Ctx, img: &mut Img, right: f32, top: f32, h: f32) -> f32 {
    cost_of(cx, img, &cx.card.mana_cost, right, top, h, 17.2)
}

/// Mana symbols right-aligned at `right`, centered in (top, h); `sym` is the symbol height.
/// Returns the width used (card units).
fn cost_of(cx: &Ctx, img: &mut Img, mana: &str, right: f32, top: f32, h: f32, sym: f32) -> f32 {
    let codes = symbols::parse_cost(mana);
    if codes.is_empty() {
        return 0.0;
    }
    let s = cx.s;
    let sym_h = (sym * s).round() as u32;
    let gap = 1.4 * s * sym / 17.2;
    let ims: Vec<_> = codes.iter().map(|c| symbols::symbol(c, sym_h, true)).collect();
    let total: f32 = ims.iter().map(|i| i.width() as f32).sum::<f32>() + gap * (ims.len() as f32 - 1.0);
    let mut x = right * s - total;
    let y = (top + (h - sym * 165.0 / 178.0) / 2.0) * s - 0.4 * s;
    for im in &ims {
        gfx::over(img, im, r(x), r(y));
        x += im.width() as f32 + gap;
    }
    total / s
}

fn title(cx: &Ctx, img: &mut Img, b: BoxF, cost_w: f32, cost_right: f32) {
    let (l, t, _, h) = b;
    let l = l + transform_node(cx, img, t - N_NAME.1);
    let s = cx.s;
    let right = cost_right - cost_w - if cost_w > 0.0 { 6.0 } else { 4.0 };
    let width = (right - l) * s;
    let start = nz(cx.card.name_size, 16.0) * PT_TO_PX * s;
    let name = text::smart_quotes(&cx.card.name);
    let size = text::fit_single_line(&name, FontKind::Name, width, start, 4.0);
    let base = (t + h / 2.0) * s + 0.355 * size;
    if cx.card.token {
        // token touch on other looks: the name centered in the title bar
        let tw = text::width(FontKind::Name, size, &name);
        let x = (l * s + (width - tw) / 2.0).max(l * s);
        text::draw(img, FontKind::Name, size, x, base, &name, cx.name_ink.unwrap_or(cx.ink));
        return;
    }
    text::draw(img, FontKind::Name, size, l * s, base, &name, cx.name_ink.unwrap_or(cx.ink));
}

/// Transform symbol at the left end of the title bar, built like the printed ones: the
/// colored node behind, then a disc, a white rim and the icon (Magic Set Editor's layers).
/// `dy` moves it for title bars higher or lower than the normal frame's. Returns the room it takes.
fn transform_node(cx: &Ctx, img: &mut Img, dy: f32) -> f32 {
    let icon = cx.card.transform_icon.trim();
    if icon.is_empty() || !support(cx.card).icon {
        return 0.0;
    }
    let s = cx.s;
    let oy = r(dy * s);
    // the colored node that joins the symbol to the title bar
    let modal = icon.starts_with("modal");
    let folder = if modal { "dfc/nodes/modal" } else { "dfc/nodes" };
    let px = (80.0 * s).round() as u32;
    let node = color_asset(folder, ".png", &cx.card.color, false, px, px).unwrap_or_else(|| assets::scaled(&format!("{folder}/c.png"), px, px));
    if !modal {
        gfx::over(img, &assets::scaled("dfc/nodes/shadow.png", px, px), 0, oy);
    }
    gfx::over(img, &node, 0, oy);
    // the symbol: 43 x 43 at (13, 19) on the normal frame
    let sz = (43.0 * s).round().max(4.0) as u32;
    let (x0, y0) = (r(13.0 * s), r((19.0 + dy) * s));
    let kind = if icon == "modal_front" { "modal_front" } else if icon == "modal_back" { "modal_back" } else { "normal" };
    let disc = if kind == "normal" {
        Some(assets::scaled("dfc/sym/bg_black.png", sz, sz))
    } else {
        color_asset(&format!("dfc/sym/{kind}"), ".png", &cx.card.color, false, sz, sz)
    };
    if let Some(d) = disc {
        gfx::over(img, &d, x0, y0);
    }
    let rim = assets::scaled(&format!("dfc/sym/rim_{kind}.png"), sz, sz);
    gfx::over(img, &gfx::color_layer(&gfx::alpha(&rim), [238, 238, 236], 1.0), x0, y0);
    let path = format!("dfc/icons/{icon}.png");
    if assets::exists(&path) {
        let ink = if icon == "modal_front" { [30, 30, 30] } else { [245, 245, 243] };
        let ic = assets::scaled(&path, sz, sz);
        gfx::over(img, &gfx::color_layer(&gfx::alpha(&ic), ink, 1.0), x0, y0);
    }
    if modal { 28.0 } else { 25.0 }
}

fn nz(v: f32, d: f32) -> f32 {
    if v > 0.0 { v } else { d }
}

fn type_line(cx: &Ctx, img: &mut Img, b: BoxF, rarity_w: f32) {
    let (l, t, w, h) = b;
    let s = cx.s;
    let width = (w - rarity_w.max(22.0)) * s;
    let start = nz(cx.card.type_size, 13.0) * PT_TO_PX * s;
    let tl = text::smart_quotes(&cx.card.type_line);
    let size = text::fit_single_line(&tl, FontKind::Name, width, start, 4.0);
    let base = (t + h / 2.0) * s + 0.355 * size;
    text::draw(img, FontKind::Name, size, l * s, base, &tl, cx.ink);
}

static SET_SYMBOLS: LazyLock<Mutex<HashMap<(PathBuf, u128), Option<Arc<Img>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn set_symbol_image(path: &Path) -> Option<Arc<Img>> {
    let key = (path.to_path_buf(), mtime(path)?);
    if let Some(v) = SET_SYMBOLS.lock().unwrap().get(&key) {
        return v.clone();
    }
    let img = std::fs::read(path).ok().and_then(|b| gfx::decode(&b)).map(|im| match gfx::bbox(&im) {
        Some((x0, y0, x1, y1)) => Arc::new(gfx::crop(&im, x0, y0, x1 - x0, y1 - y0)),
        None => Arc::new(im),
    });
    SET_SYMBOLS.lock().unwrap().insert(key, img.clone());
    img
}

fn rarity(cx: &Ctx, img: &mut Img, right: f32, top: f32, h: f32) -> f32 {
    let s = cx.s;
    let card = cx.card;
    let mut sym: Option<Arc<Img>> = None;
    if !card.set_symbol_path.is_empty() {
        let p = crate::model::resolve_in(cx.opts.folder.as_deref(), &card.set_symbol_path);
        sym = set_symbol_image(&p);
    }
    let sym = match sym {
        Some(s) => s,
        None => {
            if !(cx.opts.default_symbol && !card.rarity.is_empty()) {
                return 0.0;
            }
            generic_symbol(&card.rarity, (h * s * 3.0) as u32)
        }
    };
    let mut th = h * s;
    let mut tw = sym.width() as f32 * th / sym.height().max(1) as f32;
    let maxw = 42.0 * s;
    if tw > maxw {
        th = th * maxw / tw;
        tw = maxw;
    }
    let im = gfx::resize(&sym, tw.round() as u32, th.round() as u32);
    gfx::over(img, &im, r(right * s - tw), r(top * s + (h * s - th) / 2.0));
    tw / s + 2.0
}

fn dilate(g: &Gray, rad: u32) -> Gray {
    if rad == 0 {
        return g.clone();
    }
    let (w, h) = (g.w as i32, g.h as i32);
    let rr = rad as i32;
    let mut tmp = Gray::new(g.w, g.h, 0);
    for y in 0..h {
        for x in 0..w {
            let mut m = 0;
            for dx in -rr..=rr {
                let xx = (x + dx).clamp(0, w - 1);
                m = m.max(g.data[(y * w + xx) as usize]);
            }
            tmp.data[(y * w + x) as usize] = m;
        }
    }
    let mut out = Gray::new(g.w, g.h, 0);
    for y in 0..h {
        for x in 0..w {
            let mut m = 0;
            for dy in -rr..=rr {
                let yy = (y + dy).clamp(0, h - 1);
                m = m.max(tmp.data[(yy * w + x) as usize]);
            }
            out.data[(y * w + x) as usize] = m;
        }
    }
    out
}

static GENERIC: LazyLock<Mutex<HashMap<(String, u32), Arc<Img>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Two stacked cards, colored by rarity, for cards without a set symbol image.
pub fn generic_symbol(rar: &str, h: u32) -> Arc<Img> {
    let key = (rar.to_string(), h);
    if let Some(i) = GENERIC.lock().unwrap().get(&key) {
        return i.clone();
    }
    let (top, bottom, outline): ([u8; 3], [u8; 3], [u8; 3]) = match rar {
        "U" => ([222, 232, 238], [120, 138, 150], [0, 0, 0]),
        "R" => ([250, 226, 150], [164, 128, 52], [0, 0, 0]),
        "M" => ([250, 170, 70], [192, 52, 28], [0, 0, 0]),
        "S" => ([214, 170, 232], [104, 52, 140], [0, 0, 0]),
        _ => ([40, 40, 40], [10, 10, 10], [255, 255, 255]),
    };
    let ss = 3u32;
    let hh = h.max(8) * ss;
    let ww = (hh as f32 * 1.05) as u32;
    let card_poly = |cxp: f32, cyp: f32, w: f32, hgt: f32, ang: f32| -> Vec<(f32, f32)> {
        let a = ang.to_radians();
        [(-w / 2.0, -hgt / 2.0), (w / 2.0, -hgt / 2.0), (w / 2.0, hgt / 2.0), (-w / 2.0, hgt / 2.0)]
            .iter()
            .map(|(dx, dy)| (cxp + dx * a.cos() - dy * a.sin(), cyp + dx * a.sin() + dy * a.cos()))
            .collect()
    };
    let (wf, hf) = (ww as f32, hh as f32);
    let back = card_poly(wf * 0.58, hf * 0.47, wf * 0.46, hf * 0.68, 16.0);
    let front = card_poly(wf * 0.42, hf * 0.53, wf * 0.46, hf * 0.68, -10.0);
    let o = (hf * 0.07) as u32;
    let mut union = gfx::polygon_mask(ww, hh, &back);
    let fm = gfx::polygon_mask(ww, hh, &front);
    for (u, f) in union.data.iter_mut().zip(fm.data.iter()) {
        *u = (*u).max(*f);
    }
    let ring_all = dilate(&union, o / 2);
    // gradient fill
    let mut fill = gfx::new_img(ww, hh);
    {
        let d = fill.data_mut();
        for y in 0..hh {
            let t = y as f32 / (hh - 1) as f32;
            let c: Vec<u8> = (0..3).map(|k| (top[k] as f32 + (bottom[k] as f32 - top[k] as f32) * t) as u8).collect();
            for x in 0..ww {
                let i = ((y * ww + x) * 4) as usize;
                d[i] = c[0];
                d[i + 1] = c[1];
                d[i + 2] = c[2];
                d[i + 3] = 255;
            }
        }
    }
    let mut base = gfx::color_layer(&ring_all, outline, 1.0);
    let bm = gfx::polygon_mask(ww, hh, &back);
    let mut body = fill.clone();
    gfx::apply_mask(&mut body, &bm);
    gfx::over(&mut base, &body, 0, 0);
    let ring = dilate(&fm, o / 3);
    gfx::over(&mut base, &gfx::color_layer(&ring, outline, 1.0), 0, 0);
    let mut fr = fill;
    gfx::apply_mask(&mut fr, &fm);
    gfx::over(&mut base, &fr, 0, 0);
    let out = Arc::new(gfx::resize(&base, ww / ss, hh / ss));
    GENERIC.lock().unwrap().insert(key, out.clone());
    out
}

pub fn rules_runs(card: &Card) -> Vec<Run> {
    let mut runs = text::tokenize(&card.rules_text, &card.name, card.auto_italic_reminder, false);
    if !card.flavor_text.trim().is_empty() {
        if !runs.is_empty() {
            runs.push(Run::rule());
        }
        runs.extend(text::tokenize(&card.flavor_text, &card.name, false, true));
    }
    runs
}

fn text_box(cx: &mut Ctx, img: &mut Img, b: BoxF) {
    if cx.card.big_symbol {
        big_symbol_box(cx, img, b);
        return;
    }
    if cx.card.frame == "adventure" || cx.card.frame == "omen" {
        adventure_box(cx, img, b);
        return;
    }
    let (l, t, w, h) = b;
    let s = cx.s;
    let runs = rules_runs(cx.card);
    if runs.is_empty() {
        return;
    }
    let start = nz(cx.card.text_size, 14.0) * PT_TO_PX * s;
    let (size, lines) = text::fit(&runs, w * s, (h - 4.0) * s, start, 6.0 * s);
    cx.ratio = cx.ratio.min(size / start);
    text::draw_lines_ink(img, &lines, l * s, t * s, w * s, h * s, size, cx.card.center_text, cx.text_ink);
}

/// The second half as a card of its own (for drawing it like one).
pub fn half_card(card: &Card) -> Card {
    let h = &card.half;
    let mut c = card.clone();
    c.name = h.name.clone();
    c.original_name.clear();
    c.show_original_name = false;
    c.mana_cost = h.cost.clone();
    c.type_line = if h.type_line.trim().is_empty() { card.type_line.clone() } else { h.type_line.clone() };
    c.rules_text = h.rules.clone();
    c.flavor_text.clear();
    if !h.color.is_empty() {
        c.color = h.color.clone();
        c.color2.clear();
    }
    if !h.art_path.is_empty() {
        c.art_path = h.art_path.clone();
        c.crop = None;
    }
    c.power.clear();
    c.toughness.clear();
    c.loyalty.clear();
    c.legendary = false;
    c.transform_icon.clear();
    c.frame = "normal".into();
    c.half = Default::default();
    c
}

/// Adventure / Omen: the spell on the left page of the text box, the card's own text on the right.
fn adventure_box(cx: &mut Ctx, img: &mut Img, b: BoxF) {
    let (l, t, w, h) = b;
    let s = cx.s;
    let half = half_card(cx.card);
    let lw = w * 0.5 - 4.0;
    let (rl, rw) = (l + w * 0.5 + 4.0, w * 0.5 - 4.0);
    // the left page: tinted in the spell's color, with its own name and type bars
    let tmp = Ctx { card: &half, s, w: cx.w, h: cx.h, opts: cx.opts, ratio: 1.0, ink: cx.ink, name_ink: cx.name_ink, text_ink: cx.text_ink };
    let hf = frame_layers(&tmp, &normal_folder(&tmp), "card.jpg", false);
    let edge = {
        let d = hf.data();
        let i = (((200.0 * s) as u32 * hf.width() + (26.0 * s) as u32) * 4) as usize;
        [d[i], d[i + 1], d[i + 2], 255]
    };
    let (px, py, pw, ph) = (l - 3.0, t - 4.0, lw + 5.0, h + 6.0);
    gfx::fill_rect(img, px * s, py * s, pw * s, ph * s, [edge[0], edge[1], edge[2], 70]);
    gfx::stroke_polyline(img, &[(px * s, py * s), ((px + pw) * s, py * s), ((px + pw) * s, (py + ph) * s), (px * s, (py + ph) * s)], 2.2 * s, edge, true);
    let bar = bar_texture(&hf, s, (60.0, 30.0, 300.0, 50.0));
    let bar_h = 15.0;
    let mut y = t - 1.0;
    for (k, label) in [half.name.as_str(), half.type_line.as_str()].iter().enumerate() {
        let band = gfx::resize(&bar, ((lw + 1.0) * s).round().max(1.0) as u32, (bar_h * s).round().max(1.0) as u32);
        gfx::over(img, &band, r((l - 1.0) * s), r(y * s));
        gfx::stroke_polyline(img, &[((l - 1.0) * s, y * s), ((l + lw) * s, y * s), ((l + lw) * s, (y + bar_h) * s), ((l - 1.0) * s, (y + bar_h) * s)], 1.0 * s, [0, 0, 0, 200], true);
        let cw = if k == 0 { cost_of(&tmp, img, &half.mana_cost, l + lw - 3.0, y, bar_h, 11.0) } else { 0.0 };
        let room = (lw - cw - 9.0) * s;
        let label = text::smart_quotes(label);
        let size = text::fit_single_line(&label, FontKind::Name, room, (if k == 0 { 10.5 } else { 9.0 }) * PT_TO_PX * s, 3.0);
        text::draw_anchored(img, FontKind::Name, size, (l + 3.0) * s, (y + bar_h / 2.0 + 0.4) * s, &label, cx.ink, 'l', 'm');
        y += bar_h + 1.5;
    }
    let start = nz(cx.card.text_size, 14.0) * PT_TO_PX * s;
    let spell = text::tokenize(&half.rules_text, &half.name, cx.card.auto_italic_reminder, false);
    let top = y + 1.0;
    if !spell.is_empty() {
        let (size, lines) = text::fit(&spell, (lw - 4.0) * s, (t + h - top - 2.0) * s, start * 0.86, 5.0 * s);
        cx.ratio = cx.ratio.min(size / start);
        text::draw_lines_ink(img, &lines, (l + 1.0) * s, top * s, (lw - 4.0) * s, (t + h - top) * s, size, false, cx.text_ink);
    }
    // the right page: the card's own rules and flavor
    let runs = rules_runs(cx.card);
    if !runs.is_empty() {
        // stop above the power/toughness box
        let has_pt = !(cx.card.power.trim().is_empty() && cx.card.toughness.trim().is_empty());
        let h = if has_pt { h - 16.0 } else { h };
        let (size, lines) = text::fit(&runs, rw * s, (h - 4.0) * s, start * 0.9, 5.0 * s);
        cx.ratio = cx.ratio.min(size / start);
        text::draw_lines_ink(img, &lines, rl * s, t * s, rw * s, h * s, size, cx.card.center_text, cx.text_ink);
    }
}

fn big_symbol_box(cx: &mut Ctx, img: &mut Img, b: BoxF) {
    let (l, t, w, h) = b;
    let s = cx.s;
    let code = big_symbol_code(cx.card);
    let mut sym_area = h;
    if !cx.card.flavor_text.trim().is_empty() {
        let fl = text::tokenize(&cx.card.flavor_text, &cx.card.name, false, true);
        let start = nz(cx.card.text_size, 14.0) * PT_TO_PX * s;
        let (size, lines) = text::fit(&fl, w * s, h * 0.48 * s, start, 6.0 * s);
        let fh = text::total_height(&lines) / s + 6.0;
        text::draw_lines(img, &lines, l * s, (t + h - fh) * s, w * s, fh * s, size, true);
        sym_area = h - fh;
    }
    if !code.is_empty() {
        let sym_h = 64.0f32.min(sym_area - 14.0);
        let im = symbols::symbol(&code, (sym_h * s).round() as u32, false);
        let x = (l + w / 2.0) * s - im.width() as f32 / 2.0;
        let y = (t + sym_area / 2.0) * s - im.height() as f32 / 2.0;
        gfx::over(img, &im, r(x), r(y));
    }
}

fn pt(cx: &Ctx, img: &mut Img) {
    let card = cx.card;
    if card.power.trim().is_empty() && card.toughness.trim().is_empty() {
        return;
    }
    let s = cx.s;
    let c2 = if card.color2.is_empty() { &card.color } else { &card.color2 };
    let (bl, bt, bw, bh) = N_PT_BOX;
    let (pw_, ph_) = ((bw * s).round() as u32, (bh * s).round() as u32);
    let bx = color_asset("pt", "pt.png", c2, card.land, pw_, ph_)
        .or_else(|| color_asset("pt", "pt.png", c2, false, pw_, ph_))
        .or_else(|| color_asset("pt", "pt.png", &card.color, false, pw_, ph_))
        .unwrap_or_else(|| assets::scaled("pt/cpt.png", pw_, ph_));
    gfx::over(img, &bx, r(bl * s), r(bt * s));
    let t = format!("{}/{}", card.power, card.toughness);
    let (pl, ptop, pw, ph) = N_PT_TEXT;
    let size = text::fit_single_line(&t, FontKind::Name, pw * s, 16.0 * PT_TO_PX * s, 4.0);
    text::draw_anchored(img, FontKind::Name, size, (pl + pw / 2.0) * s, (ptop + ph / 2.0 + 0.5) * s, &t, [0, 0, 0, 255], 'm', 'm');
}

fn crown(cx: &Ctx) -> Option<Arc<Img>> {
    let card = cx.card;
    let a = color_asset("crowns", "crown.png", &card.color, false, cx.w, cx.h)?;
    if !card.color2.is_empty() && card.color2 != card.color {
        if let Some(b) = color_asset("crowns", "crown.png", &card.color2, false, cx.w, cx.h) {
            return Some(blend_cached(format!("crown|{}|{}|{}x{}", card.color, card.color2, cx.w, cx.h), &a, &b));
        }
    }
    Some(a)
}

fn bar_texture(frame: &Img, s: f32, b: (f32, f32, f32, f32)) -> Img {
    let (l, t, rr, bb) = b;
    gfx::crop(frame, (l * s) as u32, (t * s) as u32, ((rr - l) * s) as u32, ((bb - t) * s) as u32)
}

/// The real card's name on a banner hanging under the title bar.
fn original_name(cx: &Ctx, img: &mut Img, y: f32, left: f32, width: f32, texture: Option<Img>) {
    let card = cx.card;
    if !(card.show_original_name && !card.original_name.trim().is_empty()) {
        return;
    }
    if card.original_name.trim().to_lowercase() == card.name.trim().to_lowercase() {
        return;
    }
    let s = cx.s;
    let txt = text::smart_quotes(card.original_name.trim());
    let bh = 17.0;
    let inset = 22.0;
    let (x0, x1) = (left + inset, left + width - inset);
    let slant = 7.0;
    // work in a local region around the banner
    let pad = 6.0 * s;
    let ox = x0 * s - pad;
    let oy = y * s - pad;
    let lw = ((x1 - x0) * s + 2.0 * pad).ceil() as u32;
    let lh = (bh * s + 2.0 * pad + 3.0 * s).ceil() as u32;
    let poly: Vec<(f32, f32)> = vec![(x0 * s - ox, y * s - oy), (x1 * s - ox, y * s - oy), ((x1 - slant) * s - ox, (y + bh) * s - oy), ((x0 + slant) * s - ox, (y + bh) * s - oy)];
    // shadow
    let shp: Vec<(f32, f32)> = poly.iter().map(|(x, y)| (*x, y + 1.5 * s)).collect();
    let sh = gfx::blur(&gfx::polygon_mask(lw, lh, &shp), 1.8 * s);
    let shadow = gfx::color_layer(&sh, [0, 0, 0], 150.0 / 255.0);
    gfx::over(img, &shadow, r(ox), r(oy));
    // fill with the frame's bar texture, darker toward the bottom
    let (bw, bhp) = (((x1 - x0) * s) as u32 + 1, (bh * s) as u32 + 1);
    let mut fill = match texture {
        Some(t) => gfx::resize(&t, bw, bhp),
        None => gfx::filled(bw, bhp, [226, 214, 190, 255]),
    };
    {
        let mut shade = Gray::new(bw, bhp, 0);
        for yy in 0..bhp {
            let v = (255.0 * yy as f32 / (bhp.max(2) - 1) as f32 * 0.22) as u8;
            for xx in 0..bw {
                shade.data[(yy * bw + xx) as usize] = v;
            }
        }
        gfx::over(&mut fill, &gfx::color_layer(&shade, [0, 0, 0], 1.0), 0, 0);
    }
    let mut layer = gfx::new_img(lw, lh);
    gfx::over(&mut layer, &fill, r(x0 * s - ox), r(y * s - oy));
    gfx::apply_mask(&mut layer, &gfx::polygon_mask(lw, lh, &poly));
    gfx::over(img, &layer, r(ox), r(oy));
    let abs: Vec<(f32, f32)> = poly.iter().map(|(x, y)| (x + ox, y + oy)).collect();
    gfx::stroke_polyline(img, &abs, (0.9 * s).round().max(1.0), [25, 20, 15, 255], true);
    // text
    let maxw = (x1 - x0 - 2.0 * slant - 6.0) * s;
    let mut size = 9.6 * PT_TO_PX * s;
    while size > 5.0 * s && text::width(FontKind::Italic, size, &txt) + 0.4 * s > maxw {
        size -= 0.25 * s;
    }
    let cxp = (x0 + x1) / 2.0 * s;
    let cyp = (y + bh / 2.0 + 0.4) * s;
    for dx in [0.0, 0.45 * s] {
        text::draw_anchored(img, FontKind::Italic, size, cxp + dx, cyp, &txt, [18, 14, 10, 255], 'm', 'm');
    }
}

// ---- normal / borderless ----------------------------------------------------------
fn render_normal(cx: &mut Ctx, img: &mut Img) {
    let frame = frame_layers(cx, &normal_folder(cx), "card.jpg", true);
    gfx::over(img, &frame, 0, 0);
    art(cx, img, N_ART, None);
    normal_overlay(cx, img, &frame, true);
}

fn cached_layer(key: String, make: impl FnOnce() -> Img) -> Arc<Img> {
    if let Some(i) = LAYERS.lock().unwrap().get(&key) {
        return i.clone();
    }
    let out = Arc::new(make());
    let mut m = LAYERS.lock().unwrap();
    if m.len() > 64 {
        m.clear();
    }
    m.insert(key, out.clone());
    out
}

fn cached_mask(key: String, make: impl FnOnce() -> Gray) -> Arc<Gray> {
    if let Some(i) = MASKS.lock().unwrap().get(&key) {
        return i.clone();
    }
    let out = Arc::new(make());
    let mut m = MASKS.lock().unwrap();
    if m.len() > 96 {
        m.clear();
    }
    m.insert(key, out.clone());
    out
}

/// Drop shadow under the kept frame parts plus a dark fade at the bottom (for the info line).
fn shadow_and_fade(mask: &Gray, s: f32, strength: f32) -> Img {
    let (w, h) = (mask.w, mask.h);
    let k = s;
    let b = gfx::blur(mask, 4.0 * k);
    let sh = gfx::color_layer(&b, [0, 0, 0], strength);
    let mut out = gfx::new_img(w, h);
    gfx::over(&mut out, &sh, 0, r(2.0 * k));
    let fh = (40.0 * k) as u32;
    let mut fade = Gray::new(w, fh, 0);
    for y in 0..fh {
        let v = (255.0 * y as f32 / (fh.max(2) - 1) as f32 * 0.85) as u8;
        for x in 0..w {
            fade.data[(y * w + x) as usize] = v;
        }
    }
    gfx::over(&mut out, &gfx::color_layer(&fade, [0, 0, 0], 1.0), 0, (h - fh) as i32);
    out
}

fn render_borderless(cx: &mut Ctx, img: &mut Img) {
    art(cx, img, FULL_ART, None);
    let frame = frame_layers(cx, &normal_folder(cx), "card.jpg", true);
    let (w, h, s) = (cx.w, cx.h, cx.s);
    let mask = assets::gray_scaled("borderless/borderless_mask.png", w, h);
    let shadow = cached_layer(format!("blshadow{w}x{h}"), || shadow_and_fade(&mask, s, 0.7));
    let keep = text_keep(cx.card);
    // the parchment of the text box, inside its border
    let tb = (30.0 * s, 323.0 * s, 315.0 * s, 162.0 * s);
    if keep < 1.0 {
        let mut sh = (*shadow).clone();
        gfx::fade_rect(&mut sh, tb.0, tb.1, tb.2, tb.3, keep);
        gfx::over(img, &sh, 0, 0);
    } else {
        gfx::over(img, &shadow, 0, 0);
    }
    let mut layer = (*frame).clone();
    gfx::apply_mask(&mut layer, &mask);
    if keep < 1.0 {
        gfx::fade_rect(&mut layer, tb.0, tb.1, tb.2, tb.3, keep);
    }
    gfx::over(img, &layer, 0, 0);
    normal_overlay(cx, img, &frame, true);
}

/// How much of the text box to keep on a borderless card (1 = solid).
fn text_keep(card: &Card) -> f32 {
    if card.borderless { 1.0 - card.text_see_through.clamp(0.0, 0.7) } else { 1.0 }
}

/// Borderless for frames without a ready-made mask: keep only these frame parts
/// (rounded boxes, in card units) over full-card art, with a soft shadow under them.
fn keep_parts(cx: &Ctx, img: &mut Img, frame: &Img, key: &str, parts: &[BoxF]) {
    keep_parts_text(cx, img, frame, key, parts, None);
}

/// [`keep_parts`] with the text panel `text` see-through as the card asks.
fn keep_parts_text(cx: &Ctx, img: &mut Img, frame: &Img, key: &str, parts: &[BoxF], text: Option<BoxF>) {
    let (w, h, s) = (cx.w, cx.h, cx.s);
    let mask = cached_mask(format!("keep|{key}|{w}x{h}"), || {
        let mut m = Gray::new(w, h, 0);
        for &(l, t, bw, bh) in parts {
            let one = gfx::rounded_rect_mask(w, h, l * s, t * s, (l + bw) * s, (t + bh) * s, 5.0 * s);
            for (d, v) in m.data.iter_mut().zip(one.data.iter()) {
                *d = (*d).max(*v);
            }
        }
        m
    });
    let shadow = cached_layer(format!("keepsh|{key}|{w}x{h}"), || shadow_and_fade(&mask, s, 0.7));
    let keep = text_keep(cx.card);
    match (text, keep < 1.0) {
        (Some((l, t, bw, bh)), true) => {
            let mut sh = (*shadow).clone();
            gfx::fade_rect(&mut sh, l * s, t * s, bw * s, bh * s, keep);
            gfx::over(img, &sh, 0, 0);
        }
        _ => gfx::over(img, &shadow, 0, 0),
    }
    let mut layer = frame.clone();
    gfx::apply_mask(&mut layer, &mask);
    if let (Some((l, t, bw, bh)), true) = (text, keep < 1.0) {
        gfx::fade_rect(&mut layer, l * s, t * s, bw * s, bh * s, keep);
    }
    gfx::over(img, &layer, 0, 0);
}

fn normal_overlay(cx: &mut Ctx, img: &mut Img, frame: &Img, with_crown: bool) {
    if with_crown && cx.card.legendary {
        if let Some(c) = crown(cx) {
            gfx::over(img, &c, 0, 0);
        }
    }
    let cw = cost(cx, img, N_COST.0, N_COST.1, N_COST.2);
    title(cx, img, N_NAME, cw, 341.0);
    let rw = rarity(cx, img, N_RARITY.0, N_RARITY.1, N_RARITY.2);
    type_line(cx, img, N_TYPE, rw);
    text_box(cx, img, N_TEXT);
    pt(cx, img);
    let tex = bar_texture(frame, cx.s, (60.0, 30.0, 300.0, 50.0));
    original_name(cx, img, N_ORIG_Y, 29.0, 316.0, Some(tex));
}

// ---- token / designation -----------------------------------------------------------
fn render_token(cx: &mut Ctx, img: &mut Img) {
    let has_text = token_has_text(cx.card);
    let suffix = if has_text { "card2.jpg" } else { "card.jpg" };
    let frame = frame_layers(cx, "token", suffix, false);
    if cx.card.borderless {
        art(cx, img, FULL_ART, None);
        let parts: &[BoxF] = if has_text {
            &[(20.0, 21.0, 335.0, 37.0), (20.0, 350.0, 335.0, 33.0), (26.0, 383.0, 323.0, 103.0)]
        } else {
            &[(20.0, 21.0, 335.0, 37.0), (20.0, 425.0, 335.0, 33.0)]
        };
        keep_parts_text(cx, img, &frame, if has_text { "token2" } else { "token" }, parts, has_text.then_some((26.0, 383.0, 323.0, 103.0)));
    } else {
        gfx::over(img, &frame, 0, 0);
        let b = art_box(cx.card);
        let mpath = if has_text { "token/imagemask2.png" } else { "token/imagemask.png" };
        let mask = assets::gray_scaled(mpath, (b.2 * cx.s).round() as u32, (b.3 * cx.s).round() as u32);
        art(cx, img, b, Some(&mask));
    }
    if cx.card.legendary {
        if let Some(c) = crown(cx) {
            gfx::over(img, &c, 0, 0);
        }
    }
    transform_node(cx, img, T_NAME.1 - N_NAME.1);
    let s = cx.s;
    let (l, t, w, h) = T_NAME;
    let name = text::smart_quotes(&cx.card.name);
    let size = text::fit_single_line(&name, FontKind::SmallCaps, w * s, nz(cx.card.name_size, 19.0) * PT_TO_PX * s, 4.0);
    let base = (t + h / 2.0) * s + 0.355 * size;
    text::draw_anchored(img, FontKind::SmallCaps, size, (l + w / 2.0) * s, base, &name, cx.name_ink.unwrap_or([255, 239, 128, 255]), 'm', 's');
    let rt = if has_text { T_RARITY_TOP_TEXT } else { T_RARITY_TOP_FULL };
    let rw = rarity(cx, img, T_RARITY_RIGHT, rt, 19.0);
    type_line(cx, img, if has_text { T_TYPE_TEXT } else { T_TYPE_FULL }, rw);
    if has_text {
        text_box(cx, img, T_TEXT_TEXT);
    }
    pt(cx, img);
    let tex_top = if has_text { 356.0 } else { 431.0 };
    let tex = bar_texture(&frame, s, (60.0, tex_top, 300.0, tex_top + 20.0));
    original_name(cx, img, T_ORIG_Y, 29.0, 316.0, Some(tex));
}

fn render_designation(cx: &mut Ctx, img: &mut Img) {
    let s = cx.s;
    let b = D_ART;
    let fr = assets::scaled("designation/frame.png", cx.w, cx.h);
    if cx.card.borderless {
        art(cx, img, b, None);
        keep_parts(cx, img, &fr, "designation", &[(14.0, 288.0, 347.0, 41.0), (22.0, 327.0, 331.0, 160.0)]);
    } else {
        let mask = assets::gray_scaled("designation/image_mask.png", (b.2 * s).round() as u32, (b.3 * s).round() as u32);
        art(cx, img, b, Some(&mask));
        gfx::over(img, &fr, 0, 0);
    }
    let (l, t, w, h) = D_NAME;
    let rw = rarity(cx, img, D_RARITY.0, D_RARITY.1, D_RARITY.2);
    let name = text::smart_quotes(&cx.card.name);
    let avail = w - 2.0 * rw.max(4.0);
    let size = text::fit_single_line(&name, FontKind::SmallCaps, avail * s, nz(cx.card.name_size, 15.0) * PT_TO_PX * s, 4.0);
    let base = (t + h / 2.0) * s + 0.355 * size;
    text::draw_anchored(img, FontKind::SmallCaps, size, (l + w / 2.0) * s, base, &name, cx.name_ink.unwrap_or([255, 239, 128, 255]), 'm', 's');
    let card = cx.card;
    let shown = card.show_original_name && !card.original_name.trim().is_empty() && card.original_name.trim().to_lowercase() != card.name.trim().to_lowercase();
    let (tl, mut tt, tw, mut th) = D_TEXT;
    if shown {
        tt += 12.0;
        th -= 12.0;
    }
    let runs = rules_runs(card);
    if !runs.is_empty() {
        let start = nz(card.text_size, 14.0) * PT_TO_PX * s;
        let (size, lines) = text::fit(&runs, tw * s, (th - 4.0) * s, start, 6.0 * s);
        cx.ratio = cx.ratio.min(size / start);
        text::draw_lines_ink(img, &lines, tl * s, tt * s, tw * s, th * s, size, true, cx.text_ink);
    }
    original_name(cx, img, D_ORIG_Y, 30.0, 315.0, None);
    pt(cx, img);
}

// ---- planeswalkers ------------------------------------------------------------------
pub struct PwRow {
    runs: Vec<Run>,
    left: f32,
    width: f32,
    is_static: bool,
    cost: String,
}

pub struct PwFit {
    rows: Vec<PwRow>,
    size: f32,
    heights: Vec<f32>,
    bounds: Vec<f32>,
}

fn pw_fit(card: &Card, s: f32) -> PwFit {
    let lay = if card.borderless { &PW_BL } else { &PW };
    let four = card.abilities.len() >= 4;
    let (_, rows_h) = if four { lay.rows4 } else { lay.rows3 };
    let n_slots = if four { 4 } else { 3 };
    let abil: Vec<_> = card.abilities.iter().take(n_slots).collect();
    let n = abil.len();
    let rows: Vec<PwRow> = abil
        .iter()
        .enumerate()
        .map(|(i, ab)| {
            let st = ab.cost.trim().is_empty();
            let left = if st { 51.0 } else { PW_TEXT_LEFT };
            let width = (PW_TEXT_LEFT + PW_TEXT_W - left) - if i == n - 1 { 38.0 } else { 0.0 };
            PwRow { runs: text::tokenize(&ab.text, &card.name, card.auto_italic_reminder, false), left, width, is_static: st, cost: ab.cost.clone() }
        })
        .collect();
    let start = nz(card.text_size, 14.0) * PT_TO_PX * s;
    let need_at = |size: f32| -> Vec<f32> {
        rows.iter()
            .map(|row| {
                let lines = text::layout(&row.runs, row.width * s, size);
                (text::total_height(&lines) / s + 0.9 * size / s).max(if row.is_static { 18.0 } else { 30.0 })
            })
            .collect()
    };
    let mut size = start;
    let mut heights = vec![rows_h / n.max(1) as f32; n];
    if n > 0 {
        let fits = |sz: f32| need_at(sz).iter().sum::<f32>() <= rows_h;
        if !fits(start) {
            // binary search over 0.25*s steps
            let steps = ((start - 6.0 * s) / (0.25 * s)).floor().max(0.0) as i32;
            let (mut lo, mut hi, mut best) = (1, steps, steps);
            while lo <= hi {
                let mid = (lo + hi) / 2;
                if fits(start - mid as f32 * 0.25 * s) {
                    best = mid;
                    hi = mid - 1;
                } else {
                    lo = mid + 1;
                }
            }
            size = start - best as f32 * 0.25 * s;
        }
        let need = need_at(size);
        let total: f32 = need.iter().sum::<f32>().max(1.0);
        let extra = rows_h - need.iter().sum::<f32>();
        heights = need.iter().map(|h| h + extra * h / total).collect();
    }
    let mut bounds = vec![];
    if !heights.is_empty() {
        let mx = heights.iter().cloned().fold(f32::MIN, f32::max);
        let mn = heights.iter().cloned().fold(f32::MAX, f32::min);
        if heights.len() == n_slots && mx - mn < 0.05 * rows_h {
            heights = vec![rows_h / n_slots as f32; n_slots.min(n)];
        } else {
            let mut acc = 0.0;
            for h in &heights[..heights.len() - 1] {
                acc += h;
                bounds.push(((acc / rows_h) * 1000.0).round() / 1000.0);
            }
        }
    }
    PwFit { rows, size, heights, bounds }
}

/// Planeswalker art mask with straight stripes at `bounds` (empty = the frame's own stripes).
fn pw_mask(four: bool, bounds: &[f32]) -> Arc<Gray> {
    let key = format!("pwmask{four}{bounds:?}");
    cached_mask(key, || {
        let path = if four { "pw/imagemask_4abil.png" } else { "pw/imagemask.png" };
        let im = assets::image(path);
        let base = gfx::luma_times_alpha(&im);
        if bounds.is_empty() {
            return base;
        }
        let (w, h) = (base.w, base.h);
        let cxm = w / 2;
        let col: Vec<u8> = (0..h).map(|y| base.get(cxm, y)).collect();
        let mut y = 2;
        while y < h && col[y as usize] != 0 {
            y += 1;
        }
        while y < h && col[y as usize] == 0 {
            y += 1;
        }
        let start = y;
        let mut end = h - 1;
        while end > start && col[end as usize] == 0 {
            end -= 1;
        }
        let mut edges = vec![start as f32];
        for f in bounds {
            edges.push(start as f32 + f * (end - start + 1) as f32);
        }
        edges.push((end + 1) as f32);
        let mut out = base.clone();
        let mut row = 0;
        for yy in start..=end {
            while row + 1 < edges.len() - 1 && yy as f32 >= edges[row + 1] {
                row += 1;
            }
            let v = if row % 2 == 0 { 106 } else { 159 };
            for xx in 0..w {
                let i = (yy * w + xx) as usize;
                if base.data[i] != 0 {
                    out.data[i] = v;
                }
            }
        }
        out
    })
}

fn render_pw(cx: &mut Ctx, img: &mut Img) {
    let card = cx.card;
    let s = cx.s;
    let four = card.abilities.len() >= 4;
    let lay = if card.borderless { &PW_BL } else { &PW };
    let pw_frame = if card.borderless {
        frame_layers(cx, "pw_borderless", if four { "card2.png" } else { "card.png" }, false)
    } else {
        let f = frame_layers(cx, "pw", if four { "card2.jpg" } else { "card.jpg" }, false);
        gfx::over(img, &f, 0, 0);
        f
    };
    let (rows_top, _) = if four { lay.rows4 } else { lay.rows3 };
    let fit = pw_fit(card, s);
    if !fit.rows.is_empty() {
        cx.ratio = cx.ratio.min(fit.size / (nz(card.text_size, 14.0) * PT_TO_PX * s));
    }
    let (w, h) = (cx.w, cx.h);
    if card.borderless {
        art(cx, img, FULL_ART, None);
        let mpath = if four { "pw_borderless/mask_four.png" } else { "pw_borderless/mask.png" };
        let fmask = assets::gray_scaled(mpath, w, h);
        let shadow = cached_layer(format!("pwblshadow{four}{w}x{h}"), || shadow_and_fade(&fmask, s, 0.55));
        gfx::over(img, &shadow, 0, 0);
        // light, slightly see-through text box with alternating stripes
        let hk: Vec<i32> = fit.heights.iter().map(|v| (v * 100.0).round() as i32).collect();
        let panel = cached_layer(format!("pwpanel{four}{w}x{h}{hk:?}"), || {
            let fr = assets::image(if four { "pw_borderless/ucard2.png" } else { "pw_borderless/ucard.png" });
            let a = gfx::resize_gray(&gfx::alpha(&fr), w, h);
            let top = ((if four { 292.0 } else { 326.0 }) * w as f32 / BASE_W).round() as u32;
            let k = s;
            let mut win = Gray::new(w, h, 0);
            for i in 0..(w * h) as usize {
                let y = i as u32 / w;
                if y < top {
                    continue;
                }
                let inside = 255 - a.data[i] as u32;
                win.data[i] = ((inside * fmask.data[i] as u32) / 255) as u8;
            }
            let mut out = gfx::new_img(w, h);
            let d = out.data_mut();
            let mut stripes = vec![false; h as usize];
            let mut y = rows_top;
            for (i, rh) in fit.heights.iter().enumerate() {
                if i % 2 == 1 {
                    for yy in ((y * k) as u32)..(((y + rh) * k) as u32).min(h) {
                        stripes[yy as usize] = true;
                    }
                }
                y += rh;
            }
            for i in 0..(w * h) as usize {
                let a8 = (win.data[i] as f32 * 0.86) as u32;
                if a8 == 0 {
                    continue;
                }
                let y = i / w as usize;
                let c = if stripes[y] { [218u32, 215, 208] } else { [250, 248, 243] };
                d[i * 4] = ((c[0] * a8) / 255) as u8;
                d[i * 4 + 1] = ((c[1] * a8) / 255) as u8;
                d[i * 4 + 2] = ((c[2] * a8) / 255) as u8;
                d[i * 4 + 3] = a8 as u8;
            }
            out
        });
        gfx::over(img, &panel, 0, 0);
        let mut layer = (*pw_frame).clone();
        gfx::apply_mask(&mut layer, &fmask);
        gfx::over(img, &layer, 0, 0);
    } else {
        let mask = pw_mask(four, &fit.bounds);
        art(cx, img, lay.art, Some(&mask));
    }
    let cw = cost(cx, img, PW_COST_RIGHT, lay.cost_top, PW_COST_H);
    title(cx, img, lay.name, cw, 339.0);
    let tex = bar_texture(&pw_frame, s, (60.0, 21.0, 300.0, 41.0));
    original_name(cx, img, lay.orig_y, 25.0, 324.0, Some(tex));
    let rt = if four { lay.rarity_top4 } else { lay.rarity_top3 };
    let rw = rarity(cx, img, PW_RARITY_RIGHT, rt, PW_RARITY_H);
    type_line(cx, img, if four { lay.type4 } else { lay.type3 }, rw);

    let mut top = rows_top;
    for (i, row) in fit.rows.iter().enumerate() {
        let row_h = fit.heights.get(i).copied().unwrap_or(30.0);
        let lines = text::layout(&row.runs, row.width * s, fit.size);
        text::draw_lines(img, &lines, row.left * s, top * s, row.width * s, row_h * s, fit.size, false);
        if !row.is_static {
            let c = row.cost.trim().replace('\u{2212}', "-");
            let icon = if c.starts_with('+') {
                "pw/loyaltyup.png"
            } else if c.starts_with('-') {
                "pw/loyaltydown.png"
            } else {
                "pw/loyaltynaught.png"
            };
            let cy = top + row_h / 2.0;
            let (bx, by) = (18.0, cy - 20.0);
            let im = assets::scaled(icon, (42.0 * s).round() as u32, (40.0 * s).round() as u32);
            gfx::over(img, &im, r(bx * s), r(by * s));
            let label = c.replace('-', "\u{2212}");
            text::draw_anchored(img, FontKind::Name, 11.0 * PT_TO_PX * s, (bx + 21.0) * s, (cy + 0.8) * s, &label, [255, 255, 255, 255], 'm', 'm');
        }
        top += row_h;
    }
    if !card.loyalty.trim().is_empty() {
        let (l, t, bw, bh) = PW_LOYALTY;
        let im = assets::scaled("pw/loyalty.png", (bw * s).round() as u32, (bh * s).round() as u32);
        gfx::over(img, &im, r(l * s), r(t * s));
        text::draw_anchored(img, FontKind::Name, 14.0 * PT_TO_PX * s, (l + bw / 2.0) * s, (t + bh / 2.0 + 0.5) * s, card.loyalty.trim(), [255, 255, 255, 255], 'm', 'm');
    }
}

// ---- bottom info line ------------------------------------------------------------------
fn info(cx: &Ctx, img: &mut Img) {
    info_at(cx, img, 24.0, 494.0, 504.0, 351.0, 511.0);
}

/// The info lines (collector number, set, artist, copyright) at these positions (card units).
/// With `y1 == y2` everything goes on one line.
fn info_at(cx: &Ctx, img: &mut Img, x: f32, y1: f32, y2: f32, right: f32, y_box: f32) {
    let card = cx.card;
    let s = cx.s;
    let size = 7.0 * PT_TO_PX * s * 0.92;
    let white = [255, 255, 255, 255];
    let one_line = (y1 - y2).abs() < 0.1;
    let x = x * s;
    let (y1, y2) = (y1 * s, y2 * s);
    let line1: Vec<&str> = [card.collector_number.trim(), card.rarity.trim()].into_iter().filter(|t| !t.is_empty()).collect();
    let mut cxp = x;
    if !line1.is_empty() {
        let t = line1.join(" ");
        text::draw_anchored(img, FontKind::Info, size, x, y1, &t, white, 'l', 'm');
        if one_line {
            cxp += text::width(FontKind::Info, size, &t) + 6.0 * s;
        }
    }
    let set_part: Vec<&str> = [card.set_code.trim(), card.language.trim()].into_iter().filter(|t| !t.is_empty()).collect();
    if !set_part.is_empty() {
        let t = set_part.join(" • ");
        text::draw_anchored(img, FontKind::Info, size, cxp, y2, &t, white, 'l', 'm');
        cxp += text::width(FontKind::Info, size, &t) + 4.0 * s;
    }
    if !card.artist.trim().is_empty() {
        let brush = assets::image("info/brush.png");
        let bh = size * 0.62;
        let bw = brush.width() as f32 * bh / brush.height() as f32;
        let b = gfx::resize(&brush, bw.round().max(1.0) as u32, bh.round().max(1.0) as u32);
        let wb = gfx::color_layer(&gfx::alpha(&b), [255, 255, 255], 1.0);
        gfx::over(img, &wb, r(cxp), r(y2 - bh / 2.0));
        cxp += bw + 2.0 * s;
        text::draw_anchored(img, FontKind::Info, size, cxp, y2, card.artist.trim(), white, 'l', 'm');
    }
    if !card.copyright.trim().is_empty() {
        let has_box = (!card.is_planeswalker() && !(card.power.trim().is_empty() && card.toughness.trim().is_empty())) || (card.is_planeswalker() && !card.loyalty.trim().is_empty());
        let yc = if has_box && !one_line { y_box * s } else { y2 };
        text::draw_anchored(img, FontKind::Info, size, right * s, yc, card.copyright.trim(), white, 'r', 'm');
    }
}

// ---- entry points -------------------------------------------------------------------------
pub fn render(card: &Card, opts: &Opts) -> Rendered {
    let s = opts.scale;
    let (w, h) = ((BASE_W * s).round() as u32, (BASE_H * s).round() as u32);
    let mut img = gfx::filled(w, h, [0, 0, 0, 255]);
    let fixed;
    let card = if card.frame == "token" {
        let mut c = card.clone();
        c.migrate();
        fixed = c;
        &fixed
    } else {
        card
    };
    let sup = support(card);
    let dark = (card.inverted && sup.inverted) || (sup.skin && skin_white_text(&card.skin));
    let ink = if dark { [255, 255, 255, 255] } else { [0, 0, 0, 255] };
    let hex = |h: &str| crate::model::parse_hex(h).map(|c| [c[0], c[1], c[2], 255]);
    // dungeon rooms sit on light floors whatever the frame
    let base_text = if card.frame == "dungeon" { [0, 0, 0, 255] } else { ink };
    let mut cx = Ctx { card, s, w, h, opts, ratio: 1.0, ink, name_ink: hex(&card.name_color), text_ink: hex(&card.text_color).unwrap_or(base_text) };
    if card.full_image {
        // a whole card picture: printed as it is, no frame or text drawn over it
        art(&cx, &mut img, FULL_ART, None);
    } else if card.is_planeswalker() {
        render_pw(&mut cx, &mut img);
    } else if card.frame == "designation" {
        render_designation(&mut cx, &mut img);
    } else if card.frame == "saga" {
        render_saga(&mut cx, &mut img);
    } else if card.frame == "class" || card.frame == "case" {
        render_levels(&mut cx, &mut img);
    } else if card.frame == "battle" {
        render_battle(&mut cx, &mut img);
    } else if card.frame == "split" || card.frame == "room" {
        render_split(&mut cx, &mut img);
    } else if card.frame == "aftermath" {
        render_aftermath(&mut cx, &mut img);
    } else if card.frame == "dungeon" {
        render_dungeon(&mut cx, &mut img);
    } else if card.token {
        render_token(&mut cx, &mut img);
    } else if card.borderless {
        render_borderless(&mut cx, &mut img);
    } else {
        render_normal(&mut cx, &mut img);
    }
    // sideways looks draw their info line on their own canvas
    if !card.full_image && !crate::model::sideways(&card.frame) {
        info(&cx, &mut img);
    }
    let ratio = cx.ratio;
    // the bleed is made from the square card, so the extra edge continues the frame or art
    let bleed = (opts.bleed_px > 0).then(|| match opts.bleed_style {
        1 => mirror_bleed(&img, opts.bleed_px),
        2 => {
            let b = opts.bleed_px;
            let mut out = gfx::filled(w + 2 * b, h + 2 * b, [0, 0, 0, 255]);
            gfx::over(&mut out, &img, b as i32, b as i32);
            out
        }
        _ => add_bleed(&img, opts.bleed_px),
    });
    match opts.corners {
        Corners::Square => {}
        Corners::Black | Corners::Color(_) | Corners::Transparent => {
            let m = cached_mask(format!("corners{w}x{h}"), || gfx::rounded_rect_mask(w, h, 0.0, 0.0, w as f32, h as f32, CORNER_RADIUS * s));
            gfx::apply_mask(&mut img, &m);
            if opts.corners != Corners::Transparent {
                let c = if let Corners::Color(c) = opts.corners { c } else { [0, 0, 0] };
                let mut bg = gfx::filled(w, h, [c[0], c[1], c[2], 255]);
                gfx::over(&mut bg, &img, 0, 0);
                img = bg;
            }
        }
    }
    if let Some(mut out) = bleed {
        // the card (with its corners) sits in the middle of its bleed
        gfx::over(&mut out, &img, opts.bleed_px as i32, opts.bleed_px as i32);
        img = out;
    }
    Rendered { img, text_ratio: ratio }
}

/// Bleed made of the card's edge reflected outward (looks natural on art that reaches the edge).
fn mirror_bleed(img: &Img, b: u32) -> Img {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let bb = b as i64;
    let (ow, oh) = (w + 2 * bb, h + 2 * bb);
    let mut out = gfx::filled(ow as u32, oh as u32, [0, 0, 0, 255]);
    let src = img.data();
    let d = out.data_mut();
    let refl = |v: i64, n: i64| -> i64 {
        let v = if v < 0 { -v - 1 } else if v >= n { 2 * n - v - 1 } else { v };
        v.clamp(0, n - 1)
    };
    for y in 0..oh {
        let sy = refl(y - bb, h);
        for x in 0..ow {
            let sx = refl(x - bb, w);
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((y * ow + x) * 4) as usize;
            d[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

/// Extend the outer edge pixels outward (for printing with bleed).
fn add_bleed(img: &Img, b: u32) -> Img {
    let (w, h) = (img.width(), img.height());
    let (ow, oh) = (w + 2 * b, h + 2 * b);
    let mut out = gfx::filled(ow, oh, [0, 0, 0, 255]);
    gfx::over(&mut out, img, b as i32, b as i32);
    let src = img.data();
    let d = out.data_mut();
    for y in 0..h {
        let l = &src[(y * w * 4) as usize..(y * w * 4 + 4) as usize];
        let rr = &src[((y * w + w - 1) * 4) as usize..((y * w + w - 1) * 4 + 4) as usize];
        for x in 0..b {
            let i = (((y + b) * ow + x) * 4) as usize;
            d[i..i + 4].copy_from_slice(l);
            let j = (((y + b) * ow + w + b + x) * 4) as usize;
            d[j..j + 4].copy_from_slice(rr);
        }
    }
    let row = (ow * 4) as usize;
    let top: Vec<u8> = d[(b as usize) * row..(b as usize + 1) * row].to_vec();
    let bot: Vec<u8> = d[((h + b - 1) as usize) * row..((h + b) as usize) * row].to_vec();
    for y in 0..b as usize {
        d[y * row..(y + 1) * row].copy_from_slice(&top);
        let yy = (h + b) as usize + y;
        d[yy * row..(yy + 1) * row].copy_from_slice(&bot);
    }
    out
}

/// How much the rules text shrinks (1.0 = normal size), without drawing.
pub fn text_scale(card: &Card) -> f32 {
    let start = nz(card.text_size, 14.0) * PT_TO_PX;
    if card.is_planeswalker() {
        let f = pw_fit(card, 1.0);
        return if f.rows.is_empty() { 1.0 } else { f.size / start };
    }
    if card.big_symbol {
        return 1.0;
    }
    if card.frame == "saga" {
        return saga_fit(card, 1.0).size / (nz(card.text_size, 12.0) * PT_TO_PX);
    }
    if card.frame == "dungeon" {
        return dungeon_fit(card, 1.0).1;
    }
    let runs = rules_runs(card);
    if runs.is_empty() {
        return 1.0;
    }
    let (w, h) = match card.frame.as_str() {
        "designation" => (D_TEXT.2, D_TEXT.3 - 16.0),
        "token" => {
            if !token_has_text(card) {
                return 1.0;
            }
            (T_TEXT_TEXT.2, T_TEXT_TEXT.3 - 4.0)
        }
        _ => (N_TEXT.2, N_TEXT.3 - 4.0),
    };
    text::fit(&runs, w, h, start, 6.0).0 / start
}


// ---- sagas and dungeons ------------------------------------------------------------------
// Both are built from the normal frame: the title bar stays on top, the type bar moves to
// the bottom, and the body is redrawn (text panel + tall art for sagas, a room map for dungeons).

/// Room left at the top of the body for the real-name banner, when it's shown.
fn banner_room(card: &Card) -> f32 {
    let on = card.show_original_name && !card.original_name.trim().is_empty() && card.original_name.trim().to_lowercase() != card.name.trim().to_lowercase();
    if on { 13.0 } else { 0.0 }
}

/// A saga chapter: its roman numerals and its text.
pub struct Chapter {
    pub labels: Vec<String>,
    pub text: String,
}

fn roman(s: &str) -> bool {
    !s.is_empty() && s.len() <= 4 && s.chars().all(|c| matches!(c, 'I' | 'V' | 'X'))
}

fn roman_value(s: &str) -> u32 {
    let v = |c| match c {
        'I' => 1,
        'V' => 5,
        _ => 10,
    };
    let cs: Vec<u32> = s.chars().map(v).collect();
    let mut t = 0i32;
    for (i, &c) in cs.iter().enumerate() {
        if i + 1 < cs.len() && c < cs[i + 1] { t -= c as i32 } else { t += c as i32 }
    }
    t.max(0) as u32
}

/// Split saga rules text into the reminder line and chapters ("I — …", "II, III — …").
pub fn saga_parts(rules: &str) -> (String, Vec<Chapter>) {
    let mut reminder = String::new();
    let mut chapters: Vec<Chapter> = vec![];
    for line in rules.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let split = t.split_once(" \u{2014} ").or_else(|| t.split_once(" - ")).or_else(|| t.split_once(" — "));
        if let Some((head, body)) = split {
            let labels: Vec<String> = head.split(',').map(|x| x.trim().to_string()).collect();
            if labels.iter().all(|l| roman(l)) {
                chapters.push(Chapter { labels, text: body.trim().to_string() });
                continue;
            }
        }
        match chapters.last_mut() {
            Some(c) => {
                c.text.push('\n');
                c.text.push_str(t);
            }
            None => {
                if !reminder.is_empty() {
                    reminder.push('\n');
                }
                reminder.push_str(t);
            }
        }
    }
    if reminder.is_empty() && !chapters.is_empty() {
        let max = chapters.iter().flat_map(|c| c.labels.iter()).max_by_key(|l| roman_value(l)).cloned().unwrap_or_else(|| "III".into());
        reminder = format!("(As this Saga enters and after your draw step, add a lore counter. Sacrifice after {max}.)");
    }
    (reminder, chapters)
}

struct SagaFit {
    size: f32,
    reminder: Vec<text::Line>,
    chapters: Vec<(Vec<String>, Vec<text::Line>)>,
}

const S_TEXT_L: f32 = 57.0; // chapter text starts right of the badges
const S_TEXT_R: f32 = 183.0;
const S_PAD: f32 = 6.0;

fn saga_fit(card: &Card, s: f32) -> SagaFit {
    let (reminder, chapters) = saga_parts(&card.rules_text);
    let rem_runs = text::tokenize(&reminder, &card.name, true, false);
    let ch_runs: Vec<(Vec<String>, Vec<Run>)> = chapters.iter().map(|c| (c.labels.clone(), text::tokenize(&c.text, &card.name, card.auto_italic_reminder, false))).collect();
    let (_, _, _, ph) = S_PANEL;
    let rem_w = (S_TEXT_R - S_PANEL.0 - 6.0) * s;
    let ch_w = (S_TEXT_R - S_TEXT_L) * s;
    let start = nz(card.text_size, 12.0) * PT_TO_PX * s;
    let measure = |size: f32| {
        let rl = if rem_runs.is_empty() { vec![] } else { text::layout(&rem_runs, rem_w, size * 0.86) };
        let cl: Vec<(Vec<String>, Vec<text::Line>)> = ch_runs.iter().map(|(l, r)| (l.clone(), text::layout(r, ch_w, size))).collect();
        let badge_min = |n: usize| (n as f32 * 26.0 + 4.0) * s;
        let total = text::total_height(&rl) + S_PAD * s * 2.0 + cl.iter().map(|(l, x)| (text::total_height(x) + S_PAD * 2.0 * s).max(badge_min(l.len()))).sum::<f32>();
        (total, rl, cl)
    };
    let avail = ph - 4.0 - banner_room(card);
    let fits = |size: f32| measure(size).0 <= avail * s;
    let mut size = start;
    if !fits(start) {
        let (mut lo, mut hi) = (5.0 * s, start);
        for _ in 0..14 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) { lo = mid } else { hi = mid }
        }
        size = lo;
    }
    let (_, reminder, chapters) = measure(size);
    SagaFit { size, reminder, chapters }
}

fn saga_frame(cx: &Ctx) -> Arc<Img> {
    vertical_frame(cx, S_PANEL)
}

/// The tall-art frame of Sagas (text panel on the left) and Classes / Cases (on the right),
/// made from the normal frame: its parchment becomes the panel, its type bar moves down.
fn vertical_frame(cx: &Ctx, panel: BoxF) -> Arc<Img> {
    let f = frame_layers(cx, &normal_folder(cx), "card.jpg", true);
    let (w, h, s) = (cx.w, cx.h, cx.s);
    let key = format!("vert|{}|{}|{}|{}|{}|{}|{w}x{h}", panel.0, cx.card.color, cx.card.color2, cx.card.land, cx.card.inverted, cx.card.skin);
    cached_layer(key, || {
        let mut out = (*f).clone();
        let px = |x: f32, y: f32| {
            let d = f.data();
            let i = (((y * s) as u32 * f.width() + (x * s) as u32) * 4) as usize;
            [d[i], d[i + 1], d[i + 2], 255]
        };
        // body: frame-colored background, parchment text panel
        let (bl, bt, bw, bh) = (S_PANEL.0, S_PANEL.1, S_ART.0 + S_ART.2 - S_PANEL.0, S_PANEL.3);
        gfx::fill_rect(&mut out, bl * s, bt * s, bw * s, (bh + 1.0) * s, px(26.0, 200.0));
        let paper = gfx::crop(&f, (33.0 * s) as u32, (330.0 * s) as u32, (300.0 * s) as u32, (148.0 * s) as u32);
        let (pl, pt_, pw, ph) = panel;
        let panel = gfx::resize(&paper, (pw * s).round() as u32, (ph * s).round() as u32);
        gfx::over(&mut out, &panel, r(pl * s), r(pt_ * s));
        // type bar moved to the bottom
        let (y0, y1) = S_BAR_SRC;
        let bar = gfx::crop(&f, 0, (y0 * s) as u32, w, ((y1 - y0) * s) as u32);
        gfx::over(&mut out, &bar, 0, r(S_BAR_DST * s));
        let _ = h;
        out
    })
}

fn chapter_badge(img: &mut Img, cx_: f32, cy: f32, s: f32, label: &str) {
    let (bw, bh) = (25.0 * s, 25.0 * s);
    let (w, h) = ((bw + 4.0 * s).ceil() as u32, (bh + 4.0 * s).ceil() as u32);
    let o = 2.0 * s;
    // a hexagon pointing left and right, like the real chapter markers
    let pts = |m: f32| vec![(o + m, o + bh / 2.0), (o + bw * 0.25 + m * 0.5, o + m), (o + bw * 0.75 - m * 0.5, o + m), (o + bw - m, o + bh / 2.0), (o + bw * 0.75 - m * 0.5, o + bh - m), (o + bw * 0.25 + m * 0.5, o + bh - m)];
    let outer = gfx::polygon_mask(w, h, &pts(0.0));
    let inner = gfx::polygon_mask(w, h, &pts(2.2 * s));
    let mut b = gfx::color_layer(&outer, [205, 205, 205], 1.0);
    gfx::over(&mut b, &gfx::color_layer(&inner, [38, 38, 40], 1.0), 0, 0);
    let x = cx_ - w as f32 / 2.0;
    let y = cy - h as f32 / 2.0;
    gfx::over(img, &b, r(x), r(y));
    let size = text::fit_single_line(label, FontKind::Name, bw * 0.62, 13.0 * PT_TO_PX * s, 4.0);
    text::draw_anchored(img, FontKind::Name, size, cx_, cy + 0.5 * s, label, [255, 255, 255, 255], 'm', 'm');
}

fn render_saga(cx: &mut Ctx, img: &mut Img) {
    let s = cx.s;
    let frame = saga_frame(cx);
    if cx.card.borderless {
        art(cx, img, FULL_ART, None);
        keep_parts_text(cx, img, &frame, "saga", &[(20.0, 22.0, 335.0, 36.0), S_PANEL, (20.0, 449.0, 335.0, 35.0)], Some(S_PANEL));
    } else {
        gfx::over(img, &frame, 0, 0);
        art(cx, img, S_ART, None);
        let (al, at, aw, ah) = S_ART;
        gfx::stroke_polyline(img, &[(al * s, at * s), ((al + aw) * s, at * s), ((al + aw) * s, (at + ah) * s), (al * s, (at + ah) * s)], 1.6 * s, [0, 0, 0, 200], true);
    }
    let (pl, pt_, pw, ph) = S_PANEL;
    gfx::stroke_polyline(img, &[(pl * s, pt_ * s), ((pl + pw) * s, pt_ * s), ((pl + pw) * s, (pt_ + ph) * s), (pl * s, (pt_ + ph) * s)], 1.6 * s, [0, 0, 0, 200], true);
    if cx.card.legendary {
        if let Some(c) = crown(cx) {
            gfx::over(img, &c, 0, 0);
        }
    }
    let cw = cost(cx, img, N_COST.0, N_COST.1, N_COST.2);
    title(cx, img, N_NAME, cw, 341.0);
    let rw = rarity(cx, img, N_RARITY.0, S_RARITY_TOP, N_RARITY.2);
    type_line(cx, img, S_TYPE, rw);
    // text
    let fit = saga_fit(cx.card, s);
    let start = nz(cx.card.text_size, 12.0) * PT_TO_PX * s;
    cx.ratio = cx.ratio.min(fit.size / start);
    let mut y = (pt_ + 2.0 + banner_room(cx.card)) * s;
    let rem_h = text::total_height(&fit.reminder) + S_PAD * 2.0 * s;
    if !fit.reminder.is_empty() {
        text::draw_lines_ink(img, &fit.reminder, (pl + 5.0) * s, y, (S_TEXT_R - pl - 6.0) * s, rem_h, fit.size * 0.86, false, cx.text_ink);
        y += rem_h;
    }
    let need: Vec<f32> = fit.chapters.iter().map(|(l, x)| (text::total_height(x) + S_PAD * 2.0 * s).max((l.len() as f32 * 26.0 + 4.0) * s)).collect();
    let used: f32 = need.iter().sum();
    let bottom = (pt_ + ph - 2.0) * s;
    let extra = if fit.chapters.is_empty() { 0.0 } else { ((bottom - y - used) / fit.chapters.len() as f32).max(0.0) };
    for (k, ((labels, lines), n)) in fit.chapters.iter().zip(need.iter()).enumerate() {
        let hh = n + extra;
        // separator above each chapter
        let line_y = y;
        if k > 0 || !fit.reminder.is_empty() {
            let sep = if cx.ink[0] > 128 { [235, 235, 235, 150] } else { [70, 60, 50, 170] };
            gfx::line(img, (pl + 3.0) * s, line_y, (pl + pw - 3.0) * s, line_y, 1.2 * s, sep);
        }
        text::draw_lines_ink(img, lines, S_TEXT_L * s, y, (S_TEXT_R - S_TEXT_L) * s, hh, fit.size, false, cx.text_ink);
        let cy = y + hh / 2.0;
        let n = labels.len() as f32;
        for (i, lab) in labels.iter().enumerate() {
            let by = cy + (i as f32 - (n - 1.0) / 2.0) * 26.0 * s;
            chapter_badge(img, (pl + 12.0) * s, by, s, lab);
        }
        y += hh;
    }
    let tex = bar_texture(&frame, s, (60.0, 30.0, 300.0, 50.0));
    original_name(cx, img, N_ORIG_Y, 29.0, 316.0, Some(tex));
    pt(cx, img);
}

// ---- Class and Case ---------------------------------------------------------------------
// Tall art on the left, text on the right in sections; each later section opens with a banner
// ("{1}{G}: | LEVEL 2" on Classes, "TO SOLVE" / "SOLVED" on Cases).
const C_PANEL: BoxF = (188.0, 57.0, 158.0, 392.0);
const C_ART: BoxF = (29.0, 57.0, 156.0, 392.0);
const C_BANNER: f32 = 18.0;

/// One section of a Class or Case: its banner (cost, label) and its text.
#[derive(Debug, PartialEq)]
pub struct Level {
    pub head: Option<(String, String)>,
    pub text: String,
}

fn after_dash(t: &str) -> Option<&str> {
    ["\u{2014}", " - ", "\u{2013}"].iter().find_map(|d| t.split_once(d)).map(|(_, b)| b.trim())
}

/// Split Class text at "{cost}: Level N" lines, Case text at "To solve —" and "Solved —".
pub fn level_parts(frame: &str, rules: &str) -> Vec<Level> {
    let mut out = vec![Level { head: None, text: String::new() }];
    for line in rules.lines() {
        let t = line.trim();
        let low = t.to_lowercase();
        let mut head: Option<((String, String), String)> = None;
        if frame == "case" {
            if low.starts_with("to solve") {
                head = Some((("".into(), "TO SOLVE".into()), after_dash(t).unwrap_or(t.trim_start_matches(|c: char| c.is_alphabetic() || c == ' ')).to_string()));
            } else if low.starts_with("solved") {
                head = Some((("".into(), "SOLVED".into()), after_dash(t).unwrap_or(&t[6..]).trim().to_string()));
            }
        } else if let Some(i) = t.rfind(':') {
            let after = t[i + 1..].trim();
            let al = after.to_lowercase();
            if let Some(n) = al.strip_prefix("level").map(str::trim) {
                if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                    head = Some(((t[..i].trim().to_string(), format!("LEVEL {n}")), String::new()));
                }
            }
        }
        match head {
            Some((h, rest)) => out.push(Level { head: Some(h), text: rest }),
            None => {
                let cur = out.last_mut().unwrap();
                if !cur.text.is_empty() {
                    cur.text.push('\n');
                }
                cur.text.push_str(t);
            }
        }
    }
    if out.len() > 1 && out[0].text.trim().is_empty() {
        out.remove(0);
    }
    out
}

struct LevelFit {
    size: f32,
    secs: Vec<(Option<(String, String)>, Vec<text::Line>)>,
}

fn level_fit(card: &Card, s: f32) -> LevelFit {
    let parts = level_parts(&card.frame, &card.rules_text);
    let runs: Vec<(Option<(String, String)>, Vec<Run>)> = parts.into_iter().map(|p| (p.head, text::tokenize(&p.text, &card.name, card.auto_italic_reminder, false))).collect();
    let tw = (C_PANEL.2 - 10.0) * s;
    let start = nz(card.text_size, 12.0) * PT_TO_PX * s;
    let measure = |size: f32| {
        let secs: Vec<(Option<(String, String)>, Vec<text::Line>)> = runs.iter().map(|(h, r)| (h.clone(), text::layout(r, tw, size))).collect();
        let total: f32 = secs.iter().map(|(h, l)| text::total_height(l) + S_PAD * 2.0 * s + if h.is_some() { C_BANNER * s } else { 0.0 }).sum();
        (total, secs)
    };
    let avail = (C_PANEL.3 - 4.0 - banner_room(card)) * s;
    let mut size = start;
    if measure(start).0 > avail {
        let (mut lo, mut hi) = (5.0 * s, start);
        for _ in 0..14 {
            let mid = (lo + hi) / 2.0;
            if measure(mid).0 <= avail { lo = mid } else { hi = mid }
        }
        size = lo;
    }
    LevelFit { size, secs: measure(size).1 }
}

fn render_levels(cx: &mut Ctx, img: &mut Img) {
    let s = cx.s;
    let frame = vertical_frame(cx, C_PANEL);
    if cx.card.borderless {
        art(cx, img, FULL_ART, None);
        keep_parts_text(cx, img, &frame, "class", &[(20.0, 22.0, 335.0, 36.0), C_PANEL, (20.0, 449.0, 335.0, 35.0)], Some(C_PANEL));
    } else {
        gfx::over(img, &frame, 0, 0);
        art(cx, img, C_ART, None);
        let (al, at, aw, ah) = C_ART;
        gfx::stroke_polyline(img, &[(al * s, at * s), ((al + aw) * s, at * s), ((al + aw) * s, (at + ah) * s), (al * s, (at + ah) * s)], 1.6 * s, [0, 0, 0, 200], true);
    }
    let (pl, pt_, pw, ph) = C_PANEL;
    gfx::stroke_polyline(img, &[(pl * s, pt_ * s), ((pl + pw) * s, pt_ * s), ((pl + pw) * s, (pt_ + ph) * s), (pl * s, (pt_ + ph) * s)], 1.6 * s, [0, 0, 0, 200], true);
    if cx.card.legendary {
        if let Some(c) = crown(cx) {
            gfx::over(img, &c, 0, 0);
        }
    }
    let cw = cost(cx, img, N_COST.0, N_COST.1, N_COST.2);
    title(cx, img, N_NAME, cw, 341.0);
    let rw = rarity(cx, img, N_RARITY.0, S_RARITY_TOP, N_RARITY.2);
    type_line(cx, img, S_TYPE, rw);
    let fit = level_fit(cx.card, s);
    let start = nz(cx.card.text_size, 12.0) * PT_TO_PX * s;
    cx.ratio = cx.ratio.min(fit.size / start);
    let mut y = (pt_ + 2.0 + banner_room(cx.card)) * s;
    let bottom = (pt_ + ph - 1.0) * s;
    let need: Vec<f32> = fit.secs.iter().map(|(_, l)| text::total_height(l) + S_PAD * 2.0 * s).collect();
    let banners = fit.secs.iter().filter(|(h, _)| h.is_some()).count() as f32 * C_BANNER * s;
    let extra = if fit.secs.is_empty() { 0.0 } else { ((bottom - y - banners - need.iter().sum::<f32>()) / fit.secs.len() as f32).max(0.0) };
    let bar = bar_texture(&frame, s, (60.0, 30.0, 300.0, 50.0));
    for (k, ((head, lines), n)) in fit.secs.iter().zip(need.iter()).enumerate() {
        let hh = n + extra;
        let sec_top = y;
        let sec_h = hh + if head.is_some() { C_BANNER * s } else { 0.0 };
        // striations: each later section a little darker
        if k > 0 {
            let a = (14 * k).min(42) as u8;
            gfx::fill_rect(img, (pl + 0.8) * s, sec_top, (pw - 1.6) * s, sec_h.min(bottom - sec_top), [60, 40, 20, a]);
        }
        if let Some((cst, label)) = head {
            let (bw, bh) = (((pw - 2.0) * s).round() as u32, (C_BANNER * s).round() as u32);
            let band = gfx::resize(&bar, bw.max(1), bh.max(1));
            gfx::over(img, &band, r((pl + 1.0) * s), r(y));
            let (x0, x1) = ((pl + 1.0) * s, (pl + pw - 1.0) * s);
            gfx::stroke_polyline(img, &[(x0, y), (x1, y), (x1, y + bh as f32), (x0, y + bh as f32)], 1.2 * s, [0, 0, 0, 220], true);
            let cy = y / s + C_BANNER / 2.0;
            if !cst.is_empty() {
                let codes = symbols::parse_cost(cst);
                let sym = 12.5;
                let wsym = codes.len() as f32 * (sym * 1.08) + 4.0;
                cost_of(cx, img, cst, pl + 6.0 + wsym, cy - C_BANNER / 2.0, C_BANNER, sym);
                text::draw_anchored(img, FontKind::Name, 11.0 * PT_TO_PX * s, (pl + 6.0 + wsym + 1.5) * s, cy * s + 0.5 * s, ":", cx.ink, 'l', 'm');
            }
            let size = text::fit_single_line(label, FontKind::SmallCaps, (pw - 50.0) * s, 11.0 * PT_TO_PX * s, 4.0);
            text::draw_anchored(img, FontKind::SmallCaps, size, (pl + pw - 6.0) * s, cy * s + 0.5 * s, label, cx.ink, 'r', 'm');
            y += bh as f32;
        }
        text::draw_lines_ink(img, lines, (pl + 5.0) * s, y, (pw - 10.0) * s, hh, fit.size, false, cx.text_ink);
        y += hh;
    }
    let tex = bar_texture(&frame, s, (60.0, 30.0, 300.0, 50.0));
    original_name(cx, img, N_ORIG_Y, 29.0, 316.0, Some(tex));
    pt(cx, img);
}

// ---- sideways cards: Battle, Split, Room, Aftermath -----------------------------------------
// Drawn on a landscape canvas (523 × 375 units) and turned onto the portrait card.
const B_ART: BoxF = (41.0, 15.0, 467.0, 345.0);
const B_NAME: BoxF = (67.0, 21.0, 0.0, 22.0);
const B_COST: (f32, f32, f32) = (484.0, 20.0, 23.0);
const B_TYPE: BoxF = (67.0, 219.0, 400.0, 22.0);
const B_RARITY: (f32, f32, f32) = (485.0, 220.0, 22.0);
const B_TEXT: BoxF = (69.0, 254.0, 398.0, 100.0);
const B_DEF: BoxF = (459.0, 322.0, 64.0, 52.0);

/// A context for a landscape canvas at scale `s`.
fn landscape<'a>(cx: &Ctx<'a>, card: &'a Card, s: f32) -> Ctx<'a> {
    Ctx { card, s, w: (BASE_H * s).round() as u32, h: (BASE_W * s).round() as u32, opts: cx.opts, ratio: 1.0, ink: cx.ink, name_ink: cx.name_ink, text_ink: cx.text_ink }
}

/// The Battle layout on its landscape canvas. `defense` draws the shield (Aftermath tops don't).
fn battle_canvas(cx: &mut Ctx, defense: bool) -> Img {
    let s = cx.s;
    let mut img = gfx::filled(cx.w, cx.h, [0, 0, 0, 255]);
    art(cx, &mut img, if cx.card.borderless { (0.0, 0.0, BASE_H, BASE_W) } else { B_ART }, None);
    let frame = frame_layers(cx, "battle", "card.png", false);
    let keep = text_keep(cx.card);
    if keep < 1.0 {
        let mut f = (*frame).clone();
        gfx::fade_rect(&mut f, 61.0 * s, 247.0 * s, 425.0 * s, 111.0 * s, keep);
        gfx::over(&mut img, &f, 0, 0);
    } else {
        gfx::over(&mut img, &frame, 0, 0);
    }
    let cw = cost(cx, &mut img, B_COST.0, B_COST.1, B_COST.2);
    title(cx, &mut img, B_NAME, cw, B_COST.0 - 3.0);
    let rw = rarity(cx, &mut img, B_RARITY.0, B_RARITY.1, B_RARITY.2);
    type_line(cx, &mut img, B_TYPE, rw);
    let def = cx.card.loyalty.trim().to_string();
    let text = if defense && !def.is_empty() { (B_TEXT.0, B_TEXT.1, B_TEXT.2 - 22.0, B_TEXT.3) } else { B_TEXT };
    text_box(cx, &mut img, text);
    if defense && !def.is_empty() {
        let (dl, dt, dw, dh) = B_DEF;
        let d = assets::scaled("battle/defense.png", (dw * s).round() as u32, (dh * s).round() as u32);
        gfx::over(&mut img, &d, r(dl * s), r(dt * s));
        let size = text::fit_single_line(&def, FontKind::Name, 26.0 * s, 15.0 * PT_TO_PX * s, 4.0);
        text::draw_anchored(&mut img, FontKind::Name, size, (dl + dw / 2.0 + 0.5) * s, (dt + dh / 2.0 + 1.5) * s, &def, [255, 255, 255, 255], 'm', 'm');
    }
    info_at(cx, &mut img, 46.0, 367.5, 367.5, if defense && !def.is_empty() { 452.0 } else { 505.0 }, 367.5);
    img
}

fn render_battle(cx: &mut Ctx, img: &mut Img) {
    let card = cx.card;
    let mut lc = landscape(cx, card, cx.s);
    let canvas = battle_canvas(&mut lc, true);
    cx.ratio = cx.ratio.min(lc.ratio);
    gfx::over(img, &gfx::rotate_ccw(&canvas), 0, 0);
}

/// The first half of a two-part card as a card of its own.
fn first_card(card: &Card) -> Card {
    let mut c = card.clone();
    c.frame = "normal".into();
    c.half = Default::default();
    c.transform_icon.clear();
    c
}

/// Split cards and Rooms: two half cards side by side, read sideways.
fn render_split(cx: &mut Ctx, img: &mut Img) {
    let s = cx.s;
    let (lw, lh) = ((BASE_H * s).round() as u32, (BASE_W * s).round() as u32);
    let mut canvas = gfx::filled(lw, lh, [0, 0, 0, 255]);
    let mut a = first_card(cx.card);
    let mut b = half_card(cx.card);
    if cx.card.frame == "room" {
        for c in [&mut a, &mut b] {
            if c.type_line.trim().is_empty() {
                c.type_line = "Enchantment \u{2014} Room".into();
            }
        }
    }
    let sub = Opts { scale: s * BASE_W / BASE_H, corners: Corners::Square, bleed_px: 0, ..cx.opts.clone() };
    let gap = (2.0 * s).round() as u32;
    let half_w = (lw - gap) / 2;
    for (i, c) in [a, b].iter().enumerate() {
        let rr = render(c, &sub);
        cx.ratio = cx.ratio.min(rr.text_ratio);
        let im = gfx::resize(&rr.img, half_w, lh);
        gfx::over(&mut canvas, &im, (i as u32 * (half_w + gap)) as i32, 0);
    }
    gfx::over(img, &gfx::rotate_ccw(&canvas), 0, 0);
}

/// Aftermath: the first half on top as usual, the second half below, read sideways.
fn render_aftermath(cx: &mut Ctx, img: &mut Img) {
    let s = cx.s;
    let (w, h) = (cx.w, cx.h);
    let top_h = h / 2;
    let sub_s = s * BASE_W / BASE_H;
    let mut a = first_card(cx.card);
    a.loyalty.clear();
    let mut lc = landscape(cx, &a, sub_s);
    let top = battle_canvas(&mut lc, false);
    cx.ratio = cx.ratio.min(lc.ratio);
    gfx::over(img, &gfx::resize(&top, w, top_h), 0, 0);
    let b = half_card(cx.card);
    let sub = Opts { scale: sub_s, corners: Corners::Square, bleed_px: 0, ..cx.opts.clone() };
    let rr = render(&b, &sub);
    cx.ratio = cx.ratio.min(rr.text_ratio);
    let bottom = gfx::rotate_ccw(&rr.img);
    gfx::over(img, &gfx::resize(&bottom, w, h - top_h), 0, top_h as i32);
}

/// A dungeon room: name, effect and the rooms it leads to.
pub struct Room {
    pub name: String,
    pub text: String,
    pub next: Vec<usize>,
    pub level: usize,
}

/// Parse "Room — effect (Leads to: A, B)" lines. Without "Leads to", blank lines separate
/// levels and each room leads to the rooms below it.
pub fn dungeon_rooms(rules: &str) -> Vec<Room> {
    let mut rooms: Vec<Room> = vec![];
    let mut leads: Vec<Vec<String>> = vec![];
    let mut level = 0usize;
    let mut blank = false;
    for line in rules.lines() {
        let t = line.trim();
        if t.is_empty() {
            blank = true;
            continue;
        }
        if blank && !rooms.is_empty() {
            level += 1;
        }
        blank = false;
        let (name, rest) = t.split_once(" \u{2014} ").or_else(|| t.split_once(" - ")).unwrap_or((t, ""));
        let mut text = rest.trim().to_string();
        let mut to = vec![];
        if let Some(i) = text.find("(Leads to:") {
            let inner = text[i + 10..].trim_end_matches(')').to_string();
            to = inner.split(',').map(|x| x.trim().trim_end_matches(')').to_string()).filter(|x| !x.is_empty()).collect();
            text = text[..i].trim().to_string();
        }
        rooms.push(Room { name: name.trim().to_string(), text, next: vec![], level });
        leads.push(to);
    }
    let explicit = leads.iter().any(|l| !l.is_empty());
    if explicit {
        for (i, l) in leads.iter().enumerate() {
            rooms[i].next = l.iter().filter_map(|n| rooms.iter().position(|r| r.name.eq_ignore_ascii_case(n))).collect();
        }
        // level = longest path from the first room
        for r in rooms.iter_mut() {
            r.level = 0;
        }
        for _ in 0..rooms.len() {
            let mut changed = false;
            for i in 0..rooms.len() {
                let lv = rooms[i].level;
                for j in rooms[i].next.clone() {
                    if j != i && rooms[j].level < lv + 1 {
                        rooms[j].level = lv + 1;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    } else {
        let maxl = rooms.iter().map(|r| r.level).max().unwrap_or(0);
        if maxl == 0 && rooms.len() > 1 {
            for (i, r) in rooms.iter_mut().enumerate() {
                r.level = i;
            }
        }
        let n = rooms.len();
        for i in 0..n {
            let lv = rooms[i].level;
            let below: Vec<usize> = (0..n).filter(|&j| rooms[j].level == lv + 1).collect();
            let here: Vec<usize> = (0..n).filter(|&j| rooms[j].level == lv).collect();
            if below.is_empty() {
                continue;
            }
            // connect to rooms whose horizontal span overlaps this one's
            let k = here.iter().position(|&j| j == i).unwrap_or(0) as f32;
            let (a0, a1) = (k / here.len() as f32, (k + 1.0) / here.len() as f32);
            rooms[i].next = below
                .iter()
                .enumerate()
                .filter(|(m, _)| {
                    let (b0, b1) = (*m as f32 / below.len() as f32, (*m as f32 + 1.0) / below.len() as f32);
                    b0 < a1 - 0.001 && b1 > a0 + 0.001
                })
                .map(|(_, &j)| j)
                .collect();
        }
    }
    rooms
}

struct RoomBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

const DG_OUT: f32 = 7.0; // outer wall thickness
const DG_WALL_H: f32 = 12.0; // wall between levels
const DG_WALL_V: f32 = 9.0; // wall between rooms on one level
const DG_PAD: f32 = 4.0;

/// Text of one room: "Name  effect" on one line when it fits, else the name above the effect.
fn room_lines(room: &Room, card_name: &str, w: f32, size: f32) -> Vec<text::Line> {
    let name: Vec<Run> = text::smart_quotes(&room.name)
        .split_whitespace()
        .enumerate()
        .flat_map(|(i, wd)| {
            let mut v = vec![];
            if i > 0 {
                v.push(Run { kind: RunKind::Space, text: " ".into(), italic: false, bold: false });
            }
            v.push(Run { kind: RunKind::Word, text: wd.to_string(), italic: false, bold: true });
            v
        })
        .collect();
    let body = text::tokenize(&room.text, card_name, true, false);
    if body.is_empty() {
        return text::layout(&name, w, size);
    }
    let mut inline = name.clone();
    for _ in 0..2 {
        inline.push(Run { kind: RunKind::Space, text: " ".into(), italic: false, bold: false });
    }
    inline.extend(body.iter().cloned());
    let one = text::layout(&inline, w, size);
    if one.len() == 1 {
        return one;
    }
    let name_lines = text::layout(&name, w, size);
    let n = name_lines.len();
    let mut lines = name_lines;
    let mut rest = text::layout(&body, w, size);
    if let Some(f) = rest.first_mut() {
        f.gap_before = size * 0.04;
    }
    lines.extend(rest);
    let _ = n;
    lines
}

fn dg_inner(top: f32) -> BoxF {
    let (l, t, w, h) = DG_BODY;
    (l + DG_OUT, t + DG_OUT + top, w - 2.0 * DG_OUT, h - 2.0 * DG_OUT - top)
}

/// Room boxes (pixels). Levels get the height their text needs, spare room shared out.
fn dungeon_layout(rooms: &[Room], card_name: &str, s: f32, top: f32, size: f32) -> (Vec<RoomBox>, bool) {
    let (l, t, w, h) = dg_inner(top);
    let (l, t, w, h) = (l * s, t * s, w * s, h * s);
    let levels = rooms.iter().map(|r| r.level).max().map(|m| m + 1).unwrap_or(1);
    let mut out: Vec<RoomBox> = rooms.iter().map(|_| RoomBox { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }).collect();
    let gap_x = DG_WALL_V * s;
    let mut need = vec![size * 1.2; levels];
    for lv in 0..levels {
        let ids: Vec<usize> = (0..rooms.len()).filter(|&i| rooms[i].level == lv).collect();
        let n = ids.len().max(1) as f32;
        let bw = (w - gap_x * (n - 1.0)) / n;
        for (k, &i) in ids.iter().enumerate() {
            out[i] = RoomBox { x: l + k as f32 * (bw + gap_x), y: 0.0, w: bw, h: 0.0 };
            let lines = room_lines(&rooms[i], card_name, bw - 2.0 * DG_PAD * s, size);
            need[lv] = need[lv].max(text::total_height(&lines) + 2.0 * DG_PAD * s);
        }
    }
    let walls = DG_WALL_H * s * (levels as f32 - 1.0);
    let used: f32 = need.iter().sum::<f32>() + walls;
    let fits = used <= h;
    let extra = ((h - used) / levels as f32).max(0.0);
    let mut y = t;
    let mut level_y = vec![];
    for n in &need {
        level_y.push((y, n + extra));
        y += n + extra + DG_WALL_H * s;
    }
    for (i, r) in rooms.iter().enumerate() {
        let (yy, hh) = level_y[r.level];
        out[i].y = yy;
        out[i].h = hh;
    }
    (out, fits)
}

/// Common text size for all rooms (so they match), and how much it shrank.
fn dungeon_fit(card: &Card, s: f32) -> (f32, f32) {
    let rooms = dungeon_rooms(&card.rules_text);
    let top = banner_room(card);
    let start = nz(card.text_size, 11.0) * PT_TO_PX * s;
    let fits = |size: f32| dungeon_layout(&rooms, &card.name, s, top, size).1;
    if rooms.is_empty() || fits(start) {
        return (start, 1.0);
    }
    let (mut lo, mut hi) = (4.0 * s, start);
    for _ in 0..14 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) { lo = mid } else { hi = mid }
    }
    (lo, lo / start)
}

/// A dungeon texture in the card's color(s), scaled to w x h.
fn dg_tex(cx: &Ctx, suffix: &str, w: u32, h: u32) -> Arc<Img> {
    let card = cx.card;
    let a = color_asset("dungeon", suffix, &card.color, false, w, h).unwrap_or_else(|| assets::scaled(&format!("dungeon/c{suffix}"), w, h));
    if !card.color2.is_empty() && card.color2 != card.color {
        if let Some(b) = color_asset("dungeon", suffix, &card.color2, false, w, h) {
            return blend_cached(format!("dungeon/{suffix}|{}|{}|{w}x{h}", card.color, card.color2), &a, &b);
        }
    }
    a
}

fn body_px(s: f32) -> (i32, i32, u32, u32) {
    let (l, t, w, h) = DG_BODY;
    (r(l * s), r(t * s), (w * s).round() as u32, (h * s).round() as u32)
}

/// Frame with the stone walls filling the whole map area (rooms get cut in later).
fn dungeon_frame(cx: &Ctx) -> Arc<Img> {
    let (w, h, s) = (cx.w, cx.h, cx.s);
    let key = format!("dungeon2|{}|{}|{w}x{h}", cx.card.color, cx.card.color2);
    cached_layer(key, || {
        let mut out = (*frame_layers(cx, "dungeon", "card.jpg", false)).clone();
        let (bx, by, bw, bh) = body_px(s);
        let wall = dg_tex(cx, "dark.jpg", bw, bh);
        gfx::over(&mut out, &wall, bx, by);
        out
    })
}

/// Paste a piece of a body-sized texture at the same spot (keeps textures continuous).
fn body_piece(img: &mut Img, tex: &Img, s: f32, x: f32, y: f32, w: f32, h: f32) {
    let (bx, by, bw, bh) = body_px(s);
    let x0 = (x.round() as i32 - bx).clamp(0, bw as i32 - 1) as u32;
    let y0 = (y.round() as i32 - by).clamp(0, bh as i32 - 1) as u32;
    let ww = (w.round() as u32).min(bw - x0).max(1);
    let hh = (h.round() as u32).min(bh - y0).max(1);
    let piece = gfx::crop(tex, x0, y0, ww, hh);
    gfx::over(img, &piece, bx + x0 as i32, by + y0 as i32);
}

fn render_dungeon(cx: &mut Ctx, img: &mut Img) {
    let s = cx.s;
    let frame = dungeon_frame(cx);
    if cx.card.borderless {
        // art behind the whole card; the rooms float over it on a darkened map area
        art(cx, img, FULL_ART, None);
        let plain = frame_layers(cx, "dungeon", "card.jpg", false);
        keep_parts(cx, img, &plain, "dungeon", &[(14.0, 18.0, 347.0, 42.0)]);
        let (bl, bt, bw, bh) = DG_BODY;
        gfx::fill_rect(img, bl * s, bt * s, bw * s, bh * s, [10, 10, 14, 110]);
    } else {
        gfx::over(img, &frame, 0, 0);
    }
    // name: white and centered on the dark plate, like the printed dungeons
    let cw = cost(cx, img, N_COST.0, N_COST.1, N_COST.2);
    {
        let name = text::smart_quotes(&cx.card.name);
        let start = nz(cx.card.name_size, 16.0) * PT_TO_PX * s;
        let room = if cw > 0.0 { (N_COST.0 - cw - 6.0 - 32.0) * s } else { 300.0 * s };
        let size = text::fit_single_line(&name, FontKind::SmallCaps, room, start, 4.0);
        let tw = text::width(FontKind::SmallCaps, size, &name);
        let x = if cw > 0.0 { 32.0 * s } else { 187.5 * s - tw / 2.0 };
        let base = (N_NAME.1 + N_NAME.3 / 2.0 + 1.0) * s + 0.355 * size;
        text::draw(img, FontKind::SmallCaps, size, x, base, &name, cx.name_ink.unwrap_or([255, 255, 255, 255]));
    }
    let rooms = dungeon_rooms(&cx.card.rules_text);
    let (size, ratio) = dungeon_fit(cx.card, s);
    cx.ratio = cx.ratio.min(ratio);
    let (boxes, _) = dungeon_layout(&rooms, &cx.card.name, s, banner_room(cx.card), size);
    let (_, _, bw, bh) = body_px(s);
    let floor = assets::scaled("dungeon/floor.jpg", bw, bh);
    let grid = dg_tex(cx, "grid.png", bw, bh);
    let light = dg_tex(cx, "light.jpg", bw, bh);
    let mut floor_img = (*floor).clone();
    gfx::over(&mut floor_img, &grid, 0, 0);
    let rim = 1.6 * s;
    for b in &boxes {
        // bevel: a light rim around the room, then the floor with a soft shadow from the walls
        body_piece(img, &light, s, b.x - rim, b.y - rim, b.w + 2.0 * rim, b.h + 2.0 * rim);
        body_piece(img, &floor_img, s, b.x, b.y, b.w, b.h);
        let sh = (4.0 * s).max(2.0);
        for k in 0..sh.ceil() as i32 {
            let a = (90.0 * (1.0 - k as f32 / sh)) as u8;
            gfx::fill_rect(img, b.x, b.y + k as f32, b.w, 1.0, [0, 0, 0, a]);
            gfx::fill_rect(img, b.x + k as f32, b.y, 1.0, b.h, [0, 0, 0, a / 2]);
        }
    }
    // arrows sit on the walls between connected rooms
    let arrow_img = {
        let sz = (25.0 * s).round().max(4.0) as u32;
        assets::scaled("dungeon/arrow.png", sz, sz)
    };
    let mut placed: Vec<(i32, i32)> = vec![];
    for (i, room) in rooms.iter().enumerate() {
        let a = &boxes[i];
        for &j in &room.next {
            let b = &boxes[j];
            let (o0, o1) = (a.x.max(b.x), (a.x + a.w).min(b.x + b.w));
            let x = if o1 > o0 { (o0 + o1) / 2.0 } else { b.x + b.w / 2.0 };
            let y = b.y - DG_WALL_H * s / 2.0;
            let key = ((x / 4.0) as i32, (y / 4.0) as i32);
            if placed.contains(&key) {
                continue;
            }
            placed.push(key);
            let aw = arrow_img.width() as f32;
            gfx::over(img, &arrow_img, r(x - aw / 2.0), r(y - aw / 2.0));
        }
    }
    for (room, b) in rooms.iter().zip(boxes.iter()) {
        let lines = room_lines(room, &cx.card.name, b.w - 2.0 * DG_PAD * s, size);
        text::draw_lines_ink(img, &lines, b.x + DG_PAD * s, b.y, b.w - 2.0 * DG_PAD * s, b.h, size, true, cx.text_ink);
    }
    let tex = gfx::crop(&floor, 0, 0, (240.0 * s) as u32, (20.0 * s) as u32);
    original_name(cx, img, N_ORIG_Y, 29.0, 316.0, Some(tex));
}

/// Points around a rounded rectangle (for outlining).
fn rounded_points(x: f32, y: f32, w: f32, h: f32, rad: f32) -> Vec<(f32, f32)> {
    let mut pts = vec![];
    let corners = [(x + w - rad, y + rad, -90.0f32), (x + w - rad, y + h - rad, 0.0), (x + rad, y + h - rad, 90.0), (x + rad, y + rad, 180.0)];
    for (cxx, cyy, a0) in corners {
        for k in 0..=6 {
            let a = (a0 + k as f32 * 15.0).to_radians();
            pts.push((cxx + rad * a.cos(), cyy + rad * a.sin()));
        }
    }
    pts
}

#[cfg(test)]
mod level_tests {
    use super::*;

    #[test]
    fn class_levels() {
        let l = level_parts("class", "Level one text.\n{1}{G}: Level 2\nSecond.\n{3}{G}: Level 3\nThird.");
        assert_eq!(l.len(), 3);
        assert!(l[0].head.is_none());
        assert_eq!(l[1].head.as_ref().unwrap().1, "LEVEL 2");
        assert_eq!(l[2].text.trim(), "Third.");
    }

    #[test]
    fn case_parts() {
        let l = level_parts("case", "When this enters, do it.\nTo solve — You control seven lands.\nSolved — Draw a card.");
        assert_eq!(l.len(), 3);
        assert_eq!(l[1].head.as_ref().unwrap().1, "TO SOLVE");
        assert_eq!(l[2].head.as_ref().unwrap().1, "SOLVED");
    }

    #[test]
    fn rotate() {
        let mut img = crate::gfx::Img::new(3, 2).unwrap();
        img.data_mut()[0..4].copy_from_slice(&[255, 0, 0, 255]); // (0,0)
        let r = crate::gfx::rotate_ccw(&img);
        assert_eq!((r.width(), r.height()), (2, 3));
        // (0,0) lands at (0, w-1) = (0,2)
        let i = (2 * 2) * 4;
        assert_eq!(&r.data()[i..i + 4], &[255, 0, 0, 255]);
    }
}
