//! Art-to-card matching by file name, and the progress tracker.

use crate::model::Card;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

pub const IMAGE_EXT: [&str; 8] = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];

/// "Captain Murasa's Dipper (v2).PNG" -> "captainmurasasdipperv2"
pub fn norm(text: &str) -> String {
    text.nfkd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).flat_map(|c| c.to_lowercase()).filter(|c| c.is_ascii_alphanumeric()).collect()
}

fn keys(card: &Card) -> Vec<(String, u32)> {
    let mut out = vec![];
    for (name, weight) in [(&card.name, 2u32), (&card.original_name, 1)] {
        if name.is_empty() {
            continue;
        }
        out.push((norm(name), weight));
        if let Some((a, _)) = name.split_once(',') {
            out.push((norm(a), weight));
        }
    }
    out.into_iter().filter(|(k, _)| k.len() >= 3).collect()
}

pub fn list_images(folder: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![folder.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|x| x.to_str()).map(|x| IMAGE_EXT.contains(&x.to_lowercase().as_str())).unwrap_or(false) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

fn clean_stem(p: &Path) -> String {
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let low = stem.to_lowercase();
    let mut cut = stem.len();
    // drop suffixes like " (1)", "_v2", " - copy", " art", " final", " hd"
    for suf in ["copy", "copie", "art", "final", "hd"] {
        if low.ends_with(suf) {
            cut = cut.min(stem.len() - suf.len());
        }
    }
    let t = stem[..cut].trim_end_matches([' ', '_', '-']).to_string();
    let t2 = if let Some(i) = t.rfind('(') { if t.ends_with(')') && t[i + 1..t.len() - 1].chars().all(|c| c.is_ascii_digit()) { t[..i].to_string() } else { t.clone() } } else { t.clone() };
    let lt = t2.to_lowercase();
    let t3 = match lt.rfind('v') {
        Some(i) if i > 0 && lt[i + 1..].chars().all(|c| c.is_ascii_digit()) && i + 1 < lt.len() && " _-".contains(&lt[i - 1..i]) => t2[..i].to_string(),
        _ => t2,
    };
    norm(&t3)
}

/// ({card id: image}, unmatched images). Exact names win, then the longest partial match.
pub fn match_art(cards: &[Card], images: &[PathBuf]) -> (HashMap<String, PathBuf>, Vec<PathBuf>) {
    let stems: Vec<(PathBuf, String)> = images.iter().map(|p| (p.clone(), clean_stem(p))).collect();
    let mut scored: Vec<(u32, String, PathBuf)> = vec![];
    for c in cards {
        let ks = keys(c);
        let mut best: Option<(u32, PathBuf)> = None;
        for (img, st) in &stems {
            if st.is_empty() {
                continue;
            }
            let mut score = 0;
            for (k, bonus) in &ks {
                if st == k {
                    score = score.max(1000 * bonus + k.len() as u32);
                } else if st.len() >= 4 && k.len() >= 4 && (k.contains(st.as_str()) || st.contains(k.as_str())) {
                    score = score.max(st.len().min(k.len()) as u32 * bonus);
                }
            }
            if score > 0 && best.as_ref().map(|(b, _)| score > *b).unwrap_or(true) {
                best = Some((score, img.clone()));
            }
        }
        if let Some((sc, img)) = best {
            scored.push((sc, c.id.clone(), img));
        }
    }
    let mut result = HashMap::new();
    for (_, id, img) in scored {
        result.insert(id, img);
    }
    let used: std::collections::HashSet<&PathBuf> = result.values().collect();
    let unmatched = images.iter().filter(|i| !used.contains(i)).cloned().collect();
    (result, unmatched)
}

// ---- progress ------------------------------------------------------------------------
pub const FILTERS: [&str; 7] = ["All cards", "To do", "Done", "Missing art", "Original flavor text", "No proxy name", "Small text"];

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Issues {
    pub art: bool,
    pub flavor: bool,
    pub name: bool,
    pub text: bool,
}

impl Issues {
    pub fn any(&self) -> bool {
        self.art || self.flavor || self.name || self.text
    }
}

pub fn issues(card: &Card, art_exists: bool, small_text: bool) -> Issues {
    Issues {
        art: !art_exists && card.frame != "dungeon",
        flavor: !card.original_flavor.trim().is_empty() && card.flavor_text.trim() == card.original_flavor.trim(),
        name: !card.original_name.is_empty() && card.name.trim().to_lowercase() == card.original_name.trim().to_lowercase(),
        text: small_text,
    }
}

pub fn status_text(card: &Card, i: Issues) -> String {
    if card.done {
        return "✔ done".into();
    }
    if !i.any() {
        return "✔ ready".into();
    }
    let mut v = vec![];
    if i.art {
        v.push("art");
    }
    if i.name {
        v.push("name");
    }
    if i.flavor {
        v.push("flavor");
    }
    if i.text {
        v.push("small text");
    }
    format!("needs {}", v.join(", "))
}

pub fn matches(filter: &str, card: &Card, i: Issues) -> bool {
    match filter {
        "Done" => card.done || !i.any(),
        "To do" => !card.done && i.any(),
        "Missing art" => i.art && !card.done,
        "Original flavor text" => i.flavor && !card.done,
        "No proxy name" => i.name && !card.done,
        "Small text" => i.text && !card.done,
        _ => true,
    }
}

pub const CARD_TYPES: [&str; 10] = ["Artifact", "Creature", "Enchantment", "Planeswalker", "Battle", "Instant", "Sorcery", "Land", "Kindred", "Dungeon"];
pub const TYPE_FILTERS: [&str; 10] = ["All types", "Creature", "Artifact", "Enchantment", "Instant", "Sorcery", "Planeswalker", "Land", "Token", "Not a token"];

/// Short type label for the card list: card types only (no supertypes or subtypes), with "Token" in front for tokens.
pub fn card_types(c: &crate::model::Card) -> String {
    let main = c.type_line.split(['\u{2014}', '-']).next().unwrap_or("").to_lowercase();
    let mut out: Vec<&str> = CARD_TYPES.iter().copied().filter(|t| main.split_whitespace().any(|w| w == t.to_lowercase() || (*t == "Kindred" && w == "tribal"))).collect();
    if out.is_empty() && c.is_planeswalker() {
        out.push("Planeswalker");
    }
    let mut s = out.join(" ");
    if c.is_token() {
        s = if s.is_empty() { "Token".into() } else { format!("Token {s}") };
    }
    s
}

pub fn type_matches(filter: &str, c: &crate::model::Card) -> bool {
    match filter {
        "All types" => true,
        "Token" => c.is_token(),
        "Not a token" => !c.is_token(),
        t => card_types(c).split_whitespace().any(|w| w == t),
    }
}
