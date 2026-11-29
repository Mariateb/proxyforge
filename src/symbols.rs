//! Mana and tap symbols (from the MSE symbol fonts), with numbers drawn on a blank disc.

use crate::assets;
use crate::gfx::{self, Img};
use crate::text::{self, FontKind};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

const HYBRID_PAIRS: [&str; 10] = ["wu", "ub", "br", "rg", "gw", "wb", "ur", "bg", "rw", "gu"];

fn is_number(c: &str) -> bool {
    if c == "½" {
        return true;
    }
    let mut parts = c.splitn(2, '.');
    let a = parts.next().unwrap_or("");
    let b = parts.next();
    !a.is_empty() && a.chars().all(|ch| ch.is_ascii_digit()) && b.map(|b| !b.is_empty() && b.chars().all(|ch| ch.is_ascii_digit())).unwrap_or(true)
}

/// (file in folder, text to draw on a blank disc)
fn symbol_file(code: &str, folder: &str) -> (String, Option<String>) {
    let c = code.trim().to_uppercase().replace(['{', '}'], "");
    let lc = c.to_lowercase();
    let ok = |name: &str| assets::exists(&format!("{folder}/{name}"));
    let simple = match c.as_str() {
        "T" => Some("mana_t.png"),
        "Q" => Some("mana_q.png"),
        "E" => Some("energy.png"),
        "S" => Some("mana_s.png"),
        "C" => Some("mana_c.png"),
        "X" => Some("mana_x.png"),
        "Y" => Some("mana_y.png"),
        "Z" => Some("mana_z.png"),
        "∞" => Some("mana_infinite.png"),
        "CHAOS" => Some("mana_chaos.png"),
        "PW" => Some("planeswalker.png"),
        _ => None,
    };
    if let Some(s) = simple {
        if ok(s) {
            return (s.into(), None);
        }
    }
    if c.len() == 1 && "WUBRG".contains(c.as_str()) {
        return (format!("mana_{lc}.png"), None);
    }
    if is_number(&c) {
        return ("mana_circle.png".into(), Some(c));
    }
    let parts: Vec<&str> = lc.split('/').collect();
    if parts.len() == 2 {
        let (a, b) = (parts[0], parts[1]);
        if b == "p" || a == "p" || a == "h" {
            let col = if b == "p" { a } else { b };
            let name = format!("mana_phy{col}.png");
            if ok(&name) {
                return (name, None);
            }
        }
        if a == "2" {
            let name = format!("mana_2{b}.png");
            if ok(&name) {
                return (name, None);
            }
        }
        if a == "c" && ok(&format!("mana_c{b}.png")) {
            return (format!("mana_c{b}.png"), None);
        }
        let pair = format!("{a}{b}");
        let rev = format!("{b}{a}");
        if HYBRID_PAIRS.contains(&pair.as_str()) && ok(&format!("mana_{pair}.png")) {
            return (format!("mana_{pair}.png"), None);
        }
        if HYBRID_PAIRS.contains(&rev.as_str()) && ok(&format!("mana_{rev}.png")) {
            return (format!("mana_{rev}.png"), None);
        }
    }
    if parts.len() == 3 {
        let name = format!("mana_{}.png", parts.concat());
        if ok(&name) {
            return (name, None);
        }
    }
    ("mana_circle.png".into(), Some(c))
}

static CACHE: LazyLock<Mutex<HashMap<(String, u32, bool), Arc<Img>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// A symbol rendered at `height` pixels.
pub fn symbol(code: &str, height: u32, large: bool) -> Arc<Img> {
    let key = (code.to_string(), height, large);
    if let Some(i) = CACHE.lock().unwrap().get(&key) {
        return i.clone();
    }
    let folder = if large { "mana_large" } else { "mana_small" };
    let (mut fname, mut txt) = symbol_file(code, folder);
    if !assets::exists(&format!("{folder}/{fname}")) {
        fname = "mana_circle.png".into();
        txt = Some(code.to_string());
    }
    let base = assets::image(&format!("{folder}/{fname}"));
    let h = height.max(2) as f32;
    // hybrid symbols are drawn slightly larger in MSE
    let extra = if base.width() as f32 > base.height() as f32 * 0.99 && base.width() > 190 { 1.07 } else { 1.0 };
    let th = (h * extra).round() as u32;
    let w = ((base.width() as f32 * th as f32 / base.height() as f32).round() as u32).max(2);
    let mut im = gfx::resize(&base, w, th);
    if let Some(t) = txt {
        let disc_h = if large { th as f32 * 165.0 / 178.0 } else { th as f32 };
        let n = t.chars().count();
        let target_h = disc_h * if n == 1 { 0.66 } else if n == 2 { 0.58 } else { 0.46 };
        let max_w = disc_h * if n == 1 { 0.62 } else { 0.80 };
        let gh = text::ascent_of(FontKind::Body, 100.0, &t).max(1.0);
        let gw = text::width(FontKind::Body, 100.0, &t).max(1.0);
        let size = (target_h * 100.0 / gh).min(max_w * 100.0 / gw);
        let tw = text::width(FontKind::Body, size, &t);
        let glyph_h = text::ascent_of(FontKind::Body, size, &t);
        let x = (w as f32 - tw) / 2.0;
        let base_y = (disc_h + glyph_h) / 2.0;
        text::draw(&mut im, FontKind::Body, size, x, base_y, &t, [0, 0, 0, 255]);
    }
    let a = Arc::new(im);
    CACHE.lock().unwrap().insert(key, a.clone());
    a
}

pub fn symbol_width(code: &str, height: u32) -> f32 {
    symbol(code, height, false).width() as f32
}

/// "{2}{W}{U}" or "2WU" -> ["2", "W", "U"]
pub fn parse_cost(cost: &str) -> Vec<String> {
    let cost = cost.trim();
    if cost.is_empty() {
        return vec![];
    }
    if cost.contains('{') {
        let mut out = vec![];
        let mut rest = cost;
        while let Some(i) = rest.find('{') {
            if let Some(j) = rest[i..].find('}') {
                out.push(rest[i + 1..i + j].to_string());
                rest = &rest[i + j + 1..];
            } else {
                break;
            }
        }
        return out;
    }
    let up = cost.to_uppercase();
    let mut out = vec![];
    let mut num = String::new();
    for ch in up.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
            continue;
        }
        if !num.is_empty() {
            out.push(std::mem::take(&mut num));
        }
        if "WUBRGCXSTQE".contains(ch) {
            out.push(ch.to_string());
        }
    }
    if !num.is_empty() {
        out.push(num);
    }
    out
}

/// Does `{code}` have a symbol picture (numbers count)?
pub fn is_known(code: &str) -> bool {
    let (f, t) = symbol_file(code, "mana_small");
    !(f == "mana_circle.png" && t.map(|x| !is_number(&x)).unwrap_or(false))
}
