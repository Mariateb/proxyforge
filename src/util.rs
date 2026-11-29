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
pub const FILTERS: [&str; 8] = ["All cards", "To do", "Done", "Missing art", "Original flavor text", "No proxy name", "Small text", "Duplicates"];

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
        art: !art_exists && crate::render::art_box(card).2 > 0.0,
        flavor: !card.full_image && !card.original_flavor.trim().is_empty() && card.flavor_text.trim() == card.original_flavor.trim(),
        name: !card.full_image && !card.original_name.is_empty() && card.name.trim().to_lowercase() == card.original_name.trim().to_lowercase(),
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

/// Make tokens two-sided. `ids` are the tokens to use (in list order).
/// `same`: each token gets a copy of itself on the back. Otherwise copies are paired with
/// other tokens (the first half of all copies on the fronts, the second half on the backs),
/// so the same token rarely ends up on both sides. A leftover odd copy stays one-sided.
/// Returns the new card list and a short description of each pairing.
pub fn pair_tokens(cards: &[Card], ids: &[String], same: bool) -> (Vec<Card>, Vec<String>) {
    let mut out: Vec<Card> = cards.to_vec();
    let mut summary = vec![];
    let use_ids: Vec<String> = cards.iter().filter(|c| ids.contains(&c.id) && !c.back_only && c.back.is_empty() && c.copies > 0).map(|c| c.id.clone()).collect();
    if use_ids.is_empty() {
        return (out, summary);
    }
    let name_of = |id: &str| cards.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
    // one back-only copy of each token used as a back
    let mut back_copy: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut new_backs: Vec<(String, Card)> = vec![]; // (insert after this id, card)
    let mut make_back = |id: &str, out: &Vec<Card>| -> String {
        if let Some(b) = back_copy.get(id) {
            return b.clone();
        }
        let src = out.iter().find(|c| c.id == id).unwrap();
        let mut b = src.clone_new();
        b.back_only = true;
        b.back.clear();
        b.copies = 1;
        b.done = src.done;
        let bid = b.id.clone();
        back_copy.insert(id.to_string(), bid.clone());
        new_backs.push((id.to_string(), b));
        bid
    };
    // (front token, back token or None, count)
    let mut pairs: Vec<(String, Option<String>, i64)> = vec![];
    if same {
        for id in &use_ids {
            let n = cards.iter().find(|c| &c.id == id).map(|c| c.copies).unwrap_or(0);
            pairs.push((id.clone(), Some(id.clone()), n));
        }
    } else {
        let list: Vec<String> = use_ids.iter().flat_map(|id| std::iter::repeat_n(id.clone(), cards.iter().find(|c| &c.id == id).map(|c| c.copies.max(0) as usize).unwrap_or(0))).collect();
        let fronts_n = list.len().div_ceil(2);
        let (fronts, backs) = list.split_at(fronts_n);
        for (i, f) in fronts.iter().enumerate() {
            let b = backs.get(i).cloned();
            match pairs.iter_mut().find(|p| &p.0 == f && p.1 == b) {
                Some(p) => p.2 += 1,
                None => pairs.push((f.clone(), b, 1)),
            }
        }
    }
    // build the fronts: the original card takes its first pairing, clones take the others
    let mut used_original: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut extra_fronts: Vec<(String, Card)> = vec![];
    for (f, b, n) in &pairs {
        let bid = b.as_ref().map(|b| make_back(b, &out));
        summary.push(match b {
            Some(b) => format!("{n}× {}  ↻  {}", name_of(f), name_of(b)),
            None => format!("{n}× {}  (one-sided, odd one out)", name_of(f)),
        });
        if used_original.insert(f.clone()) {
            if let Some(c) = out.iter_mut().find(|c| &c.id == f) {
                c.copies = *n;
                c.back = bid.unwrap_or_default();
            }
        } else {
            let src = out.iter().find(|c| &c.id == f).unwrap();
            let mut c = src.clone_new();
            c.copies = *n;
            c.back = bid.unwrap_or_default();
            extra_fronts.push((f.clone(), c));
        }
    }
    for (after, c) in extra_fronts.into_iter().chain(new_backs) {
        let pos = out.iter().rposition(|x| x.id == after).map(|p| p + 1).unwrap_or(out.len());
        out.insert(pos, c);
    }
    // tokens whose copies all went to the back side: their back copy replaces them
    out.retain(|c| !(use_ids.contains(&c.id) && !used_original.contains(&c.id)));
    (out, summary)
}

#[cfg(test)]
mod pair_tests {
    use super::*;
    fn tok(name: &str, n: i64) -> Card {
        Card { name: name.into(), token: true, copies: n, ..Default::default() }
    }
    fn count(out: &[Card]) -> (i64, i64) {
        let fronts: i64 = out.iter().filter(|c| !c.back_only).map(|c| c.copies).sum();
        let backed: i64 = out.iter().filter(|c| !c.back_only && !c.back.is_empty()).map(|c| c.copies).sum();
        (fronts, backed)
    }
    #[test]
    fn different() {
        let cards = vec![tok("Ogre", 4), tok("Wall", 3), tok("Spirit", 2)];
        let ids: Vec<String> = cards.iter().map(|c| c.id.clone()).collect();
        let (out, sum) = pair_tokens(&cards, &ids, false);
        // 9 token faces -> 5 physical cards, 4 of them two-sided
        assert_eq!(count(&out), (5, 4), "{sum:?}");
        for c in out.iter().filter(|c| !c.back.is_empty()) {
            let b = out.iter().find(|x| x.id == c.back).unwrap();
            assert!(b.back_only);
            assert_ne!(b.name, c.name, "{sum:?}");
        }
    }
    #[test]
    fn same() {
        let cards = vec![tok("Ogre", 4), tok("Wall", 3)];
        let ids: Vec<String> = cards.iter().map(|c| c.id.clone()).collect();
        let (out, _) = pair_tokens(&cards, &ids, true);
        assert_eq!(count(&out), (7, 7));
        assert_eq!(out.len(), 4);
    }
}
