//! Smaller conveniences: spell check, backups, relinking and cleaning art, the big card
//! viewer, the command palette, card copy/paste, and the undo toast.

use crate::app::{App, prefs, save_pref};
use crate::model::Card;
use crate::render;
use eframe::egui::{self, Color32, Key, RichText, Sense, TextureHandle, Vec2};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

// ============================================================================= spell check
static WORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let gz = include_bytes!("../assets/dict/words.txt.gz");
    let mut s = String::new();
    let _ = flate2::read::GzDecoder::new(&gz[..]).read_to_string(&mut s);
    s.lines().map(|l| l.to_string()).collect()
});

fn known_word(w: &str, extra: &HashSet<String>) -> bool {
    let w = w.trim_matches('\'');
    if w.len() <= 2 || extra.contains(w) || WORDS.contains(w) {
        return true;
    }
    let base = w.strip_suffix("'s").or_else(|| w.strip_suffix("s'")).unwrap_or(w);
    if WORDS.contains(base) || extra.contains(base) {
        return true;
    }
    for suf in ["s", "es", "ed", "d", "ing", "ly", "er", "ers", "est"] {
        if let Some(b) = base.strip_suffix(suf) {
            if b.len() > 2 && (WORDS.contains(b) || WORDS.contains(&format!("{b}e")) || extra.contains(b)) {
                return true;
            }
        }
    }
    false
}

/// Words not in the dictionary (names and capitalized words are skipped).
/// `extra` holds words the project uses on purpose (card names, types).
pub fn typos(text: &str, extra: &HashSet<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    // drop {symbols} first
    let mut clean = String::new();
    let mut depth = 0;
    for ch in text.chars() {
        match ch {
            '{' => depth += 1,
            '}' => depth = (depth - 1).max(0),
            _ if depth == 0 => clean.push(ch),
            _ => {}
        }
    }
    for raw in clean.split(|c: char| !(c.is_alphabetic() || c == '\'')) {
        if raw.is_empty() || raw.chars().next().is_some_and(|c| c.is_uppercase()) {
            continue;
        }
        let w = raw.to_lowercase();
        if !known_word(&w, extra) && !out.contains(&raw.to_string()) {
            out.push(raw.to_string());
        }
    }
    out
}

/// `{codes}` that have no symbol picture.
pub fn unknown_symbols(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        let Some(j) = rest[i..].find('}') else { break };
        let code = &rest[i + 1..i + j];
        if !code.is_empty() && !crate::symbols::is_known(code) {
            let s = format!("{{{code}}}");
            if !out.contains(&s) {
                out.push(s);
            }
        }
        rest = &rest[i + j + 1..];
    }
    out
}

/// Words the project uses on purpose: every card's names and type line.
pub fn project_words(cards: &[Card]) -> HashSet<String> {
    let mut s = HashSet::new();
    for c in cards {
        for t in [&c.name, &c.original_name, &c.type_line] {
            for w in t.split(|ch: char| !(ch.is_alphabetic() || ch == '\'')) {
                if !w.is_empty() {
                    s.insert(w.to_lowercase());
                }
            }
        }
    }
    s
}

// ============================================================================= backups
fn stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil date from days since 1970 (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}-{:02}-{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn now_label() -> String {
    let s = stamp();
    format!("{} {} UTC", &s[..10], s[11..16].replace('-', ":"))
}

pub fn backup_dir(project: &Path) -> PathBuf {
    project.parent().unwrap_or(Path::new(".")).join("ProxyForge backups")
}

/// Before saving over a project, keep a copy of the old file (the last 5 per project).
pub fn backup_before_save(path: &Path) {
    if !path.exists() {
        return;
    }
    let dir = backup_dir(path);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
    let _ = std::fs::copy(path, dir.join(format!("{stem} {} (UTC).pfproj", stamp())));
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{stem} 2")))).collect())
        .unwrap_or_default();
    old.sort();
    while old.len() > 5 {
        let _ = std::fs::remove_file(old.remove(0));
    }
}

// ============================================================================= art upkeep
fn walk(dir: &Path, depth: usize, out: &mut HashMap<String, PathBuf>, count: &mut usize) {
    if depth > 6 || *count > 60_000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        *count += 1;
        if p.is_dir() {
            walk(&p, depth + 1, out, count);
        } else if let Some(n) = p.file_name() {
            out.entry(n.to_string_lossy().to_lowercase()).or_insert(p);
        }
    }
}

/// Cards whose art file can't be found get it back from `folder` (searched by file name).
pub fn relink_art(app: &mut App, folder: &Path) -> (usize, usize) {
    let mut files = HashMap::new();
    let mut n = 0;
    walk(folder, 0, &mut files, &mut n);
    let (mut fixed, mut still) = (0, 0);
    for i in 0..app.project.cards.len() {
        let c = &app.project.cards[i];
        if c.art_path.is_empty() || app.project.resolve(&c.art_path).exists() {
            continue;
        }
        let name = Path::new(&c.art_path.replace('\\', "/")).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        match files.get(&name) {
            Some(p) => {
                let stored = app.project.import_art(p);
                app.project.cards[i].art_path = stored;
                fixed += 1;
            }
            None => still += 1,
        }
    }
    if fixed > 0 {
        app.changed();
    }
    (fixed, still)
}

pub fn missing_art_count(app: &App) -> usize {
    app.project.cards.iter().filter(|c| !c.art_path.is_empty() && !app.project.resolve(&c.art_path).exists()).count()
}

/// Pictures in the project's art folder that no card (or the card back) uses.
pub fn unused_art(app: &App) -> Vec<PathBuf> {
    let Some(folder) = app.project.folder() else { return vec![] };
    let art = folder.join("art");
    let used: HashSet<PathBuf> = app
        .project
        .cards
        .iter()
        .flat_map(|c| [c.art_path.clone(), c.set_symbol_path.clone()])
        .chain(std::iter::once(app.project.settings.back_image.clone()))
        .filter(|p| !p.is_empty())
        .filter_map(|p| app.project.resolve(&p).canonicalize().ok())
        .collect();
    let Ok(rd) = std::fs::read_dir(&art) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && crate::util::IMAGE_EXT.contains(&p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str()))
        .filter(|p| p.canonicalize().map(|c| !used.contains(&c)).unwrap_or(true))
        .collect();
    v.sort();
    v
}

pub fn clean_unused_dialog(app: &mut App) {
    if app.project.folder().is_none() {
        app.message("Unused art", "Save the project first: unused pictures are looked for in its art folder.");
        return;
    }
    let v = unused_art(app);
    if v.is_empty() {
        app.message("Unused art", "Every picture in the project's art folder is used by a card.");
        return;
    }
    app.tools.unused = Some(v);
}

pub fn unused_ui(app: &mut App, ctx: &egui::Context) {
    let Some(list) = app.tools.unused.clone() else { return };
    let mut open = true;
    let mut close = false;
    egui::Window::new("Unused pictures").open(&mut open).collapsible(false).resizable(false).default_width(480.0).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
        ui.label(format!("{} picture(s) in the art folder aren't used by any card:", list.len()));
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for p in &list {
                ui.label(RichText::new(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).weak());
            }
        });
        crate::editor::hint(ui, "They're moved to an \u{201c}unused\u{201d} folder inside the art folder, not deleted, so nothing is lost.");
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::dialogs::primary(ui, "Move them", true) {
                    if let Some(folder) = app.project.folder() {
                        let dest = folder.join("art").join("unused");
                        let _ = std::fs::create_dir_all(&dest);
                        let mut n = 0;
                        for p in &list {
                            if let Some(name) = p.file_name() {
                                if std::fs::rename(p, dest.join(name)).is_ok() {
                                    n += 1;
                                }
                            }
                        }
                        app.toast(format!("Moved {n} unused picture(s) to art/unused."));
                    }
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    });
    if !open || close {
        app.tools.unused = None;
    }
}

// ============================================================================= big viewer
pub struct Viewer {
    tex: HashMap<String, (String, TextureHandle)>,
    pub compare: Option<String>,
    pub actual: bool,
    pub lens: bool,
}

pub fn open_viewer(app: &mut App) {
    if app.current.is_some() {
        app.viewer = Some(Viewer { tex: HashMap::new(), compare: None, actual: false, lens: true });
    }
}

fn card_texture(app: &App, v: &mut Viewer, ctx: &egui::Context, c: &Card) -> TextureHandle {
    let fp = c.print_fingerprint();
    if let Some((f, t)) = v.tex.get(&c.id) {
        if *f == fp {
            return t.clone();
        }
    }
    let opts = render::Opts::new(3.0, app.project.folder());
    let r = render::render(c, &opts);
    let img = r.img;
    let ci = egui::ColorImage::from_rgba_premultiplied([img.width() as usize, img.height() as usize], img.data());
    let t = ctx.load_texture(format!("view{}", c.id), ci, egui::TextureOptions::LINEAR);
    v.tex.insert(c.id.clone(), (fp, t.clone()));
    t
}

/// Real size on screen: points per millimetre (calibrated by the user, default 96 dpi).
pub fn points_per_mm() -> f32 {
    prefs()["screen_pt_per_mm"].as_f64().map(|v| v as f32).unwrap_or(96.0 / 25.4)
}

pub fn viewer_ui(app: &mut App, ctx: &egui::Context) {
    let Some(mut v) = app.viewer.take() else { return };
    let Some(i) = app.current_idx() else { return };
    let card = app.project.cards[i].clone();
    // the other face, or a card picked to compare with
    let other_id = v.compare.clone().or_else(|| if card.back.is_empty() { app.project.cards.iter().find(|x| x.back == card.id).map(|x| x.id.clone()) } else { Some(card.back.clone()) });
    let other = other_id.and_then(|id| app.project.cards.iter().find(|c| c.id == id).cloned());
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::F11));
    let rect = ctx.content_rect();
    let names: Vec<(String, String)> = app.project.cards.iter().filter(|c| c.id != card.id).map(|c| (c.id.clone(), c.name.clone())).collect();
    egui::Area::new(egui::Id::new("viewer")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        let p = ui.painter();
        p.rect_filled(rect, 0.0, Color32::from_gray(14));
        ui.set_min_size(rect.size());
        *ui.visuals_mut() = egui::Visuals::dark();
        // toolbar
        let bar = egui::Rect::from_min_size(rect.min + Vec2::new(16.0, 12.0), Vec2::new(rect.width() - 32.0, 32.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&card.name).size(18.0).strong().color(Color32::from_gray(235)));
                ui.add_space(16.0);
                ui.checkbox(&mut v.actual, "Actual size").on_hover_text("Shows the card at its printed size (63 × 88 mm). Calibrate below if it doesn't match a real card.");
                if v.actual {
                    let mut k = points_per_mm();
                    if ui.add(egui::Slider::new(&mut k, 2.0..=8.0).text("calibrate")).on_hover_text("Hold a real card against the screen and slide until the sizes match").changed() {
                        save_pref("screen_pt_per_mm", serde_json::json!(k));
                    }
                }
                ui.checkbox(&mut v.lens, "Magnifier").on_hover_text("Zoom in under the mouse");
                ui.label("Compare with");
                let cur = v.compare.as_ref().and_then(|id| names.iter().find(|(i, _)| i == id)).map(|(_, n)| n.clone()).unwrap_or_else(|| if other.is_some() { "its other face".into() } else { "nothing".into() });
                egui::ComboBox::from_id_salt("vcmp").width(200.0).selected_text(cur).show_ui(ui, |ui| {
                    if ui.selectable_label(v.compare.is_none(), "Its other face / nothing").clicked() {
                        v.compare = None;
                    }
                    for (id, n) in &names {
                        if ui.selectable_label(v.compare.as_ref() == Some(id), n).clicked() {
                            v.compare = Some(id.clone());
                        }
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("✖ Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
        });
        // cards
        let area = egui::Rect::from_min_max(rect.min + Vec2::new(16.0, 56.0), rect.max - Vec2::new(16.0, 16.0));
        let n = if other.is_some() { 2.0 } else { 1.0 };
        let ratio = render::BASE_W / render::BASE_H;
        let (mut h, gap) = (area.height(), 24.0);
        if h * ratio * n + gap * (n - 1.0) > area.width() {
            h = (area.width() - gap * (n - 1.0)) / n / ratio;
        }
        if v.actual {
            h = 88.0 * points_per_mm();
        }
        let w = h * ratio;
        let total = w * n + gap * (n - 1.0);
        let mut x = area.center().x - total / 2.0;
        let mut shown = vec![card.clone()];
        if let Some(o) = &other {
            shown.push(o.clone());
        }
        for c in &shown {
            let t = card_texture(app, &mut v, ctx, c);
            let r = egui::Rect::from_min_size(egui::pos2(x, area.center().y - h / 2.0), Vec2::new(w, h));
            let resp = ui.interact(r, egui::Id::new(("vcard", &c.id)), Sense::hover());
            ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
            if v.lens {
                if let Some(pos) = resp.hover_pos() {
                    let lens = 130.0;
                    let zoom = 2.6;
                    let uv = ((pos - r.min) / r.size()).to_pos2();
                    let half = Vec2::splat(lens / (w * zoom)) * Vec2::new(1.0, ratio);
                    let src = egui::Rect::from_min_max(uv - half, uv + half);
                    let dst = egui::Rect::from_center_size(pos, Vec2::splat(lens * 2.0));
                    ui.painter().rect_filled(dst.expand(3.0), 8.0, Color32::from_gray(20));
                    ui.painter().image(t.id(), dst, src, Color32::WHITE);
                    ui.painter().rect_stroke(dst, 6.0, egui::Stroke::new(2.0, Color32::from_gray(220)), egui::StrokeKind::Outside);
                }
            }
            x += w + gap;
        }
    });
    if !close {
        app.viewer = Some(v);
    }
}

// ============================================================================= undo toast
/// Draws the current message as a floating toast, with an Undo button when asked for.
pub fn toast_ui(app: &mut App, ctx: &egui::Context) {
    let Some(t) = &app.toast else { return };
    let (text, undo) = (t.text.clone(), t.undo);
    if !undo {
        return;
    }
    let rect = ctx.content_rect();
    let mut do_undo = false;
    egui::Area::new(egui::Id::new("toast")).order(egui::Order::Foreground).pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(egui::pos2(rect.center().x, rect.bottom() - 44.0)).show(ctx, |ui| {
        egui::Frame::new().fill(Color32::from_gray(32)).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 8)).shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(90) }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&text).color(Color32::from_gray(235)));
                ui.add_space(8.0);
                if ui.add(egui::Button::new(RichText::new("Undo").strong().color(Color32::from_rgb(120, 180, 255))).frame(false)).clicked() {
                    do_undo = true;
                }
            });
        });
    });
    if do_undo {
        app.toast = None;
        app.undo();
    }
}

// ============================================================================= copy / paste cards
const CLIP_KEY: &str = "proxyforge_cards";

pub fn copy_cards(app: &mut App, ctx: &egui::Context) {
    let cards = app.selected_cards();
    if cards.is_empty() {
        return;
    }
    let json = serde_json::json!({ CLIP_KEY: cards });
    ctx.copy_text(json.to_string());
    app.toast(format!("Copied {} card(s). Paste them here or in another project with Ctrl+V.", cards.len()));
}

/// Cards pasted from ProxyForge's clipboard text. Returns false if the text isn't cards.
pub fn paste_cards(app: &mut App, text: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return false };
    let Some(arr) = v.get(CLIP_KEY) else { return false };
    let Ok(cards) = serde_json::from_value::<Vec<Card>>(arr.clone()) else { return false };
    let at = app.current_idx().map(|i| i + 1).unwrap_or(app.project.cards.len());
    // new ids, keeping links between the pasted cards (back faces)
    let mut ids = HashMap::new();
    let mut fresh: Vec<Card> = cards
        .iter()
        .map(|c| {
            let mut n = c.clone_new();
            ids.insert(c.id.clone(), n.id.clone());
            n.deck = app.deck.clone().unwrap_or_default();
            n.printed.clear();
            n
        })
        .collect();
    for c in fresh.iter_mut() {
        c.back = ids.get(&c.back).cloned().unwrap_or_default();
    }
    let n = fresh.len();
    let first = fresh.first().map(|c| c.id.clone());
    for (k, c) in fresh.into_iter().enumerate() {
        app.project.cards.insert(at + k, c);
    }
    app.changed();
    if let Some(f) = first {
        app.select(&f);
    }
    app.toast_undo(format!("Pasted {n} card(s)."));
    true
}

// ============================================================================= command palette
pub struct Palette {
    q: String,
    sel: usize,
    focus: bool,
}

pub fn open_palette(app: &mut App) {
    app.palette = Some(Palette { q: String::new(), sel: 0, focus: true });
}

/// (id, label, shortcut)
const COMMANDS: &[(&str, &str, &str)] = &[
    ("new", "New card", "Ctrl+N"),
    ("search", "Search Scryfall…", "Ctrl+F"),
    ("decklist", "Import a decklist…", ""),
    ("precon", "Import a precon deck…", ""),
    ("tokens", "Add common tokens (Treasure, Food, Banana…)", ""),
    ("newcat", "New category (with the selected cards)", ""),
    ("foldall", "Fold all categories", ""),
    ("unfoldall", "Unfold all categories", ""),
    ("export", "Export for printing…", "Ctrl+P"),
    ("save", "Save", "Ctrl+S"),
    ("open", "Open project…", "Ctrl+O"),
    ("undo", "Undo", "Ctrl+Z"),
    ("redo", "Redo", "Ctrl+Y"),
    ("dup", "Duplicate card", "Ctrl+D"),
    ("del", "Delete selected cards", "Del"),
    ("all", "Select all cards", "Ctrl+A"),
    ("copy", "Copy cards", "Ctrl+C"),
    ("bulk", "Edit many cards…", "Ctrl+E"),
    ("done", "Mark done / not done", "Ctrl+M"),
    ("copystyle", "Copy style", "Ctrl+Shift+C"),
    ("pastestyle", "Paste style onto selected cards", "Ctrl+Shift+V"),
    ("view", "Big preview", "F11"),
    ("stats", "Deck stats", ""),
    ("rename", "Rename from a list…", ""),
    ("symbol", "Set symbol maker…", ""),
    ("tokens", "Make tokens two-sided…", ""),
    ("prints", "Choose a printing…", ""),
    ("decklistout", "Export decklist…", ""),
    ("pack", "Pack project into a .zip…", ""),
    ("relink", "Find missing art…", ""),
    ("unused", "Clean up unused art…", ""),
    ("backups", "Open the backups folder", ""),
    ("help", "Help", "F1"),
    ("updates", "Check for updates", ""),
];

pub fn run(app: &mut App, ctx: &egui::Context, id: &str) {
    match id {
        "new" => app.new_card(),
        "search" => crate::dialogs::open_search(app),
        "decklist" => crate::dialogs::open_decklist(app),
        "precon" => crate::precons::open(app),
        "tokens" => crate::tokens::open(app),
        "newcat" => {
            let name = app.new_category();
            let ids = app.selected.clone();
            app.set_category(&ids, &name);
        }
        "foldall" => app.fold_all(true),
        "unfoldall" => app.fold_all(false),
        "export" => crate::dialogs::open_export(app),
        "save" => {
            app.save();
        }
        "open" => app.open_dialog(),
        "undo" => app.undo(),
        "redo" => app.redo(),
        "dup" => app.duplicate(),
        "del" => app.delete_selected(false),
        "all" => app.select_all(),
        "copy" => copy_cards(app, ctx),
        "bulk" => crate::dialogs::open_bulk_edit(app),
        "done" => app.toggle_done(),
        "copystyle" => app.copy_style(),
        "pastestyle" => app.paste_style(),
        "view" => open_viewer(app),
        "stats" => app.tools.stats = true,
        "rename" => crate::tools::open_rename(app),
        "symbol" => crate::tools::open_symbol(app),
        "tokens" => crate::dialogs::open_token_pairs(app),
        "prints" => {
            if let Some(id) = app.current.clone() {
                crate::tools::open_prints(app, &id);
            }
        }
        "decklistout" => crate::tools::open_decklist(app),
        "pack" => crate::tools::pack_dialog(app),
        "relink" => relink_dialog(app),
        "unused" => clean_unused_dialog(app),
        "backups" => match &app.project.path {
            Some(p) => crate::updater::open_folder(&backup_dir(p)),
            None => app.message("Backups", "Backups are kept next to a saved project. Save it first."),
        },
        "help" => app.help_open = true,
        "updates" => app.check_updates(true),
        _ => {}
    }
}

pub fn relink_dialog(app: &mut App) {
    let missing = missing_art_count(app);
    if missing == 0 {
        app.message("Find missing art", "Every card's art file is where it should be.");
        return;
    }
    let Some(folder) = rfd::FileDialog::new().set_title(format!("Where are the pictures now? ({missing} missing)")).pick_folder() else { return };
    let (fixed, still) = relink_art(app, &folder);
    app.message("Find missing art", format!("Found {fixed} picture(s).{}", if still > 0 { format!("\n{still} are still missing (no file with the same name in that folder or its subfolders).") } else { String::new() }));
}

pub fn palette_ui(app: &mut App, ctx: &egui::Context) {
    let Some(mut p) = app.palette.take() else { return };
    let q = p.q.trim().to_lowercase();
    // commands first, then cards to jump to
    let mut items: Vec<(String, String, String)> = COMMANDS.iter().filter(|(_, l, _)| q.is_empty() || l.to_lowercase().contains(&q)).map(|(id, l, s)| (format!("cmd:{id}"), l.to_string(), s.to_string())).collect();
    if !q.is_empty() {
        for c in app.project.cards.iter().filter(|c| c.name.to_lowercase().contains(&q) || c.original_name.to_lowercase().contains(&q)).take(12) {
            items.push((format!("card:{}", c.id), format!("Go to {}", c.name), c.original_name.clone()));
        }
    }
    p.sel = p.sel.min(items.len().saturating_sub(1));
    let (up, down, enter, esc) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if up {
        p.sel = p.sel.saturating_sub(1);
    }
    if down && p.sel + 1 < items.len() {
        p.sel += 1;
    }
    let mut pick: Option<String> = if enter { items.get(p.sel).map(|x| x.0.clone()) } else { None };
    let mut close = esc;
    let rect = ctx.content_rect();
    egui::Area::new(egui::Id::new("palette_bg")).order(egui::Order::Middle).fixed_pos(rect.min).show(ctx, |ui| {
        let r = ui.allocate_rect(rect, Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(90));
        if r.clicked() {
            close = true;
        }
    });
    egui::Area::new(egui::Id::new("palette")).order(egui::Order::Foreground).pivot(egui::Align2::CENTER_TOP).fixed_pos(egui::pos2(rect.center().x, rect.top() + 90.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(10)).corner_radius(12).show(ui, |ui| {
            ui.set_width(520.0);
            let r = ui.add(egui::TextEdit::singleline(&mut p.q).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)).hint_text("Type a command or a card name…"));
            if p.focus {
                r.request_focus();
                p.focus = false;
            }
            if r.changed() {
                p.sel = 0;
            }
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (k, (id, label, sc)) in items.iter().enumerate() {
                    let sel = k == p.sel;
                    let resp = ui.add(egui::Button::selectable(sel, label).min_size(Vec2::new(500.0, 26.0)));
                    if !sc.is_empty() {
                        ui.painter().text(resp.rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, sc, egui::FontId::proportional(12.0), ui.visuals().weak_text_color());
                    }
                    if sel && (up || down) {
                        resp.scroll_to_me(None);
                    }
                    if resp.clicked() {
                        pick = Some(id.clone());
                    }
                }
                if items.is_empty() {
                    ui.label(RichText::new("Nothing matches.").weak());
                }
            });
        });
    });
    if let Some(id) = pick {
        if let Some(c) = id.strip_prefix("card:") {
            app.deck = None;
            app.select(c);
        } else if let Some(c) = id.strip_prefix("cmd:") {
            run(app, ctx, c);
        }
        return;
    }
    if !close {
        app.palette = Some(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spell() {
        let extra = HashSet::new();
        assert!(typos("Draw a card. Creatures you control get +1/+1 until end of turn.", &extra).is_empty());
        assert_eq!(typos("Exile target creatrue. Scry 2.", &extra), vec!["creatrue".to_string()]);
        assert!(typos("{T}: Add {G}. Yuuma's tokens attack.", &extra).is_empty());
        assert_eq!(unknown_symbols("{T}: Add {G}{2}{W/U}{qq}"), vec!["{qq}".to_string()]);
    }
    #[test]
    fn stamp_format() {
        let s = stamp();
        assert_eq!(s.len(), 19);
        assert!(s.starts_with("20"));
    }
}
