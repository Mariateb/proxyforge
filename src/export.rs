//! Print export: PDF sheets (cut marks, bleed, printer calibration), PNG files, test page, page previews.

use crate::gfx::{self, Img};
use crate::model::{Card, Project, ProjectSettings};
use crate::render::{self, Corners, Opts, BASE_W};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const CARD_W_MM: f32 = 63.0;
pub const CARD_H_MM: f32 = 88.0;
const MM: f32 = 72.0 / 25.4;
pub const PAGE_SIZES: [&str; 4] = ["A4", "Letter", "A4 landscape", "Letter landscape"];

pub fn page_mm(name: &str) -> (f32, f32) {
    match name {
        "Letter" => (215.9, 279.4),
        "A4 landscape" => (297.0, 210.0),
        "Letter landscape" => (279.4, 215.9),
        _ => (210.0, 297.0),
    }
}

pub fn dpi_for_scale(scale: f32) -> f32 {
    BASE_W * scale / (CARD_W_MM / 25.4)
}

pub fn safe_filename(name: &str) -> String {
    let s: String = name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "card".into() } else { s }
}

/// Every printed front, repeated by its copies. Cards that only exist as another card's
/// back face are left out (they print behind their front).
pub fn expand(cards: &[Card]) -> Vec<&Card> {
    cards.iter().filter(|c| !c.back_only).flat_map(|c| std::iter::repeat_n(c, c.copies.max(0) as usize)).collect()
}

pub const SORTS: [(&str, &str); 8] = [("", "As in the card list"), ("category", "By category"), ("type", "By card type"), ("color", "By color"), ("mana", "By mana value"), ("name", "By proxy name"), ("real", "By real card name"), ("rarity", "By rarity")];

/// The cards in print order for these settings ("By category" follows the card list's
/// category order, cards without a category last).
pub fn sorted_for(cards: &[Card], st: &ProjectSettings) -> Vec<Card> {
    if st.sort != "category" {
        return sorted(cards, &st.sort);
    }
    let mut order: Vec<&str> = st.categories.iter().map(|s| s.as_str()).filter(|s| !s.is_empty()).collect();
    for c in cards {
        if !c.category.is_empty() && !order.contains(&c.category.as_str()) {
            order.push(&c.category);
        }
    }
    let rank = |c: &Card| if c.category.is_empty() { usize::MAX } else { order.iter().position(|o| *o == c.category).unwrap_or(usize::MAX - 1) };
    let mut v = cards.to_vec();
    v.sort_by_key(|c| rank(c));
    v
}

/// The cards placed on the sheets, sheet by sheet. With "By category" and "new sheet per
/// category", a category change starts a new sheet.
pub fn layout<'a>(items: &[&'a Card], per: usize, st: &ProjectSettings) -> Vec<Vec<&'a Card>> {
    let per = per.max(1);
    let split = st.sort == "category" && st.cat_new_sheet;
    let mut pages: Vec<Vec<&Card>> = vec![];
    let mut cur: Vec<&Card> = vec![];
    for c in items {
        let new_cat = split && cur.last().is_some_and(|l: &&Card| l.category != c.category);
        if cur.len() == per || new_cat {
            pages.push(std::mem::take(&mut cur));
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        pages.push(cur);
    }
    pages
}

/// How many sheets these cards take.
pub fn sheet_count(cards: &[Card], st: &ProjectSettings) -> usize {
    let s = sorted_for(cards, st);
    layout(&expand(&s), Grid::new(st).per_page(), st).len()
}

/// The cards in print order. Any sort other than the list order puts the commander first
/// and tokens last.
pub fn sorted(cards: &[Card], key: &str) -> Vec<Card> {
    let mut v = cards.to_vec();
    if key.is_empty() {
        return v;
    }
    let is_land = |c: &Card| c.type_line.to_lowercase().contains("land");
    let type_rank = |c: &Card| -> usize {
        let t = c.type_line.to_lowercase();
        ["creature", "planeswalker", "battle", "instant", "sorcery", "artifact", "enchantment", "land"].iter().position(|x| t.contains(x)).unwrap_or(8)
    };
    let color_rank = |c: &Card| -> usize {
        if is_land(c) {
            return 8;
        }
        let id = crate::tools::identity(c);
        match id.len() {
            0 => 6,
            1 => "WUBRG".find(&id).unwrap_or(5),
            _ => 5,
        }
    };
    let rarity_rank = |c: &Card| ["M", "R", "U", "C"].iter().position(|r| *r == c.rarity).unwrap_or(4);
    let lower = |s: &str| s.trim().to_lowercase();
    v.sort_by(|a, b| {
        let group = |c: &Card| if c.commander { 0 } else if c.is_token() { 2 } else { 1 };
        group(a).cmp(&group(b)).then_with(|| match key {
            "type" => type_rank(a).cmp(&type_rank(b)).then(lower(&a.name).cmp(&lower(&b.name))),
            "color" => color_rank(a).cmp(&color_rank(b)).then(crate::tools::mana_value(&a.mana_cost).total_cmp(&crate::tools::mana_value(&b.mana_cost))).then(lower(&a.name).cmp(&lower(&b.name))),
            "mana" => is_land(a).cmp(&is_land(b)).then(crate::tools::mana_value(&a.mana_cost).total_cmp(&crate::tools::mana_value(&b.mana_cost))).then(lower(&a.name).cmp(&lower(&b.name))),
            "name" => lower(&a.name).cmp(&lower(&b.name)),
            "real" => lower(&crate::tools::real_name(a)).cmp(&lower(&crate::tools::real_name(b))),
            "rarity" => rarity_rank(a).cmp(&rarity_rank(b)).then(lower(&a.name).cmp(&lower(&b.name))),
            _ => std::cmp::Ordering::Equal,
        })
    });
    v
}

pub const BLEED_STYLES: [(&str, &str); 3] = [("stretch", "Stretch the edge"), ("mirror", "Mirror the edge"), ("black", "Black")];

pub fn bleed_style(st: &ProjectSettings) -> u8 {
    match st.bleed_style.as_str() {
        "mirror" => 1,
        "black" => 2,
        _ => 0,
    }
}

/// The card printed on the back of `c`, if it has one.
pub fn back_face<'a>(project: &'a Project, c: &Card) -> Option<&'a Card> {
    if c.back.is_empty() || c.back == c.id {
        return None;
    }
    project.cards.iter().find(|x| x.id == c.back)
}

/// Fronts plus the back faces they need, each once.
fn distinct_with_backs<'a>(project: &'a Project, items: &[&'a Card]) -> Vec<&'a Card> {
    let mut uniq: Vec<&Card> = vec![];
    let mut seen = std::collections::HashSet::new();
    for c in items {
        if seen.insert(c.id.clone()) {
            uniq.push(c);
        }
        if let Some(b) = back_face(project, c) {
            if seen.insert(b.id.clone()) {
                uniq.push(b);
            }
        }
    }
    uniq
}

/// Where the cards go on a page (mm, origin top-left).
pub struct Grid {
    pub w: f32,
    pub h: f32,
    pub bleed: f32,
    pub gap: f32,
    pub step_x: f32,
    pub step_y: f32,
    pub cols: usize,
    pub rows: usize,
    pub ox: f32,
    pub oy: f32,
}

impl Grid {
    pub fn new(st: &ProjectSettings) -> Grid {
        let (w, h) = page_mm(&st.page_size);
        let bleed = st.bleed_mm.max(0.0);
        let gap = st.gap_mm.max(2.0 * bleed);
        let (step_x, step_y) = (CARD_W_MM + gap, CARD_H_MM + gap);
        let cols = (((w - 10.0 + gap) / step_x).floor() as usize).max(1);
        let rows = (((h - 10.0 + gap) / step_y).floor() as usize).max(1);
        let gw = cols as f32 * CARD_W_MM + (cols as f32 - 1.0) * gap;
        let gh = rows as f32 * CARD_H_MM + (rows as f32 - 1.0) * gap;
        Grid { w, h, bleed, gap, step_x, step_y, cols, rows, ox: (w - gw) / 2.0, oy: (h - gh) / 2.0 }
    }
    pub fn per_page(&self) -> usize {
        self.cols * self.rows
    }
    pub fn slot(&self, i: usize) -> (f32, f32) {
        (self.ox + (i % self.cols) as f32 * self.step_x, self.oy + (i / self.cols) as f32 * self.step_y)
    }
    /// x and y cut positions, plus the grid's outer edges.
    fn cut_lines(&self) -> (Vec<f32>, Vec<f32>, f32, f32, f32, f32) {
        let mut xs = vec![];
        for c in 0..self.cols {
            let x0 = self.ox + c as f32 * self.step_x;
            xs.push(x0);
            xs.push(x0 + CARD_W_MM);
        }
        let mut ys = vec![];
        for r in 0..self.rows {
            let y0 = self.oy + r as f32 * self.step_y;
            ys.push(y0);
            ys.push(y0 + CARD_H_MM);
        }
        xs.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        let right = self.ox + self.cols as f32 * CARD_W_MM + (self.cols as f32 - 1.0) * self.gap;
        let bottom = self.oy + self.rows as f32 * CARD_H_MM + (self.rows as f32 - 1.0) * self.gap;
        (xs, ys, self.ox, right, self.oy, bottom)
    }
}

/// (scale x, scale y, shift x mm, shift y mm) undoing the printer's error.
pub fn calibration(st: &ProjectSettings) -> (f32, f32, f32, f32) {
    let ratio = |expected: f32, measured: f32| {
        if measured <= 0.0 {
            return 1.0;
        }
        let r = expected / measured;
        if (0.9..=1.1).contains(&r) { r } else { 1.0 }
    };
    let dx = (20.0 - st.cal_measured_left).clamp(-15.0, 15.0);
    let dy = (20.0 - st.cal_measured_top).clamp(-15.0, 15.0);
    (ratio(150.0, st.cal_measured_w), ratio(200.0, st.cal_measured_h), dx, dy)
}

pub fn is_calibrated(st: &ProjectSettings) -> bool {
    calibration(st) != (1.0, 1.0, 0.0, 0.0)
}

// ---- minimal PDF writer -----------------------------------------------------------------
struct Pdf {
    objs: Vec<Option<Vec<u8>>>,
}

impl Pdf {
    fn new() -> Pdf {
        Pdf { objs: vec![] }
    }
    fn reserve(&mut self) -> usize {
        self.objs.push(None);
        self.objs.len()
    }
    fn set(&mut self, id: usize, data: Vec<u8>) {
        self.objs[id - 1] = Some(data);
    }
    fn add(&mut self, data: Vec<u8>) -> usize {
        let id = self.reserve();
        self.set(id, data);
        id
    }
    fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut v = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        v.extend_from_slice(data);
        v.extend_from_slice(b"\nendstream");
        v
    }
    fn write(&self, path: &Path, root: usize) -> std::io::Result<()> {
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = vec![];
        for (i, o) in self.objs.iter().enumerate() {
            offsets.push(out.len());
            write!(out, "{} 0 obj\n", i + 1)?;
            out.extend_from_slice(o.as_deref().unwrap_or(b"null"));
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        write!(out, "xref\n0 {}\n0000000000 65535 f \n", self.objs.len() + 1)?;
        for off in offsets {
            write!(out, "{off:010} 00000 n \n")?;
        }
        write!(out, "trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{xref}\n%%EOF\n", self.objs.len() + 1)?;
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".part");
        std::fs::write(&tmp, out)?;
        std::fs::rename(&tmp, path)
    }
}

fn jpeg(img: &Img, quality: u8) -> Vec<u8> {
    let rgb: Vec<u8> = img.data().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut buf = vec![];
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    let _ = enc.encode(&rgb, img.width(), img.height(), image::ExtendedColorType::Rgb8);
    buf
}

fn pdf_text(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '(' => "\\(".to_string(),
            ')' => "\\)".to_string(),
            '\\' => "\\\\".to_string(),
            c if c.is_ascii() => c.to_string(),
            _ => "?".to_string(),
        })
        .collect()
}

/// Content stream prefix applying the calibration (scale around the page center, then shift).
fn calib_ops(st: &ProjectSettings, pw: f32, ph: f32) -> String {
    let (sx, sy, dx, dy) = calibration(st);
    let (cx, cy) = (pw / 2.0 + dx * MM, ph / 2.0 - dy * MM);
    // translate(cx,cy) · scale(sx,sy) · translate(-pw/2,-ph/2)
    format!("q {sx:.6} 0 0 {sy:.6} {:.4} {:.4} cm\n", cx - sx * pw / 2.0, cy - sy * ph / 2.0)
}

/// Cut mark segments in mm: lines from each card edge out past the page edge (no gap
/// before the cards), plus lines through the gaps between cards.
fn cut_segments(g: &Grid) -> Vec<(f32, f32, f32, f32)> {
    let (xs, ys, left, right, top, bottom) = g.cut_lines();
    let far = 30.0; // past the page edge; the page clips it
    let mut v = vec![];
    for &x in &xs {
        v.push((x, -far, x, top));
        v.push((x, bottom, x, g.h + far));
    }
    for &y in &ys {
        v.push((-far, y, left, y));
        v.push((right, y, g.w + far, y));
    }
    // a small cross where four cards meet
    let arm = 2.5;
    for r in 0..g.rows.saturating_sub(1) {
        let y = g.oy + r as f32 * g.step_y + CARD_H_MM + g.gap / 2.0;
        for c in 0..g.cols.saturating_sub(1) {
            let x = g.ox + c as f32 * g.step_x + CARD_W_MM + g.gap / 2.0;
            v.push((x - arm, y, x + arm, y));
            v.push((x, y - arm, x, y + arm));
        }
    }
    if g.gap > 0.01 {
        for r in 0..g.rows.saturating_sub(1) {
            let (y0, y1) = (g.oy + r as f32 * g.step_y + CARD_H_MM, g.oy + (r + 1) as f32 * g.step_y);
            for &x in &xs {
                v.push((x, y0, x, y1));
            }
        }
        for c in 0..g.cols.saturating_sub(1) {
            let (x0, x1) = (g.ox + c as f32 * g.step_x + CARD_W_MM, g.ox + (c + 1) as f32 * g.step_x);
            for &y in &ys {
                v.push((x0, y, x1, y));
            }
        }
    }
    v
}

fn hex_rgb(h: &str, default: [u8; 3]) -> [u8; 3] {
    crate::model::parse_hex(h).unwrap_or(default)
}

fn rgb_f(c: [u8; 3]) -> String {
    format!("{:.3} {:.3} {:.3}", c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)
}

/// Page background fill (outside the calibration transform, so it covers the whole sheet).
fn background_ops(st: &ProjectSettings, pw: f32, ph: f32) -> String {
    let c = hex_rgb(&st.page_color, [255, 255, 255]);
    if c == [255, 255, 255] {
        return String::new();
    }
    format!("q {} rg -5 -5 {:.3} {:.3} re f Q\n", rgb_f(c), pw + 10.0, ph + 10.0)
}

fn cut_mark_ops(g: &Grid, st: &ProjectSettings) -> String {
    let hp = g.h;
    let mut s = format!("0.25 w {} RG\n", rgb_f(hex_rgb(&st.cut_color, [0, 0, 0])));
    let p = |x: f32, y: f32| format!("{:.3} {:.3}", x * MM, (hp - y) * MM);
    for (x0, y0, x1, y1) in cut_segments(g) {
        s += &format!("{} m {} l S\n", p(x0, y0), p(x1, y1));
    }
    s
}

pub type Progress = Arc<AtomicUsize>;

/// Render all cards and write the PDF. Returns the number of card images placed.
pub fn export_pdf(project: &Project, cards: &[Card], out: &Path, progress: Option<Progress>) -> Result<usize, String> {
    let st = &project.settings;
    let g = Grid::new(st);
    let scale = st.export_scale.clamp(1, 6) as f32;
    let dpi = dpi_for_scale(scale);
    let bleed_px = (g.bleed / 25.4 * dpi).round() as u32;
    let sorted_cards = sorted_for(cards, st);
    let items = expand(&sorted_cards);
    // render each distinct card (and back face) once, in parallel
    let uniq = distinct_with_backs(project, &items);
    let opts = Opts { scale, corners: Corners::Color(hex_rgb(&st.page_color, [255, 255, 255])), bleed_px, bleed_style: crate::export::bleed_style(st), default_symbol: st.default_set_symbol, art_max: None, folder: project.folder() };
    let done = progress.unwrap_or_default();
    let rendered: Vec<(String, u32, u32, Vec<u8>)> = uniq
        .par_iter()
        .map(|c| {
            let r = render::render(c, &opts);
            let j = jpeg(&r.img, 95);
            done.fetch_add(1, Ordering::Relaxed);
            (c.id.clone(), r.img.width(), r.img.height(), j)
        })
        .collect();
    let mut pdf = Pdf::new();
    let root = pdf.reserve();
    let pages_id = pdf.reserve();
    // Card backs (placed below, one image object per card).
    let back_card = if st.print_backs {
        let path = project.resolve(&st.back_image);
        let img = if st.back_image.trim().is_empty() { None } else { std::fs::read(&path).ok().and_then(|b| gfx::decode(&b)) };
        let Some(img) = img else {
            return Err("Choose an image for the card backs first (Export \u{2192} Card backs), or turn card backs off.".into());
        };
        Some(img)
    } else {
        None
    };
    let back_dpi = dpi.min(300.0);
    let mut back_jpeg: Option<(u32, u32, Vec<u8>)> = None;
    let rendered_by_id: HashMap<&str, (u32, u32, &Vec<u8>)> = rendered.iter().map(|(id, w, h, d)| (id.as_str(), (*w, *h, d))).collect();
    let front_ids: std::collections::HashSet<&str> = items.iter().map(|c| c.id.as_str()).collect();
    let mut img_ids: HashMap<String, usize> = HashMap::new();
    for (id, w, h, data) in &rendered {
        if !front_ids.contains(id.as_str()) {
            continue;
        }
        let oid = pdf.add(Pdf::stream(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"), data));
        img_ids.insert(id.clone(), oid);
    }
    let (pw, ph) = (g.w * MM, g.h * MM);
    let (cw, ch) = ((CARD_W_MM + 2.0 * g.bleed) * MM, (CARD_H_MM + 2.0 * g.bleed) * MM);
    let mut page_ids = vec![];
    let per = g.per_page();
    let any_faces = items.iter().any(|c| back_face(project, c).is_some());
    let sheets = layout(&items, per, st);
    let chunks: Vec<&[&Card]> = if sheets.is_empty() { vec![&[][..]] } else { sheets.iter().map(|p| p.as_slice()).collect() };
    for chunk in chunks {
        let mut ops = background_ops(st, pw, ph) + &calib_ops(st, pw, ph);
        let mut used = vec![];
        for (i, c) in chunk.iter().enumerate() {
            let (x0, y0) = g.slot(i);
            let x = (x0 - g.bleed) * MM;
            let y = (g.h - (y0 + CARD_H_MM) - g.bleed) * MM;
            let oid = img_ids[&c.id];
            ops += &format!("q {cw:.4} 0 0 {ch:.4} {x:.4} {y:.4} cm /Im{oid} Do Q\n");
            used.push(oid);
        }
        if st.cut_marks && !chunk.is_empty() {
            ops += &cut_mark_ops(&g, st);
        }
        ops += "Q\n";
        used.sort();
        used.dedup();
        let xobj: String = used.iter().map(|o| format!("/Im{o} {o} 0 R ")).collect();
        let content = pdf.add(Pdf::stream("", ops.as_bytes()));
        let page = pdf.add(format!("<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /XObject << {xobj}>> >> /Contents {content} 0 R >>").into_bytes());
        page_ids.push(page);
        // matching page of backs, mirrored left-right so each back lands behind its front
        // when the sheet is printed double-sided and flipped on the long edge.
        // A card's own back face wins; otherwise the common card back (if turned on).
        // when any sheet has backs, every sheet gets a back page (even an empty one) so the
        // pages stay paired for double-sided printing
        if back_card.is_some() || any_faces {
            if let (Some(back), None) = (&back_card, &back_jpeg) {
                let k = back_dpi / 25.4;
                let (bw, bh) = (((CARD_W_MM + 2.0 * g.bleed) * k).round() as u32, ((CARD_H_MM + 2.0 * g.bleed) * k).round() as u32);
                let (iw, ih) = (back.width() as f64, back.height() as f64);
                let want = bw as f64 / bh as f64;
                let (cw0, ch0) = if iw / ih > want { (ih * want, ih) } else { (iw, iw / want) };
                let scaled = gfx::resize_region(back, (iw - cw0) / 2.0, (ih - ch0) / 2.0, cw0, ch0, bw, bh);
                let mut card = gfx::filled(bw, bh, [0, 0, 0, 255]);
                gfx::over(&mut card, &scaled, 0, 0);
                back_jpeg = Some((bw, bh, jpeg(&card, 92)));
            }
            let mut ops = background_ops(st, pw, ph) + &calib_ops(st, pw, ph);
            let mut ids = vec![];
            for (i, c) in chunk.iter().enumerate() {
                // One separate image object per back (not one image reused many times, which
                // some drivers drop, and not one huge page image, which some viewers print in bands).
                let img = match back_face(project, c) {
                    Some(b) => rendered_by_id.get(b.id.as_str()).map(|(w, h, d)| (*w, *h, d.as_slice())),
                    None => back_jpeg.as_ref().map(|(w, h, d)| (*w, *h, d.as_slice())),
                };
                let Some((bw, bh, data)) = img else { continue };
                let bid = pdf.add(Pdf::stream(&format!("/Type /XObject /Subtype /Image /Width {bw} /Height {bh} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"), data));
                let (x0, y0) = g.slot(i);
                let xm = g.w - x0 - CARD_W_MM;
                let x = (xm - g.bleed) * MM;
                let y = (g.h - (y0 + CARD_H_MM) - g.bleed) * MM;
                ops += &format!("q {cw:.4} 0 0 {ch:.4} {x:.4} {y:.4} cm /Im{bid} Do Q\n");
                ids.push(bid);
            }
            ops += "Q\n";
            let xobj: String = ids.iter().map(|o| format!("/Im{o} {o} 0 R ")).collect();
            let content = pdf.add(Pdf::stream("", ops.as_bytes()));
            let page = pdf.add(format!("<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /XObject << {xobj}>> >> /Contents {content} 0 R >>").into_bytes());
            page_ids.push(page);
        }
    }
    let kids: String = page_ids.iter().map(|p| format!("{p} 0 R ")).collect();
    pdf.set(pages_id, format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", page_ids.len()).into_bytes());
    pdf.set(root, format!("<< /Type /Catalog /Pages {pages_id} 0 R >>").into_bytes());
    pdf.write(out, root).map_err(|e| e.to_string())?;
    Ok(items.len())
}

/// One page with rulers to measure how the printer scales and shifts the page.
pub fn export_test_page(project: &Project, out: &Path) -> Result<(), String> {
    let st = &project.settings;
    let g = Grid::new(st);
    let (w, h) = (g.w, g.h);
    let (pw, ph) = (w * MM, h * MM);
    let p = |x: f32, y: f32| format!("{:.3} {:.3}", x * MM, (h - y) * MM);
    let mut s = calib_ops(st, pw, ph);
    let text = |s: &mut String, font: &str, size: f32, x: f32, y: f32, t: &str| {
        *s += &format!("BT /{font} {size} Tf {} Td ({}) Tj ET\n", p(x, y), pdf_text(t));
    };
    let ctext = |s: &mut String, font: &str, size: f32, x: f32, y: f32, t: &str| {
        // approximate centering (Helvetica ~0.5 em per char)
        let wmm = t.len() as f32 * size * 0.5 / MM;
        *s += &format!("BT /{font} {size} Tf {} Td ({}) Tj ET\n", p(x - wmm / 2.0, y), pdf_text(t));
    };
    s += "0 0 0 RG 0 0 0 rg 0.4 w\n";
    s += &format!("{} m {} l S\n", p(20.0, 15.0), p(20.0, h - 15.0));
    s += &format!("{} m {} l S\n", p(15.0, 20.0), p(w - 15.0, 20.0));
    text(&mut s, "F2", 9.0, 22.0, 26.0, "LEFT line: should be 20 mm from the left edge of the paper");
    text(&mut s, "F2", 9.0, 22.0, 31.0, "TOP line: should be 20 mm from the top edge of the paper");
    let ruler = |s: &mut String, x: f32, y: f32, len: usize, vertical: bool| {
        *s += "0.3 w\n";
        if vertical {
            *s += &format!("{} m {} l S\n", p(x, y), p(x, y + len as f32));
        } else {
            *s += &format!("{} m {} l S\n", p(x, y), p(x + len as f32, y));
        }
        for i in 0..=len {
            let t = if i % 10 == 0 { 5.0 } else if i % 5 == 0 { 3.0 } else { 1.6 };
            *s += if i % 10 == 0 { "0.4 w\n" } else { "0.25 w\n" };
            let fi = i as f32;
            if vertical {
                *s += &format!("{} m {} l S\n", p(x, y + fi), p(x + t, y + fi));
                if i % 10 == 0 {
                    *s += &format!("BT /F1 6 Tf {} Td ({i}) Tj ET\n", p(x + 6.0, y + fi + 1.0));
                }
            } else {
                *s += &format!("{} m {} l S\n", p(x + fi, y), p(x + fi, y + t));
                if i % 10 == 0 {
                    *s += &format!("BT /F1 6 Tf {} Td ({i}) Tj ET\n", p(x + fi - 1.2, y + 9.0));
                }
            }
        }
    };
    let hx = (w - 150.0) / 2.0;
    ruler(&mut s, hx, 45.0, 150, false);
    ctext(&mut s, "F2", 9.0, w / 2.0, 40.0, "Horizontal ruler: measure from 0 to 150 (should be 150 mm)");
    let vy = (h - 200.0) / 2.0 + 20.0;
    ruler(&mut s, 30.0, vy, 200, true);
    // rotated label for the vertical ruler
    let (lx, ly) = (26.0 * MM, (h - (vy + 100.0)) * MM);
    s += &format!("BT /F2 9 Tf 0 1 -1 0 {:.3} {:.3} Tm (Vertical ruler: measure from 0 to 200 \\(should be 200 mm\\)) Tj ET\n", lx, ly - 120.0);
    // card outline
    let (cx0, cy0) = ((w - CARD_W_MM) / 2.0 + 15.0, vy + 40.0);
    s += "0.5 w\n";
    s += &format!("{:.3} {:.3} {:.3} {:.3} re S\n", cx0 * MM, (h - cy0 - CARD_H_MM) * MM, CARD_W_MM * MM, CARD_H_MM * MM);
    ctext(&mut s, "F1", 8.0, cx0 + CARD_W_MM / 2.0, cy0 + CARD_H_MM / 2.0 - 2.0, "Card outline");
    ctext(&mut s, "F1", 8.0, cx0 + CARD_W_MM / 2.0, cy0 + CARD_H_MM / 2.0 + 3.0, "63 x 88 mm");
    let mut lines = vec![
        "1. Print this page at 100 % / Actual size (not 'Fit to page'), on the paper you will use.",
        "2. Measure the two rulers and the two lines with a good ruler.",
        "3. Type the measurements in ProxyForge (Export > Printer calibration).",
        "4. Print the test page again: everything should now measure exactly.",
    ];
    if is_calibrated(st) {
        lines.push("(This page already includes your current calibration.)");
    }
    for (i, t) in lines.iter().enumerate() {
        text(&mut s, "F1", 8.0, 60.0, h - 40.0 + i as f32 * 4.5, t);
    }
    s += "Q\n";
    let mut pdf = Pdf::new();
    let root = pdf.reserve();
    let pages = pdf.reserve();
    let f1 = pdf.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    let f2 = pdf.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    let content = pdf.add(Pdf::stream("", s.as_bytes()));
    let page = pdf.add(format!("<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /Font << /F1 {f1} 0 R /F2 {f2} 0 R >> >> /Contents {content} 0 R >>").into_bytes());
    pdf.set(pages, format!("<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>").into_bytes());
    pdf.set(root, format!("<< /Type /Catalog /Pages {pages} 0 R >>").into_bytes());
    pdf.write(out, root).map_err(|e| e.to_string())
}

/// Two pages to check double-sided printing: numbered card slots on the front, the same
/// numbers mirrored on the back. Held up to the light, each number should sit on itself.
pub fn export_duplex_test(project: &Project, out: &Path) -> Result<(), String> {
    let st = &project.settings;
    let g = Grid::new(st);
    let (w, h) = (g.w, g.h);
    let (pw, ph) = (w * MM, h * MM);
    let p = |x: f32, y: f32| format!("{:.3} {:.3}", x * MM, (h - y) * MM);
    let page_ops = |back: bool| -> String {
        let mut s = calib_ops(st, pw, ph);
        s += "0 0 0 RG 0 0 0 rg\n";
        for i in 0..g.per_page() {
            let (x0, y0) = g.slot(i);
            let x = if back { w - x0 - CARD_W_MM } else { x0 };
            // card outline with a cross through the middle
            s += "0.6 w\n";
            s += &format!("{:.3} {:.3} {:.3} {:.3} re S\n", x * MM, (h - y0 - CARD_H_MM) * MM, CARD_W_MM * MM, CARD_H_MM * MM);
            s += "0.3 w\n";
            let (cx, cy) = (x + CARD_W_MM / 2.0, y0 + CARD_H_MM / 2.0);
            s += &format!("{} m {} l S\n", p(cx - 8.0, cy), p(cx + 8.0, cy));
            s += &format!("{} m {} l S\n", p(cx, cy - 8.0), p(cx, cy + 8.0));
            let label = format!("{}", i + 1);
            let size = 40.0;
            let wmm = label.len() as f32 * size * 0.55 / MM;
            s += &format!("BT /F2 {size} Tf {} Td ({label}) Tj ET\n", p(cx - wmm / 2.0, cy - 14.0));
            let side = if back { "BACK" } else { "FRONT" };
            let sw = side.len() as f32 * 9.0 * 0.6 / MM;
            s += &format!("BT /F2 9 Tf {} Td ({side}) Tj ET\n", p(cx - sw / 2.0, cy + 22.0));
            // arrow pointing to the top of the card
            s += &format!("{} m {} l {} l f\n", p(cx - 4.0, y0 + 10.0), p(cx + 4.0, y0 + 10.0), p(cx, y0 + 5.0));
        }
        let note = if back {
            "Back side. Hold the sheet up to the light: each number should sit right on top of the same number."
        } else {
            "Duplex test: print both pages double-sided, flip on the LONG edge, at 100 % / actual size."
        };
        s += &format!("BT /F1 8 Tf {} Td ({}) Tj ET\n", p(10.0, h - 4.0), pdf_text(note));
        s += "Q\n";
        s
    };
    let mut pdf = Pdf::new();
    let root = pdf.reserve();
    let pages = pdf.reserve();
    let f1 = pdf.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    let f2 = pdf.add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    let mut kids = vec![];
    for back in [false, true] {
        let content = pdf.add(Pdf::stream("", page_ops(back).as_bytes()));
        kids.push(pdf.add(format!("<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 {pw:.3} {ph:.3}] /Resources << /Font << /F1 {f1} 0 R /F2 {f2} 0 R >> >> /Contents {content} 0 R >>").into_bytes()));
    }
    let k: String = kids.iter().map(|k| format!("{k} 0 R ")).collect();
    pdf.set(pages, format!("<< /Type /Pages /Kids [{k}] /Count 2 >>").into_bytes());
    pdf.set(root, format!("<< /Type /Catalog /Pages {pages} 0 R >>").into_bytes());
    pdf.write(out, root).map_err(|e| e.to_string())
}

/// One PNG per card, rendered in parallel. Returns the files written.
pub fn export_pngs(project: &Project, cards: &[Card], folder: &Path, corners: Corners, progress: Option<Progress>) -> Result<Vec<PathBuf>, String> {
    let st = &project.settings;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let scale = st.export_scale.clamp(1, 6) as f32;
    let dpi = dpi_for_scale(scale);
    let bleed_px = (st.bleed_mm.max(0.0) / 25.4 * dpi).round() as u32;
    let mut used = std::collections::HashSet::new();
    let names: Vec<PathBuf> = cards
        .iter()
        .map(|c| {
            let mut base = safe_filename(&c.name);
            if !c.original_name.is_empty() && c.original_name != c.name {
                base += &format!(" ({})", safe_filename(&c.original_name));
            }
            let mut name = base.clone();
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                name = format!("{base} {n}");
                n += 1;
            }
            folder.join(format!("{name}.png"))
        })
        .collect();
    let opts = Opts { scale, corners, bleed_px, bleed_style: crate::export::bleed_style(st), default_symbol: st.default_set_symbol, art_max: None, folder: project.folder() };
    let done = progress.unwrap_or_default();
    cards.par_iter().zip(names.par_iter()).try_for_each(|(c, out)| {
        let r = render::render(c, &opts);
        let rgba = gfx::to_rgba(&r.img);
        done.fetch_add(1, Ordering::Relaxed);
        write_png_dpi(out, &rgba, r.img.width(), r.img.height(), dpi)
    })?;
    Ok(names)
}

/// PNG with a pHYs chunk so print software knows the real size.
pub fn write_png_dpi(path: &Path, rgba: &[u8], w: u32, h: u32, dpi: f32) -> Result<(), String> {
    let mut buf = vec![];
    {
        let enc = image::codecs::png::PngEncoder::new(&mut buf);
        use image::ImageEncoder;
        enc.write_image(rgba, w, h, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
    }
    // insert pHYs after IHDR (8 sig + 25 IHDR)
    let ppm = (dpi / 0.0254).round() as u32;
    let mut chunk = vec![];
    chunk.extend_from_slice(&9u32.to_be_bytes());
    let mut body = b"pHYs".to_vec();
    body.extend_from_slice(&ppm.to_be_bytes());
    body.extend_from_slice(&ppm.to_be_bytes());
    body.push(1);
    chunk.extend_from_slice(&body);
    chunk.extend_from_slice(&crc32(&body).to_be_bytes());
    let mut out = buf[..33].to_vec();
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&buf[33..]);
    std::fs::write(path, out).map_err(|e| e.to_string())
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Low-resolution pictures of the PDF pages (for the print preview).
/// A page picture for the print preview.
pub struct PreviewPage {
    pub img: Img,
    /// A page of card backs (printed on the other side of the page before it).
    pub back: bool,
}

/// Low-resolution pictures of the PDF pages (for the print preview), backs included.
pub fn preview_pages(project: &Project, cards: &[Card], px_per_mm: f32, max_pages: usize) -> Vec<PreviewPage> {
    let st = &project.settings;
    let g = Grid::new(st);
    let k = px_per_mm;
    let sorted_cards = sorted_for(cards, st);
    let all = expand(&sorted_cards);
    let sheets: Vec<Vec<&Card>> = layout(&all, g.per_page(), st).into_iter().take(max_pages).collect();
    let items: Vec<&Card> = sheets.iter().flatten().copied().collect();
    let scale = CARD_W_MM * k / BASE_W;
    let bleed_px = (g.bleed * k).round() as u32;
    let opts = Opts { scale, corners: Corners::Color(hex_rgb(&st.page_color, [255, 255, 255])), bleed_px, bleed_style: crate::export::bleed_style(st), default_symbol: st.default_set_symbol, art_max: Some(900), folder: project.folder() };
    let uniq = distinct_with_backs(project, &items);
    let rendered: HashMap<String, Img> = uniq.par_iter().map(|c| (c.id.clone(), render::render(c, &opts).img)).collect();
    let common_back: Option<Img> = if st.print_backs && !st.back_image.trim().is_empty() {
        std::fs::read(project.resolve(&st.back_image)).ok().and_then(|b| gfx::decode(&b)).map(|img| {
            let (bw, bh) = (((CARD_W_MM + 2.0 * g.bleed) * k).round() as u32, ((CARD_H_MM + 2.0 * g.bleed) * k).round() as u32);
            let (iw, ih) = (img.width() as f64, img.height() as f64);
            let want = bw as f64 / bh as f64;
            let (cw0, ch0) = if iw / ih > want { (ih * want, ih) } else { (iw, iw / want) };
            gfx::resize_region(&img, (iw - cw0) / 2.0, (ih - ch0) / 2.0, cw0, ch0, bw, bh)
        })
    } else {
        None
    };
    let any_faces = items.iter().any(|c| back_face(project, c).is_some());
    let bg = hex_rgb(&st.page_color, [255, 255, 255]);
    let blank = || gfx::filled((g.w * k) as u32, (g.h * k) as u32, [bg[0], bg[1], bg[2], 255]);
    let mut pages = vec![];
    for chunk in &sheets {
        let mut page = blank();
        for (i, c) in chunk.iter().enumerate() {
            let (x0, y0) = g.slot(i);
            gfx::over(&mut page, &rendered[&c.id], ((x0 - g.bleed) * k).round() as i32, ((y0 - g.bleed) * k).round() as i32);
        }
        if st.cut_marks {
            let cc = hex_rgb(&st.cut_color, [0, 0, 0]);
            for (x0, y0, x1, y1) in cut_segments(&g) {
                gfx::line(&mut page, x0 * k, y0 * k, x1 * k, y1 * k, 1.0, [cc[0], cc[1], cc[2], 255]);
            }
        }
        pages.push(PreviewPage { img: page, back: false });
        if st.print_backs || any_faces {
            let mut page = blank();
            for (i, c) in chunk.iter().enumerate() {
                let im = match back_face(project, c) {
                    Some(b) => rendered.get(&b.id),
                    None => common_back.as_ref(),
                };
                if let Some(im) = im {
                    let (x0, y0) = g.slot(i);
                    let xm = g.w - x0 - CARD_W_MM;
                    gfx::over(&mut page, im, ((xm - g.bleed) * k).round() as i32, ((y0 - g.bleed) * k).round() as i32);
                }
            }
            pages.push(PreviewPage { img: page, back: true });
        }
    }
    pages
}

#[cfg(test)]
mod sort_tests {
    use super::*;
    #[test]
    fn by_mana() {
        let c = |n: &str, cost: &str, t: &str| Card { name: n.into(), mana_cost: cost.into(), type_line: t.into(), ..Default::default() };
        let mut cmd = c("Yuuma", "{4}{U}{R}", "Legendary Creature");
        cmd.commander = true;
        let mut tok = c("Ogre", "", "Token Creature — Ogre");
        tok.token = true;
        let cards = vec![tok, c("Island", "", "Basic Land — Island"), c("Big", "{5}", "Sorcery"), cmd, c("Bolt", "{R}", "Instant")];
        let names: Vec<String> = sorted(&cards, "mana").into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["Yuuma", "Bolt", "Big", "Island", "Ogre"]);
        let names: Vec<String> = sorted(&cards, "type").into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["Yuuma", "Bolt", "Big", "Island", "Ogre"]);
    }
}
