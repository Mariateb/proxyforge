//! Fonts, rules-text markup, word wrapping, size fitting and text drawing.

use crate::assets;
use crate::gfx::Img;
use crate::symbols;
use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontKind {
    Name,
    SmallCaps,
    Body,
    Italic,
    Info,
}

struct Fonts {
    name: FontRef<'static>,
    smallcaps: FontRef<'static>,
    body: FontRef<'static>,
    italic: FontRef<'static>,
    info: FontRef<'static>,
}

static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let f = |p: &str| FontRef::try_from_slice(assets::bytes(p).expect("font")).expect("font data");
    Fonts {
        name: f("fonts/beleren-bold_P1.01.ttf"),
        smallcaps: f("fonts/belerensmallcaps-bold.ttf"),
        body: f("fonts/mplantin.ttf"),
        italic: f("fonts/mplantinit.ttf"),
        info: f("fonts/relay-medium.ttf"),
    }
});

pub fn font(kind: FontKind) -> &'static FontRef<'static> {
    let f = &*FONTS;
    match kind {
        FontKind::Name => &f.name,
        FontKind::SmallCaps => &f.smallcaps,
        FontKind::Body => &f.body,
        FontKind::Italic => &f.italic,
        FontKind::Info => &f.info,
    }
}

/// `size` is the em size in pixels (like Pillow's truetype size).
fn px(f: &FontRef<'static>, size: f32) -> PxScale {
    let upm = f.units_per_em().unwrap_or(1000.0);
    PxScale::from(size * f.height_unscaled() / upm)
}

/// A drawable char: falls back to the accent-less letter, then '?', when the font lacks it.
fn glyph_for(f: &FontRef<'static>, ch: char) -> GlyphId {
    let id = f.glyph_id(ch);
    if id.0 != 0 || ch == ' ' {
        return id;
    }
    for base in ch.to_string().nfkd() {
        if !unicode_normalization::char::is_combining_mark(base) {
            let g = f.glyph_id(base);
            if g.0 != 0 {
                return g;
            }
        }
    }
    let alt = match ch {
        '−' => '-',
        '•' => '·',
        _ => '?',
    };
    f.glyph_id(alt)
}

pub fn ascent(kind: FontKind, size: f32) -> f32 {
    let f = font(kind);
    f.as_scaled(px(f, size)).ascent()
}
pub fn descent(kind: FontKind, size: f32) -> f32 {
    let f = font(kind);
    f.as_scaled(px(f, size)).descent()
}

/// Height of the ink above the baseline (e.g. digit height), in pixels.
pub fn ascent_of(kind: FontKind, size: f32, text: &str) -> f32 {
    let f = font(kind);
    let scale = px(f, size);
    let mut top = 0.0f32;
    for ch in text.chars() {
        let g = glyph_for(f, ch).with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));
        if let Some(og) = f.outline_glyph(g) {
            top = top.max(-og.px_bounds().min.y);
        }
    }
    top
}

pub fn width(kind: FontKind, size: f32, text: &str) -> f32 {
    let f = font(kind);
    let sf = f.as_scaled(px(f, size));
    let mut w = 0.0;
    let mut prev: Option<GlyphId> = None;
    for ch in text.chars() {
        let g = glyph_for(f, ch);
        if let Some(p) = prev {
            w += sf.kern(p, g);
        }
        w += sf.h_advance(g);
        prev = Some(g);
    }
    w
}

/// Draw text with its baseline at y; returns the advance width.
pub fn draw(img: &mut Img, kind: FontKind, size: f32, x: f32, baseline: f32, text: &str, rgba: [u8; 4]) -> f32 {
    let f = font(kind);
    let scale = px(f, size);
    let sf = f.as_scaled(scale);
    let (iw, ih) = (img.width() as i32, img.height() as i32);
    let data = img.data_mut();
    let mut pen = x;
    let mut prev: Option<GlyphId> = None;
    let (cr, cg, cb, ca) = (rgba[0] as f32, rgba[1] as f32, rgba[2] as f32, rgba[3] as f32 / 255.0);
    for ch in text.chars() {
        let id = glyph_for(f, ch);
        if let Some(p) = prev {
            pen += sf.kern(p, id);
        }
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(pen, baseline));
        if let Some(og) = f.outline_glyph(glyph) {
            let b = og.px_bounds();
            let (bx, by) = (b.min.x as i32, b.min.y as i32);
            og.draw(|gx, gy, cov| {
                let px_ = bx + gx as i32;
                let py = by + gy as i32;
                if px_ < 0 || py < 0 || px_ >= iw || py >= ih {
                    return;
                }
                let a = (cov.min(1.0) * ca).clamp(0.0, 1.0);
                if a <= 0.0 {
                    return;
                }
                let i = ((py * iw + px_) * 4) as usize;
                let inv = 1.0 - a;
                data[i] = (cr * a + data[i] as f32 * inv).round() as u8;
                data[i + 1] = (cg * a + data[i + 1] as f32 * inv).round() as u8;
                data[i + 2] = (cb * a + data[i + 2] as f32 * inv).round() as u8;
                data[i + 3] = (255.0 * a + data[i + 3] as f32 * inv).round() as u8;
            });
        }
        pen += sf.h_advance(id);
        prev = Some(id);
    }
    pen - x
}

/// Pillow-style anchors: h = l/m/r, v = s (baseline) / m (middle of ascender..descender).
pub fn draw_anchored(img: &mut Img, kind: FontKind, size: f32, x: f32, y: f32, text: &str, rgba: [u8; 4], h: char, v: char) {
    let w = width(kind, size, text);
    let x0 = match h {
        'm' => x - w / 2.0,
        'r' => x - w,
        _ => x,
    };
    let base = match v {
        'm' => y + (ascent(kind, size) + descent(kind, size)) / 2.0,
        _ => y,
    };
    draw(img, kind, size, x0, base, text, rgba);
}

pub fn fit_single_line(text: &str, kind: FontKind, max_width: f32, start: f32, minimum: f32) -> f32 {
    let w = width(kind, start, text);
    if w <= max_width || w <= 0.0 {
        return start;
    }
    // width scales linearly with size (up to rounding): solve, then nudge down
    let mut size = (start * max_width / w).max(minimum);
    while size > minimum && width(kind, size, text) > max_width {
        size -= 0.25;
    }
    size.max(minimum)
}

pub fn smart_quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open_d = true;
    let mut prev = ' ';
    for ch in text.chars() {
        match ch {
            '"' => {
                out.push(if open_d { '\u{201c}' } else { '\u{201d}' });
                open_d = !open_d;
            }
            '\'' => out.push(if prev.is_whitespace() || prev == '(' || prev == '\u{201c}' { '\u{2018}' } else { '\u{2019}' }),
            _ => out.push(ch),
        }
        prev = ch;
    }
    out
}

// ---------------------------------------------------------------------------
#[derive(Clone, Debug, PartialEq)]
pub enum RunKind {
    Word,
    Sym,
    Space,
    Nl,
    Rule,
}

#[derive(Clone, Debug)]
pub struct Run {
    pub kind: RunKind,
    pub text: String,
    pub italic: bool,
    pub bold: bool,
}

impl Run {
    pub fn rule() -> Run {
        Run { kind: RunKind::Rule, text: String::new(), italic: false, bold: false }
    }
}

/// Split like the regex `\{[^}]+\}|<i>|</i>|<b>|</b>|\n|\(|\)|[ \t]+|[^\s{}<>()]+|[<>{}]`.
fn scan(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().unwrap();
        let clen = c.len_utf8();
        if c == '{' {
            if let Some(j) = rest[1..].find('}') {
                if j > 0 {
                    out.push(&rest[..j + 2]);
                    i += j + 2;
                    continue;
                }
            }
            out.push(&rest[..1]);
            i += 1;
            continue;
        }
        let mut matched = false;
        for tag in ["<i>", "</i>", "<b>", "</b>"] {
            if rest.starts_with(tag) {
                out.push(&rest[..tag.len()]);
                i += tag.len();
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        if c == '\n' || c == '(' || c == ')' || c == '<' || c == '>' || c == '}' {
            out.push(&rest[..1]);
            i += 1;
            continue;
        }
        if c == ' ' || c == '\t' {
            let mut j = i;
            while j < text.len() && (b[j] == b' ' || b[j] == b'\t') {
                j += 1;
            }
            out.push(&text[i..j]);
            i = j;
            continue;
        }
        if c.is_whitespace() {
            i += clen;
            continue;
        }
        let mut j = i;
        for ch in rest.chars() {
            if ch.is_whitespace() || "{}<>()".contains(ch) {
                break;
            }
            j += ch.len_utf8();
        }
        out.push(&text[i..j]);
        i = j;
    }
    out
}

pub fn tokenize(text: &str, card_name: &str, auto_italic: bool, base_italic: bool) -> Vec<Run> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let short = if card_name.contains(',') { card_name.split(',').next().unwrap_or("").trim().to_string() } else { card_name.to_string() };
    let text = text.replace("~~", &short).replace("CARDNAME", card_name).replace('~', card_name);
    let text = smart_quotes(&text);
    let mut runs: Vec<Run> = Vec::new();
    let (mut it_tag, mut b_tag, mut paren) = (0i32, 0i32, 0i32);
    for t in scan(&text) {
        match t {
            "<i>" => {
                it_tag += 1;
                continue;
            }
            "</i>" => {
                it_tag = (it_tag - 1).max(0);
                continue;
            }
            "<b>" => {
                b_tag += 1;
                continue;
            }
            "</b>" => {
                b_tag = (b_tag - 1).max(0);
                continue;
            }
            "\n" => {
                runs.push(Run { kind: RunKind::Nl, text: String::new(), italic: false, bold: false });
                continue;
            }
            _ => {}
        }
        if t.chars().all(|c| c == ' ' || c == '\t') {
            runs.push(Run { kind: RunKind::Space, text: " ".into(), italic: false, bold: false });
            continue;
        }
        if t == "(" {
            paren += 1;
        }
        let it = base_italic || it_tag > 0 || (auto_italic && paren > 0);
        let bold = b_tag > 0;
        if t.starts_with('{') && t.ends_with('}') && t.len() > 2 {
            runs.push(Run { kind: RunKind::Sym, text: t[1..t.len() - 1].to_string(), italic: it, bold: false });
        } else if let Some(last) = runs.last_mut().filter(|r| r.kind == RunKind::Word && r.italic == it && r.bold == bold) {
            last.text.push_str(t);
        } else {
            runs.push(Run { kind: RunKind::Word, text: t.to_string(), italic: it, bold });
        }
        if t == ")" {
            paren = (paren - 1).max(0);
        }
    }
    runs
}

#[derive(Clone, Debug)]
pub struct Placed {
    pub sym: bool,
    pub x: f32,
    pub text: String,
    pub italic: bool,
    pub bold: bool,
    pub width: f32,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub items: Vec<Placed>,
    pub width: f32,
    pub height: f32,
    pub gap_before: f32,
    pub is_rule: bool,
}

fn word_font(italic: bool, bold: bool) -> FontKind {
    if bold {
        FontKind::Name
    } else if italic {
        FontKind::Italic
    } else {
        FontKind::Body
    }
}

// Punctuation before a closing quote: the fonts lack kerning for these pairs.
fn kern_em(prev: char) -> Option<f32> {
    match prev {
        '.' | ',' => Some(0.13),
        '!' | '?' => Some(0.06),
        '…' => Some(0.08),
        _ => None,
    }
}

fn segments(text: &str, italic: bool) -> Vec<(String, f32)> {
    let factor = if italic { 1.0 } else { 0.45 };
    let mut segs = Vec::new();
    let mut cur = String::new();
    let mut shift = 0.0;
    let mut prev: Option<char> = None;
    for ch in text.chars() {
        if (ch == '\u{201d}' || ch == '\u{2019}') && prev.and_then(kern_em).is_some() {
            segs.push((std::mem::take(&mut cur), shift));
            shift = -kern_em(prev.unwrap()).unwrap() * factor;
        }
        cur.push(ch);
        prev = Some(ch);
    }
    segs.push((cur, shift));
    segs
}

fn word_width(text: &str, italic: bool, bold: bool, size: f32) -> f32 {
    let k = word_font(italic, bold);
    segments(text, italic).iter().map(|(t, sh)| width(k, size, t) + sh * size).sum()
}

fn draw_word(img: &mut Img, x: f32, y: f32, text: &str, italic: bool, bold: bool, size: f32, rgba: [u8; 4]) {
    let k = word_font(italic, bold);
    let mut x = x;
    for (t, sh) in segments(text, italic) {
        x += sh * size;
        x += draw(img, k, size, x, y, &t, rgba);
    }
}

pub const SYM_SCALE: f32 = 0.84;

pub fn layout(runs: &[Run], max_width: f32, size: f32) -> Vec<Line> {
    let (line_spacing, para_gap) = (1.08, 0.38);
    let sym_h = (size * SYM_SCALE) as u32;
    let lh = size * line_spacing;
    let mut lines: Vec<Line> = Vec::new();
    let mut cur: Vec<Placed> = Vec::new();
    let (mut x, mut pending, mut gap) = (0.0f32, 0.0f32, 0.0f32);
    let space_w = width(FontKind::Body, size, " ");
    let push = |lines: &mut Vec<Line>, cur: &mut Vec<Placed>, gap: f32| {
        let w = cur.iter().map(|p| p.x + p.width).fold(0.0, f32::max);
        lines.push(Line { items: std::mem::take(cur), width: w, height: lh, gap_before: gap, is_rule: false });
    };
    let n = runs.len();
    let mut i = 0;
    while i < n {
        let r = &runs[i];
        match r.kind {
            RunKind::Rule => {
                if !cur.is_empty() {
                    push(&mut lines, &mut cur, gap);
                    x = 0.0;
                    pending = 0.0;
                }
                lines.push(Line { items: vec![], width: 0.0, height: size * 0.55, gap_before: size * 0.20, is_rule: true });
                gap = size * 0.20;
                i += 1;
                continue;
            }
            RunKind::Nl => {
                let mut blank = 0;
                while i + 1 < n && runs[i + 1].kind == RunKind::Nl {
                    blank += 1;
                    i += 1;
                }
                if !cur.is_empty() {
                    push(&mut lines, &mut cur, gap);
                    x = 0.0;
                    pending = 0.0;
                }
                gap = size * para_gap * (1 + blank) as f32;
                i += 1;
                continue;
            }
            RunKind::Space => {
                pending = space_w;
                i += 1;
                continue;
            }
            _ => {}
        }
        let mut cluster: Vec<(&Run, f32)> = Vec::new();
        while i < n && matches!(runs[i].kind, RunKind::Word | RunKind::Sym) {
            let rr = &runs[i];
            let w = if rr.kind == RunKind::Sym {
                symbols::symbol_width(&rr.text, sym_h.max(2)) + size * 0.06
            } else {
                word_width(&rr.text, rr.italic, rr.bold, size)
            };
            cluster.push((rr, w));
            i += 1;
        }
        let cw: f32 = cluster.iter().map(|(_, w)| w).sum();
        if !cur.is_empty() && x + pending + cw > max_width {
            push(&mut lines, &mut cur, gap);
            gap = 0.0;
            x = 0.0;
            pending = 0.0;
        }
        if !cur.is_empty() {
            x += pending;
        }
        pending = 0.0;
        for (rr, w) in cluster {
            if rr.kind == RunKind::Sym {
                cur.push(Placed { sym: true, x: x + size * 0.03, text: rr.text.clone(), italic: rr.italic, bold: false, width: w - size * 0.06 });
            } else {
                cur.push(Placed { sym: false, x, text: rr.text.clone(), italic: rr.italic, bold: rr.bold, width: w });
            }
            x += w;
        }
    }
    if !cur.is_empty() {
        push(&mut lines, &mut cur, gap);
    }
    if let Some(first) = lines.first_mut() {
        first.gap_before = 0.0;
    }
    lines
}

pub fn total_height(lines: &[Line]) -> f32 {
    lines.iter().map(|l| l.height + l.gap_before).sum()
}

/// Largest size (in 0.25 steps, from `start` down to `minimum`) whose layout fits in `height`.
pub fn fit(runs: &[Run], max_width: f32, height: f32, start: f32, minimum: f32) -> (f32, Vec<Line>) {
    let lines = layout(runs, max_width, start);
    if total_height(&lines) <= height || start <= minimum {
        return (start, lines);
    }
    // binary search over the 0.25 steps instead of trying every one
    let steps = ((start - minimum) / 0.25).floor() as i32;
    let (mut lo, mut hi) = (1, steps); // lo..=hi candidate step counts (size = start - k*0.25)
    let mut best: Option<(f32, Vec<Line>)> = None;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let size = start - mid as f32 * 0.25;
        let l = layout(runs, max_width, size);
        if total_height(&l) <= height {
            best = Some((size, l));
            hi = mid - 1;
        } else {
            lo = mid + 1;
        }
    }
    best.unwrap_or_else(|| {
        let size = minimum.max(start - steps as f32 * 0.25);
        (size, layout(runs, max_width, size))
    })
}

pub fn draw_lines(img: &mut Img, lines: &[Line], bx: f32, by: f32, bw: f32, bh: f32, size: f32, center: bool) {
    draw_lines_ink(img, lines, bx, by, bw, bh, size, center, [0, 0, 0, 255]);
}

pub fn draw_lines_ink(img: &mut Img, lines: &[Line], bx: f32, by: f32, bw: f32, bh: f32, size: f32, center: bool, rgba: [u8; 4]) {
    let th = total_height(lines);
    let mut y = by + (bh - th) / 2.0;
    let sym_h = ((size * SYM_SCALE) as u32).max(2);
    let asc = ascent(FontKind::Body, size);
    for ln in lines {
        y += ln.gap_before;
        if ln.is_rule {
            let ry = y + ln.height / 2.0;
            crate::gfx::line(img, bx + bw * 0.08, ry, bx + bw * 0.92, ry, (size * 0.07).round().max(1.0), [0, 0, 0, 150]);
            y += ln.height;
            continue;
        }
        let ox = if center { bx + (bw - ln.width) / 2.0 } else { bx };
        let baseline = y + (ln.height - size) / 2.0 + asc * 0.98;
        for p in &ln.items {
            if p.sym {
                let im = symbols::symbol(&p.text, sym_h, false);
                let sy = baseline - size * 0.335 - sym_h as f32 / 2.0;
                crate::gfx::over(img, &im, (ox + p.x).round() as i32, sy.round() as i32);
            } else {
                draw_word(img, ox + p.x, baseline, &p.text, p.italic, p.bold, size, rgba);
            }
        }
        y += ln.height;
    }
}
