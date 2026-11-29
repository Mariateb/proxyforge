//! Extra tool windows: rename from a list, card presets, set symbol maker, deck stats,
//! decklist export, and packing a project into one .zip file.

use crate::app::{App, save_pref};
use crate::editor::{hint, section};
use crate::gfx::{self, Gray, Img};
use crate::model::{Card, Project};
use crate::text::{self, FontKind};
use eframe::egui::{self, Color32, RichText, Sense, TextureHandle, Vec2};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Tools {
    pub rename: Option<RenameDlg>,
    pub stats: bool,
    pub decklist: Option<DecklistDlg>,
    pub symbol: Option<SymbolDlg>,
    pub preset_name: Option<String>,
    pub prints: Option<PrintsDlg>,
    pub unused: Option<Vec<std::path::PathBuf>>,
}

impl Tools {
    pub fn any_open(&self) -> bool {
        self.rename.is_some() || self.stats || self.decklist.is_some() || self.symbol.is_some() || self.preset_name.is_some() || self.prints.is_some() || self.unused.is_some()
    }
}

fn window<'a>(ctx: &egui::Context, title: &'a str) -> egui::Window<'a> {
    egui::Window::new(title).collapsible(false).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
}

fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let accent = ui.visuals().hyperlink_color;
    ui.add_enabled(enabled, egui::Button::new(RichText::new(label).strong().color(Color32::WHITE)).fill(accent).min_size(Vec2::new(90.0, 28.0))).clicked()
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if let Some(mut d) = app.tools.rename.take() {
        if rename_ui(app, ctx, &mut d) {
            app.tools.rename = Some(d);
        }
    }
    if app.tools.stats {
        stats_ui(app, ctx);
    }
    if let Some(mut d) = app.tools.decklist.take() {
        if decklist_ui(app, ctx, &mut d) {
            app.tools.decklist = Some(d);
        }
    }
    if let Some(mut d) = app.tools.symbol.take() {
        if symbol_ui(app, ctx, &mut d) {
            app.tools.symbol = Some(d);
        }
    }
    if let Some(mut d) = app.tools.prints.take() {
        if prints_ui(app, ctx, &mut d) {
            app.tools.prints = Some(d);
        }
    }
    if let Some(mut n) = app.tools.preset_name.take() {
        if preset_name_ui(app, ctx, &mut n) {
            app.tools.preset_name = Some(n);
        }
    }
}

// ============================================================================= rename from a list
pub struct RenameDlg {
    text: String,
}

pub fn open_rename(app: &mut App) {
    app.tools.rename = Some(RenameDlg { text: String::new() });
}

/// "Proxy name = Real name" (or the other way round) per line → (card index, new proxy name).
pub fn rename_matches(cards: &[Card], text: &str, only: &dyn Fn(&Card) -> bool) -> (Vec<(usize, String)>, Vec<String>) {
    let mut found = vec![];
    let mut missing = vec![];
    let norm = |s: &str| s.trim().to_lowercase();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with("//") {
            continue;
        }
        let Some((a, b)) = l.split_once('=') else {
            missing.push(format!("{l}  (no \u{201c}=\u{201d})"));
            continue;
        };
        let (a, b) = (a.trim(), b.trim());
        let mut hit = false;
        for (want_real, proxy) in [(b, a), (a, b)] {
            let w = norm(want_real);
            let idx: Vec<usize> = cards.iter().enumerate().filter(|(_, c)| only(c) && !c.original_name.is_empty() && norm(&c.original_name) == w).map(|(i, _)| i).collect();
            if !idx.is_empty() {
                for i in idx {
                    found.push((i, proxy.to_string()));
                }
                hit = true;
                break;
            }
        }
        if !hit {
            missing.push(l.to_string());
        }
    }
    (found, missing)
}

fn rename_ui(app: &mut App, ctx: &egui::Context, d: &mut RenameDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let cards = app.project.cards.clone();
    let view = |c: &Card| app.in_view(c);
    let (found, missing) = rename_matches(&cards, &d.text, &view);
    window(ctx, "Rename cards from a list").open(&mut open).default_size([620.0, 560.0]).show(ctx, |ui| {
        hint(ui, "One card per line: proxy name = real card name (either order works), e.g. \u{201c}Yuuma, Avaricious Beast God = The Locust God\u{201d}. Every card with that real name gets the proxy name.");
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("rn_in").max_height(200.0).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut d.text).desired_rows(9).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).hint_text("Yuuma, Avaricious Beast God = The Locust God\nRan Yakumo = Talrand, Sky Summoner"));
        });
        ui.add_space(8.0);
        section(ui, &format!("Will rename {} card(s)", found.len()), |ui| {
            egui::ScrollArea::vertical().id_salt("rn_out").max_height(180.0).show(ui, |ui| {
                egui::Grid::new("rn").num_columns(3).spacing([10.0, 4.0]).striped(true).show(ui, |ui| {
                    for (i, n) in &found {
                        ui.label(RichText::new(&cards[*i].original_name).weak());
                        ui.label("->");
                        ui.label(n);
                        ui.end_row();
                    }
                });
                for m in &missing {
                    ui.label(RichText::new(format!("Not found: {m}")).color(Color32::from_rgb(200, 120, 40)));
                }
            });
        });
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Rename", !found.is_empty()) {
                    for (i, n) in &found {
                        app.project.cards[*i].name = n.clone();
                    }
                    app.changed();
                    app.toast_undo(format!("Renamed {} card(s).", found.len()));
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    });
    open && !close
}

// ============================================================================= presets
/// The card settings a preset carries (look, options, colors, text sizes, art adjustments).
pub const PRESET_FIELDS: [&str; 24] = [
    "frame", "token", "borderless", "legendary", "land", "inverted", "big_symbol", "transform_icon", "skin", "color", "color2", "name_color", "text_color", "name_size", "type_size",
    "text_size", "center_text", "auto_italic_reminder", "art_brightness", "art_contrast", "art_saturation", "rarity", "set_code", "show_original_name",
];

pub fn load_presets() -> Vec<(String, Value)> {
    crate::app::prefs()["presets"].as_array().map(|a| a.iter().filter_map(|p| Some((p["name"].as_str()?.to_string(), p["card"].clone()))).collect()).unwrap_or_default()
}

fn store_presets(list: &[(String, Value)]) {
    save_pref("presets", Value::Array(list.iter().map(|(n, v)| serde_json::json!({"name": n, "card": v})).collect()));
}

pub fn preset_from(card: &Card) -> Value {
    let v = serde_json::to_value(card).unwrap_or_default();
    let mut out = serde_json::Map::new();
    for f in PRESET_FIELDS {
        if let Some(x) = v.get(f) {
            out.insert(f.to_string(), x.clone());
        }
    }
    Value::Object(out)
}

pub fn apply_preset(card: &mut Card, preset: &Value) {
    let Ok(mut v) = serde_json::to_value(&*card) else { return };
    if let Some(o) = preset.as_object() {
        for (k, x) in o {
            if PRESET_FIELDS.contains(&k.as_str()) {
                v[k] = x.clone();
            }
        }
    }
    if let Ok(c) = serde_json::from_value::<Card>(v) {
        *card = c;
    }
}

pub fn apply_preset_to_selection(app: &mut App, name: &str) {
    let Some((_, p)) = app.presets.iter().find(|(n, _)| n == name).cloned() else { return };
    let ids = if app.selected.is_empty() { app.current.clone().into_iter().collect() } else { app.selected.clone() };
    let mut n = 0;
    for c in app.project.cards.iter_mut().filter(|c| ids.contains(&c.id)) {
        apply_preset(c, &p);
        n += 1;
    }
    app.changed();
    app.toast_undo(format!("Applied \u{201c}{name}\u{201d} to {n} card(s)."));
}

pub fn delete_preset(app: &mut App, name: &str) {
    app.presets.retain(|(n, _)| n != name);
    store_presets(&app.presets);
}

fn preset_name_ui(app: &mut App, ctx: &egui::Context, name: &mut String) -> bool {
    let mut open = true;
    let mut close = false;
    window(ctx, "Save style as a preset").open(&mut open).resizable(false).default_width(380.0).show(ctx, |ui| {
        hint(ui, "Saves this card's look, options, colors, text sizes and art adjustments. Presets work in every project.");
        ui.add_space(6.0);
        let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).hint_text("e.g. Yuuma spell card"));
        r.request_focus();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if primary(ui, "Save", !name.trim().is_empty()) || (enter && !name.trim().is_empty()) {
                    if let Some(i) = app.current_idx() {
                        let p = preset_from(&app.project.cards[i]);
                        let n = name.trim().to_string();
                        app.presets.retain(|(x, _)| *x != n);
                        app.presets.push((n.clone(), p));
                        store_presets(&app.presets);
                        app.toast(format!("Saved preset \u{201c}{n}\u{201d}."));
                    }
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    });
    open && !close
}

// ============================================================================= deck stats
pub fn mana_value(cost: &str) -> f32 {
    crate::symbols::parse_cost(cost)
        .iter()
        .map(|c| {
            if let Ok(n) = c.parse::<f32>() {
                return n;
            }
            if let Some((a, _)) = c.split_once('/') {
                if let Ok(n) = a.parse::<f32>() {
                    return n;
                }
            }
            if c == "X" || c == "Y" || c == "Z" { 0.0 } else { 1.0 }
        })
        .sum()
}

fn bar_chart(ui: &mut egui::Ui, data: &[(String, f32, Color32)], height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height + 34.0), Sense::hover());
    let p = ui.painter();
    let max = data.iter().map(|d| d.1).fold(1.0f32, f32::max);
    let n = data.len().max(1) as f32;
    let slot = w / n;
    let txt = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    for (i, (label, v, col)) in data.iter().enumerate() {
        let x0 = rect.left() + i as f32 * slot + slot * 0.18;
        let bw = slot * 0.64;
        let bh = (v / max) * height;
        let base = rect.top() + 14.0 + height;
        let r = egui::Rect::from_min_max(egui::pos2(x0, base - bh), egui::pos2(x0 + bw, base));
        p.rect_filled(r, 3.0, *col);
        if *v > 0.0 {
            p.text(egui::pos2(x0 + bw / 2.0, base - bh - 2.0), egui::Align2::CENTER_BOTTOM, format!("{}", *v as i64), egui::FontId::proportional(12.0), txt);
        }
        p.text(egui::pos2(x0 + bw / 2.0, base + 4.0), egui::Align2::CENTER_TOP, label, egui::FontId::proportional(12.0), weak);
    }
}

fn stats_ui(app: &mut App, ctx: &egui::Context) {
    let mut open = true;
    let cards: Vec<Card> = app.project.cards.iter().filter(|c| app.in_view(c) && !c.back_only).cloned().collect();
    let title = match &app.deck {
        Some(d) => format!("Deck stats — {d}"),
        None => "Deck stats — all cards".to_string(),
    };
    let accent = ctx.style().visuals.hyperlink_color;
    window(ctx, "Deck stats").open(&mut open).default_width(560.0).show(ctx, |ui| {
        ui.heading(title);
        let n = |f: &dyn Fn(&Card) -> bool| -> i64 { cards.iter().filter(|c| f(c)).map(|c| c.copies.max(0)).sum() };
        let total = n(&|c| !c.is_token());
        let tokens = n(&|c| c.is_token());
        let lands = n(&|c| !c.is_token() && c.type_line.to_lowercase().contains("land"));
        let spells: Vec<&Card> = cards.iter().filter(|c| !c.is_token() && !c.type_line.to_lowercase().contains("land")).collect();
        let mv_total: f32 = spells.iter().map(|c| mana_value(&c.mana_cost) * c.copies.max(0) as f32).sum();
        let spell_n: i64 = spells.iter().map(|c| c.copies.max(0)).sum();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (label, v) in [("Cards", total.to_string()), ("Lands", lands.to_string()), ("Tokens", tokens.to_string()), ("Avg. mana value", if spell_n > 0 { format!("{:.2}", mv_total / spell_n as f32) } else { "–".into() })] {
                egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(v).size(20.0).strong());
                        ui.label(RichText::new(label).weak().small());
                    });
                });
            }
        });
        ui.add_space(8.0);
        section(ui, "Mana curve (spells)", |ui| {
            let mut buckets = [0f32; 8];
            for c in &spells {
                let mv = mana_value(&c.mana_cost).round() as usize;
                buckets[mv.min(7)] += c.copies.max(0) as f32;
            }
            let data: Vec<(String, f32, Color32)> = buckets.iter().enumerate().map(|(i, v)| (if i == 7 { "7+".into() } else { i.to_string() }, *v, accent)).collect();
            bar_chart(ui, &data, 110.0);
        });
        ui.columns(2, |cols| {
            section(&mut cols[0], "Colors (mana symbols)", |ui| {
                let mut pips: BTreeMap<usize, f32> = BTreeMap::new();
                let order = ["W", "U", "B", "R", "G", "C"];
                for c in &spells {
                    for code in crate::symbols::parse_cost(&c.mana_cost) {
                        for (k, o) in order.iter().enumerate() {
                            if code.split('/').any(|p| p == *o) {
                                *pips.entry(k).or_default() += c.copies.max(0) as f32;
                            }
                        }
                    }
                }
                let cols = [Color32::from_rgb(240, 230, 190), Color32::from_rgb(60, 130, 210), Color32::from_rgb(80, 70, 80), Color32::from_rgb(210, 70, 50), Color32::from_rgb(60, 150, 80), Color32::from_rgb(170, 170, 170)];
                let data: Vec<(String, f32, Color32)> = order.iter().enumerate().map(|(k, o)| (o.to_string(), *pips.get(&k).unwrap_or(&0.0), cols[k])).collect();
                bar_chart(ui, &data, 80.0);
            });
            section(&mut cols[1], "Card types", |ui| {
                let types = ["Creature", "Instant", "Sorcery", "Artifact", "Enchantment", "Planeswalker", "Land"];
                egui::Grid::new("st_types").num_columns(2).spacing([16.0, 3.0]).show(ui, |ui| {
                    for t in types {
                        let k = n(&|c| !c.is_token() && c.type_line.to_lowercase().contains(&t.to_lowercase()));
                        if k > 0 {
                            ui.label(t);
                            ui.label(RichText::new(k.to_string()).strong());
                            ui.end_row();
                        }
                    }
                });
            });
        });
        section(ui, "Commander checks", |ui| {
            let ok_c = Color32::from_rgb(90, 190, 120);
            let warn_c = Color32::from_rgb(230, 160, 50);
            for ch in commander_checks(&cards) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if ch.ok { "✔" } else { "⚠" }).color(if ch.ok { ok_c } else { warn_c }));
                    ui.label(&ch.title);
                });
                if !ch.detail.is_empty() {
                    ui.indent(ui.id().with(&ch.title), |ui| {
                        let shown: Vec<&String> = ch.detail.iter().take(8).collect();
                        let mut t = shown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
                        if ch.detail.len() > 8 {
                            t += &format!(" and {} more", ch.detail.len() - 8);
                        }
                        ui.add(egui::Label::new(RichText::new(t).weak().small()).wrap());
                    });
                }
            }
            hint(ui, "Color identity is read from the mana symbols in each card's cost and text. Game Changers list as of November 2026.");
        });
        section(ui, "Proxy progress", |ui| {
            let done = cards.iter().filter(|c| c.done).count();
            let named = cards.iter().filter(|c| !c.original_name.is_empty() && c.name.trim().to_lowercase() != c.original_name.trim().to_lowercase()).count();
            let with_art = cards.iter().filter(|c| !c.art_path.is_empty()).count();
            let all = cards.len().max(1);
            for (label, k) in [("Marked done", done), ("Have a proxy name", named), ("Have art", with_art)] {
                ui.horizontal(|ui| {
                    ui.add_sized([130.0, 18.0], egui::Label::new(label));
                    ui.add(egui::ProgressBar::new(k as f32 / all as f32).desired_width(260.0).text(format!("{k} / {}", cards.len())));
                });
            }
        });
    });
    if !open {
        app.tools.stats = false;
    }
}


// ============================================================================= commander checks
/// The Commander "Game Changers" list (as of November 2026; it changes from time to time).
pub const GAME_CHANGERS: [&str; 53] = [
    "Ad Nauseam",
    "Ancient Tomb",
    "Aura Shards",
    "Biorhythm",
    "Bolas's Citadel",
    "Braids, Cabal Minion",
    "Chrome Mox",
    "Coalition Victory",
    "Consecrated Sphinx",
    "Crop Rotation",
    "Cyclonic Rift",
    "Demonic Tutor",
    "Drannith Magistrate",
    "Enlightened Tutor",
    "Farewell",
    "Field of the Dead",
    "Fierce Guardianship",
    "Force of Will",
    "Gaea's Cradle",
    "Gamble",
    "Gifts Ungiven",
    "Glacial Chasm",
    "Grand Arbiter Augustin IV",
    "Grim Monolith",
    "Humility",
    "Imperial Seal",
    "Intuition",
    "Jeska's Will",
    "Lion's Eye Diamond",
    "Mana Vault",
    "Mishra's Workshop",
    "Mox Diamond",
    "Mystical Tutor",
    "Narset, Parter of Veils",
    "Natural Order",
    "Necropotence",
    "Notion Thief",
    "Opposition Agent",
    "Orcish Bowmasters",
    "Panoptic Mirror",
    "Rhystic Study",
    "Seedborn Muse",
    "Serra's Sanctum",
    "Smothering Tithe",
    "Survival of the Fittest",
    "Teferi's Protection",
    "Tergrid, God of Fright",
    "Thassa's Oracle",
    "The One Ring",
    "The Tabernacle at Pendrell Vale",
    "Underworld Breach",
    "Vampiric Tutor",
    "Worldly Tutor",
];

/// Cards a deck may run any number of.
const ANY_NUMBER: [&str; 12] = ["Relentless Rats", "Rat Colony", "Shadowborn Apostle", "Persistent Petitioners", "Dragon's Approach", "Slime Against Humanity", "Hare Apparent", "Templar Knight", "Cid, Timeless Artificer", "Seven Dwarves", "Nazgûl", "Tempest Hawk"];

pub fn real_name(c: &Card) -> String {
    let n = if c.original_name.trim().is_empty() { c.name.trim() } else { c.original_name.trim() };
    n.split(" // ").next().unwrap_or(n).to_string()
}

/// Colors a card's mana symbols (cost and rules text) use: a subset of "WUBRG".
pub fn identity(c: &Card) -> String {
    let mut have = [false; 5];
    let mut scan = |t: &str| {
        let mut rest = t;
        while let Some(i) = rest.find('{') {
            let Some(j) = rest[i..].find('}') else { break };
            let sym = &rest[i + 1..i + j];
            for (k, col) in ["W", "U", "B", "R", "G"].iter().enumerate() {
                if sym.split('/').any(|p| p == *col) {
                    have[k] = true;
                }
            }
            rest = &rest[i + j + 1..];
        }
    };
    scan(&c.mana_cost);
    scan(&c.rules_text);
    for a in &c.abilities {
        scan(&a.text);
    }
    if have.iter().all(|h| !h) {
        // no symbols (e.g. a whole-card picture): fall back to the frame colors
        for col in [&c.color, &c.color2] {
            if let Some(k) = ["W", "U", "B", "R", "G"].iter().position(|x| x == col) {
                have[k] = true;
            }
        }
    }
    ["W", "U", "B", "R", "G"].iter().zip(have).filter(|(_, h)| *h).map(|(c, _)| *c).collect()
}

pub struct Check {
    pub ok: bool,
    pub title: String,
    pub detail: Vec<String>,
}

pub fn commander_checks(cards: &[Card]) -> Vec<Check> {
    let deck: Vec<&Card> = cards.iter().filter(|c| !c.back_only && !c.is_token() && c.copies > 0).collect();
    let cmd: Vec<&Card> = deck.iter().copied().filter(|c| c.commander).collect();
    let mut out = vec![];
    // commander
    out.push(match cmd.len() {
        0 => Check { ok: false, title: "No commander chosen".into(), detail: vec!["Right-click your commander in the card list > Set as commander.".into()] },
        1 | 2 => Check { ok: true, title: format!("Commander: {}", cmd.iter().map(|c| real_name(c)).collect::<Vec<_>>().join(" + ")), detail: vec![] },
        n => Check { ok: false, title: format!("{n} commanders marked"), detail: vec!["A deck has one commander (two with Partner or a Background).".into()] },
    });
    // size
    let total: i64 = deck.iter().map(|c| c.copies).sum();
    out.push(Check { ok: total == 100, title: format!("{total} cards{}", if total == 100 { "" } else { " (a Commander deck has exactly 100, commander included)" }), detail: vec![] });
    // singleton
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    for c in &deck {
        let basic = c.type_line.to_lowercase().contains("basic");
        if basic {
            continue;
        }
        *counts.entry(real_name(c)).or_default() += c.copies;
    }
    let extra: Vec<String> = counts.iter().filter(|(n, k)| **k > 1 && !ANY_NUMBER.iter().any(|a| a.eq_ignore_ascii_case(n))).map(|(n, k)| format!("{k}× {n}")).collect();
    out.push(Check { ok: extra.is_empty(), title: if extra.is_empty() { "Singleton: one copy of each card".into() } else { format!("{} card(s) with more than one copy", extra.len()) }, detail: extra });
    // color identity
    if !cmd.is_empty() {
        let allowed: String = cmd.iter().map(|c| identity(c)).collect();
        let outside: Vec<String> = deck
            .iter()
            .filter(|c| !c.commander)
            .filter_map(|c| {
                let id = identity(c);
                let bad: String = id.chars().filter(|ch| !allowed.contains(*ch)).collect();
                (!bad.is_empty()).then(|| format!("{} ({bad})", real_name(c)))
            })
            .collect();
        let shown = if allowed.is_empty() { "colorless".to_string() } else { allowed.chars().collect::<std::collections::BTreeSet<_>>().into_iter().collect() };
        out.push(Check { ok: outside.is_empty(), title: if outside.is_empty() { format!("Color identity: everything fits {shown}") } else { format!("{} card(s) outside {shown}", outside.len()) }, detail: outside });
    }
    // game changers
    let gc: Vec<String> = deck.iter().filter(|c| GAME_CHANGERS.iter().any(|g| g.eq_ignore_ascii_case(&real_name(c)))).map(|c| real_name(c)).collect();
    let bracket = match gc.len() {
        0 => "fits brackets 1–2",
        1..=3 => "bracket 3 at most allows 3",
        _ => "bracket 4 or higher",
    };
    out.push(Check { ok: gc.len() <= 3, title: format!("{} Game Changer(s): {bracket}", gc.len()), detail: gc });
    out
}

// ============================================================================= decklist export
pub struct DecklistDlg {
    proxies: bool,
    tokens: bool,
    text: String,
}

pub fn open_decklist(app: &mut App) {
    app.tools.decklist = Some(DecklistDlg { proxies: false, tokens: true, text: String::new() });
}

pub fn decklist_text(cards: &[Card], proxies: bool, tokens: bool) -> String {
    // card list categories become the list's section titles (and come back on import)
    let mut groups: Vec<(String, Vec<(String, i64)>)> = vec![(String::new(), vec![])];
    let mut toks: Vec<(String, i64)> = vec![];
    for c in cards.iter().filter(|c| !c.back_only && c.copies > 0) {
        let real = if c.original_name.trim().is_empty() { c.name.trim().to_string() } else { c.original_name.trim().to_string() };
        let line = if proxies && !c.name.trim().is_empty() && c.name.trim() != real { format!("{real} = {}", c.name.trim()) } else { real };
        let list = if c.is_token() {
            &mut toks
        } else {
            let cat = c.category.trim().to_string();
            let k = match groups.iter().position(|g| g.0 == cat) {
                Some(k) => k,
                None => {
                    groups.push((cat, vec![]));
                    groups.len() - 1
                }
            };
            &mut groups[k].1
        };
        match list.iter_mut().find(|(l, _)| *l == line) {
            Some(e) => e.1 += c.copies,
            None => list.push((line, c.copies)),
        }
    }
    let mut out = String::new();
    for (cat, list) in groups.iter().filter(|g| !g.1.is_empty()) {
        if !cat.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out += &format!("{cat}:\n");
        }
        out += &list.iter().map(|(l, n)| format!("{n} {l}\n")).collect::<String>();
    }
    if tokens && !toks.is_empty() {
        out += "\nTokens:\n";
        out += &toks.iter().map(|(l, n)| format!("{n} {l}\n")).collect::<String>();
    }
    out
}

fn decklist_ui(app: &mut App, ctx: &egui::Context, d: &mut DecklistDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let cards: Vec<Card> = app.project.cards.iter().filter(|c| app.in_view(c)).cloned().collect();
    d.text = decklist_text(&cards, d.proxies, d.tokens);
    window(ctx, "Export decklist").open(&mut open).default_size([560.0, 560.0]).show(ctx, |ui| {
        ui.radio_value(&mut d.proxies, false, RichText::new("Real card names").strong());
        hint(ui, "For Moxfield, Archidekt and other deck builders.");
        ui.radio_value(&mut d.proxies, true, RichText::new("Real names with proxy names").strong());
        hint(ui, "\u{201c}1 The Locust God = Yuuma, Avaricious Beast God\u{201d}: imports straight back into ProxyForge with your names.");
        ui.checkbox(&mut d.tokens, "Include tokens (under \u{201c}Tokens:\u{201d})");
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            let mut t = d.text.clone();
            ui.add(egui::TextEdit::multiline(&mut t).desired_rows(14).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).interactive(true));
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Save .txt…", true) {
                    let name = app.deck.clone().unwrap_or_else(|| "decklist".into());
                    if let Some(p) = rfd::FileDialog::new().add_filter("Text", &["txt"]).set_file_name(format!("{name}.txt")).save_file() {
                        match std::fs::write(&p, &d.text) {
                            Ok(()) => app.toast(format!("Saved {}", p.display())),
                            Err(e) => app.message("Export decklist", e.to_string()),
                        }
                    }
                }
                if ui.button("📋 Copy").clicked() {
                    ui.ctx().copy_text(d.text.clone());
                    app.toast("Decklist copied.");
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
    });
    open && !close
}

// ============================================================================= set symbol maker
pub const SHAPES: [&str; 6] = ["Circle", "Shield", "Diamond", "Star", "Hexagon", "Crest"];
pub const SYMBOL_COLORS: [(&str, [u8; 3], [u8; 3]); 5] = [
    ("Common (black)", [40, 40, 40], [10, 10, 10]),
    ("Uncommon (silver)", [215, 225, 232], [110, 125, 135]),
    ("Rare (gold)", [235, 205, 120], [150, 110, 40]),
    ("Mythic (orange)", [245, 150, 50], [190, 50, 20]),
    ("Special (purple)", [190, 140, 230], [90, 40, 140]),
];

pub struct SymbolDlg {
    shape: usize,
    letters: String,
    color: usize,
    to: usize, // 0 current card, 1 selected, 2 shown deck
    tex: Option<(String, TextureHandle)>,
}

pub fn open_symbol(app: &mut App) {
    let letters = app.deck.as_deref().unwrap_or("PRX").chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase();
    app.tools.symbol = Some(SymbolDlg { shape: 0, letters, color: 2, to: 2, tex: None });
}

fn shape_points(shape: usize, cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    let poly = |n: usize, rot: f32, rr: &dyn Fn(usize) -> f32| -> Vec<(f32, f32)> {
        (0..n).map(|i| {
            let a = rot + i as f32 * std::f32::consts::TAU / n as f32;
            (cx + rr(i) * a.cos(), cy + rr(i) * a.sin())
        }).collect()
    };
    match shape {
        1 => {
            // shield: flat top, curved sides to a point
            let mut v = vec![(cx - r * 0.85, cy - r * 0.85), (cx + r * 0.85, cy - r * 0.85)];
            for i in 0..=20 {
                let t = i as f32 / 20.0;
                v.push((cx + r * 0.85 * (1.0 - t).powf(0.7), cy - r * 0.85 + t * r * 1.85));
            }
            for i in (0..=20).rev() {
                let t = i as f32 / 20.0;
                v.push((cx - r * 0.85 * (1.0 - t).powf(0.7), cy - r * 0.85 + t * r * 1.85));
            }
            v
        }
        2 => poly(4, -std::f32::consts::FRAC_PI_2, &|i| if i % 2 == 0 { r } else { r * 0.72 }),
        3 => poly(10, -std::f32::consts::FRAC_PI_2, &|i| if i % 2 == 0 { r } else { r * 0.48 }),
        4 => poly(6, 0.0, &|_| r * 0.95),
        5 => {
            // crest: three points on top, round bottom
            let mut v = vec![(cx - r * 0.9, cy - r * 0.3), (cx - r * 0.6, cy - r * 0.95), (cx - r * 0.3, cy - r * 0.45), (cx, cy - r), (cx + r * 0.3, cy - r * 0.45), (cx + r * 0.6, cy - r * 0.95), (cx + r * 0.9, cy - r * 0.3)];
            for i in 0..=24 {
                let a = i as f32 / 24.0 * std::f32::consts::PI;
                v.push((cx + r * 0.9 * a.cos(), cy - r * 0.3 + r * 1.2 * a.sin()));
            }
            v
        }
        _ => poly(64, 0.0, &|_| r * 0.95),
    }
}

/// A set symbol picture: black outline, gradient fill, letters cut out in black.
pub fn make_symbol(shape: usize, letters: &str, color: usize, size: u32) -> Img {
    let s = size as f32;
    let (c, r) = (s / 2.0, s * 0.44);
    let outer = gfx::polygon_mask(size, size, &shape_points(shape, c, c, r));
    let inner = gfx::polygon_mask(size, size, &shape_points(shape, c, c, r * 0.86));
    let mut img = gfx::color_layer(&outer, [0, 0, 0], 1.0);
    let (_, top, bottom) = SYMBOL_COLORS[color.min(SYMBOL_COLORS.len() - 1)];
    let mut grad = gfx::new_img(size, size);
    {
        let d = grad.data_mut();
        for y in 0..size {
            let t = y as f32 / s;
            let col: Vec<u8> = (0..3).map(|k| (top[k] as f32 * (1.0 - t) + bottom[k] as f32 * t) as u8).collect();
            for x in 0..size {
                let i = ((y * size + x) * 4) as usize;
                d[i] = col[0];
                d[i + 1] = col[1];
                d[i + 2] = col[2];
                d[i + 3] = 255;
            }
        }
    }
    gfx::apply_mask(&mut grad, &inner);
    gfx::over(&mut img, &grad, 0, 0);
    let l = letters.trim();
    if !l.is_empty() {
        let mut size_t = s * if l.chars().count() <= 1 { 0.62 } else if l.chars().count() == 2 { 0.46 } else { 0.34 };
        while text::width(FontKind::Name, size_t, l) > r * 1.45 && size_t > 6.0 {
            size_t -= 1.0;
        }
        let light = color != 0;
        text::draw_anchored(&mut img, FontKind::Name, size_t, c, c + s * 0.02, l, if light { [0, 0, 0, 255] } else { [235, 235, 235, 255] }, 'm', 'm');
    }
    // keep the letters inside the shape
    let mut keep = Gray::new(size, size, 0);
    keep.data.copy_from_slice(&outer.data);
    gfx::apply_mask(&mut img, &keep);
    img
}

fn symbol_ui(app: &mut App, ctx: &egui::Context, d: &mut SymbolDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let key = format!("{}|{}|{}", d.shape, d.letters, d.color);
    if d.tex.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
        let img = make_symbol(d.shape, &d.letters, d.color, 160);
        let ci = egui::ColorImage::from_rgba_premultiplied([160, 160], img.data());
        d.tex = Some((key, ctx.load_texture("symprev", ci, egui::TextureOptions::LINEAR)));
    }
    let n_sel = app.selected.len();
    window(ctx, "Set symbol maker").open(&mut open).resizable(false).default_width(520.0).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(10).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                if let Some((_, t)) = &d.tex {
                    ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(150.0)));
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                egui::Grid::new("symg").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    ui.label("Shape");
                    ui.horizontal_wrapped(|ui| {
                        for (k, n) in SHAPES.iter().enumerate() {
                            ui.selectable_value(&mut d.shape, k, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("Letters");
                    let mut t = d.letters.clone();
                    if ui.add(egui::TextEdit::singleline(&mut t).desired_width(80.0).char_limit(3)).changed() {
                        d.letters = t.to_uppercase();
                    }
                    ui.end_row();
                    ui.label("Color");
                    egui::ComboBox::from_id_salt("symc").width(170.0).selected_text(SYMBOL_COLORS[d.color].0).show_ui(ui, |ui| {
                        for (k, (n, _, _)) in SYMBOL_COLORS.iter().enumerate() {
                            ui.selectable_value(&mut d.color, k, *n);
                        }
                    });
                    ui.end_row();
                    ui.label("Use it on");
                    ui.vertical(|ui| {
                        ui.radio_value(&mut d.to, 0, "This card");
                        ui.add_enabled(n_sel > 1, egui::RadioButton::new(d.to == 1, format!("Selected cards ({n_sel})"))).clicked().then(|| d.to = 1);
                        ui.radio_value(&mut d.to, 2, match &app.deck { Some(x) => format!("Every card in {x}"), None => "Every card".to_string() });
                    });
                    ui.end_row();
                });
            });
        });
        ui.add_space(8.0);
        hint(ui, "Tip: one symbol per deck makes it easy to sort printed proxies.");
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Use this symbol", true) {
                    let img = make_symbol(d.shape, &d.letters, d.color, 256);
                    let dir = app.project.folder().map(|f| f.join("art")).unwrap_or_else(|| crate::model::config_dir().join("symbols"));
                    let _ = std::fs::create_dir_all(&dir);
                    let safe: String = d.letters.chars().filter(|c| c.is_alphanumeric()).collect();
                    let path = dir.join(format!("set symbol {} {}.png", if safe.is_empty() { "blank" } else { &safe }, SHAPES[d.shape].to_lowercase()));
                    let rgba = gfx::to_rgba(&img);
                    match image::save_buffer(&path, &rgba, 256, 256, image::ExtendedColorType::Rgba8) {
                        Ok(()) => {
                            let stored = app.project.import_art(&path);
                            let ids: Vec<String> = match d.to {
                                0 => app.current.clone().into_iter().collect(),
                                1 => app.selected.clone(),
                                _ => app.project.cards.iter().filter(|c| app.in_view(c)).map(|c| c.id.clone()).collect(),
                            };
                            for c in app.project.cards.iter_mut().filter(|c| ids.contains(&c.id)) {
                                c.set_symbol_path = stored.clone();
                            }
                            app.changed();
                            app.toast(format!("Set symbol used on {} card(s).", ids.len()));
                            close = true;
                        }
                        Err(e) => app.message("Set symbol", e.to_string()),
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    });
    open && !close
}

// ============================================================================= print picker
pub struct PrintsDlg {
    card_id: String,
    name: String,
    prints: Vec<Value>,
    status: String,
    list_rx: Option<std::sync::mpsc::Receiver<Result<Vec<Value>, String>>>,
    thumb_rx: Option<std::sync::mpsc::Receiver<(String, Vec<u8>)>>,
    thumbs: std::collections::HashMap<String, TextureHandle>,
    sel: Option<usize>,
    use_info: bool,
}

/// Every printing of the card, with its picture, to choose the art (or the real card picture).
pub fn open_prints(app: &mut App, card_id: &str) {
    let Some(i) = app.idx(card_id) else { return };
    let c = &app.project.cards[i];
    let name = if c.original_name.trim().is_empty() { c.name.trim().to_string() } else { c.original_name.trim().to_string() };
    if name.is_empty() {
        app.message("Choose a printing", "Type the real card name first.");
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let q = format!("!\"{name}\"");
    std::thread::spawn(move || {
        let mut all = vec![];
        let mut page = 1;
        loop {
            match crate::scryfall::search(&q, "en", "prints", page, "released", false) {
                Ok((mut v, more, _)) => {
                    all.append(&mut v);
                    if !more || page >= 4 {
                        break;
                    }
                    page += 1;
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            }
        }
        let _ = tx.send(Ok(all));
    });
    app.tools.prints = Some(PrintsDlg {
        card_id: card_id.to_string(),
        name,
        prints: vec![],
        status: "Looking up every printing…".into(),
        list_rx: Some(rx),
        thumb_rx: None,
        thumbs: Default::default(),
        sel: None,
        use_info: false,
    });
}

fn print_label(p: &Value) -> String {
    let year = p["released_at"].as_str().unwrap_or("").get(..4).unwrap_or("").to_string();
    format!("{} {} · {year}", p["set"].as_str().unwrap_or("").to_uppercase(), p["collector_number"].as_str().unwrap_or(""))
}

fn prints_ui(app: &mut App, ctx: &egui::Context, d: &mut PrintsDlg) -> bool {
    let mut open = true;
    let mut close = false;
    if let Some(rx) = &d.list_rx {
        match rx.try_recv() {
            Ok(Ok(v)) => {
                d.status = if v.is_empty() { "No printings found on Scryfall.".into() } else { format!("{} printing(s). Click one, then Use this printing (or double-click).", v.len()) };
                // fetch the small pictures one after another (Scryfall asks for calm request rates)
                let urls: Vec<(String, String)> = v.iter().map(|p| (p["id"].as_str().unwrap_or("").to_string(), crate::scryfall::art_url(p, "small", 0))).collect();
                let (tx, trx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    for (id, url) in urls {
                        if url.is_empty() {
                            continue;
                        }
                        if let Ok(b) = crate::scryfall::fetch_bytes(&url) {
                            if tx.send((id, b)).is_err() {
                                return;
                            }
                        }
                    }
                });
                d.thumb_rx = Some(trx);
                d.prints = v;
                d.list_rx = None;
            }
            Ok(Err(e)) => {
                d.status = e;
                d.list_rx = None;
            }
            Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
        }
    }
    if let Some(rx) = &d.thumb_rx {
        while let Ok((id, b)) = rx.try_recv() {
            if let Some(img) = gfx::decode(&b) {
                let ci = egui::ColorImage::from_rgba_premultiplied([img.width() as usize, img.height() as usize], img.data());
                d.thumbs.insert(id.clone(), ctx.load_texture(format!("pp{id}"), ci, egui::TextureOptions::LINEAR));
            }
        }
        if d.thumbs.len() < d.prints.len() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }
    let full = app.idx(&d.card_id).map(|i| app.project.cards[i].full_image).unwrap_or(false);
    let mut apply: Option<usize> = None;
    window(ctx, "Choose a printing").open(&mut open).default_size([760.0, 600.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.heading(&d.name);
            ui.label(RichText::new(&d.status).weak());
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(440.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                for (k, p) in d.prints.iter().enumerate() {
                    let id = p["id"].as_str().unwrap_or("");
                    let sel = d.sel == Some(k);
                    let fill = if sel { ui.visuals().selection.bg_fill } else { ui.visuals().extreme_bg_color };
                    let r = egui::Frame::new().fill(fill).corner_radius(8).inner_margin(egui::Margin::same(5)).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(112.0);
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(112.0, 156.0), Sense::hover());
                            match d.thumbs.get(id) {
                                Some(t) => {
                                    ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                                }
                                None => {
                                    ui.painter().rect_filled(rect, 6.0, ui.visuals().faint_bg_color);
                                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(16.0), ui.visuals().weak_text_color());
                                }
                            }
                            ui.add(egui::Label::new(RichText::new(print_label(p)).small()).truncate());
                            ui.add(egui::Label::new(RichText::new(p["set_name"].as_str().unwrap_or("")).small().weak()).truncate());
                        });
                    });
                    let resp = ui.interact(r.response.rect, egui::Id::new(("pp", k)), Sense::click());
                    if resp.clicked() {
                        d.sel = Some(k);
                    }
                    if resp.double_clicked() {
                        apply = Some(k);
                    }
                }
            });
        });
        ui.add_space(6.0);
        ui.checkbox(&mut d.use_info, "Also use this printing's set code, number, rarity and artist");
        ui.horizontal(|ui| {
            ui.label(RichText::new(if full { "Uses the whole card picture." } else { "Uses this printing's art for your frame." }).weak().small());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Use this printing", d.sel.is_some()) {
                    apply = d.sel;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    });
    if let Some(k) = apply {
        if let (Some(p), Some(i)) = (d.prints.get(k).cloned(), app.idx(&d.card_id)) {
            let c = &mut app.project.cards[i];
            c.scryfall_id = p["id"].as_str().unwrap_or("").to_string();
            if d.use_info {
                c.set_code = p["set"].as_str().unwrap_or("").to_uppercase();
                c.collector_number = p["collector_number"].as_str().unwrap_or("").to_string();
                c.artist = p["artist"].as_str().unwrap_or("").to_string();
                c.rarity = match p["rarity"].as_str().unwrap_or("") {
                    "common" => "C",
                    "uncommon" => "U",
                    "rare" => "R",
                    "mythic" => "M",
                    _ => "S",
                }
                .into();
            }
            app.changed();
            let id = d.card_id.clone();
            app.download_original_art(&id);
            close = true;
        }
    }
    open && !close
}

// ============================================================================= pack / unpack
/// Write the project and every picture it uses into one .zip file.
pub fn pack(project: &Project, out: &Path) -> Result<usize, String> {
    let mut p = project.clone();
    let mut files: Vec<(String, PathBuf)> = vec![];
    let mut add = |stored: &str, files: &mut Vec<(String, PathBuf)>| -> String {
        if stored.trim().is_empty() {
            return String::new();
        }
        let abs = project.resolve(stored);
        if !abs.exists() {
            return stored.to_string();
        }
        if let Some((name, _)) = files.iter().find(|(_, a)| *a == abs) {
            return name.clone();
        }
        let base = abs.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| "image.png".into());
        let mut name = format!("art/{base}");
        let mut k = 1;
        while files.iter().any(|(n, _)| *n == name) {
            name = format!("art/{k}_{base}");
            k += 1;
        }
        files.push((name.clone(), abs));
        name
    };
    for c in p.cards.iter_mut() {
        c.art_path = add(&c.art_path.clone(), &mut files);
        c.set_symbol_path = add(&c.set_symbol_path.clone(), &mut files);
    }
    p.settings.back_image = add(&p.settings.back_image.clone(), &mut files);
    let name = project.path.as_ref().and_then(|x| x.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(file);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file(format!("{name}.pfproj"), opt).map_err(|e| e.to_string())?;
    z.write_all(p.to_json().as_bytes()).map_err(|e| e.to_string())?;
    for (n, abs) in &files {
        let bytes = std::fs::read(abs).map_err(|e| format!("{}: {e}", abs.display()))?;
        z.start_file(n.as_str(), stored).map_err(|e| e.to_string())?;
        z.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(files.len())
}

/// Extract a packed project into `dest` and return the project file's path.
pub fn unpack(zip_path: &Path, dest: &Path) -> Result<PathBuf, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| format!("Not a zip file: {e}"))?;
    std::fs::create_dir_all(dest.join("art")).map_err(|e| e.to_string())?;
    let mut project = None;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().replace('\\', "/");
        // only "x.pfproj" at the top and "art/<file>"; nothing else, no ../ tricks
        let (dir, base) = match name.rsplit_once('/') {
            Some((d, b)) => (d.to_string(), b.to_string()),
            None => (String::new(), name.clone()),
        };
        if base.is_empty() || base.starts_with('.') || base.contains("..") {
            continue;
        }
        let target = if dir.is_empty() && base.ends_with(".pfproj") {
            dest.join(&base)
        } else if dir == "art" {
            dest.join("art").join(&base)
        } else {
            continue;
        };
        let mut data = vec![];
        f.read_to_end(&mut data).map_err(|e| e.to_string())?;
        std::fs::write(&target, data).map_err(|e| e.to_string())?;
        if base.ends_with(".pfproj") {
            project = Some(target);
        }
    }
    project.ok_or_else(|| "This zip has no ProxyForge project in it.".to_string())
}

pub fn pack_dialog(app: &mut App) {
    if app.project.cards.is_empty() {
        app.message("Pack project", "There are no cards to pack yet.");
        return;
    }
    let name = app.project.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "My proxies".into());
    let Some(out) = rfd::FileDialog::new().add_filter("Zip", &["zip"]).set_file_name(format!("{name}.zip")).save_file() else { return };
    let out = if out.extension().is_none() { out.with_extension("zip") } else { out };
    match pack(&app.project, &out) {
        Ok(n) => app.message("Pack project", format!("Saved the project and {n} picture(s) to\n{}\n\nOn another computer: File > Open packed project (.zip)…", out.display())),
        Err(e) => app.message("Pack project", format!("Couldn't pack the project:\n{e}")),
    }
}

pub fn unpack_dialog(app: &mut App) {
    let Some(zip_path) = rfd::FileDialog::new().add_filter("Packed ProxyForge project", &["zip"]).pick_file() else { return };
    let stem = zip_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
    let Some(parent) = rfd::FileDialog::new().set_title("Where should the project folder go?").pick_folder() else { return };
    let mut dest = parent.join(&stem);
    let mut k = 2;
    while dest.exists() {
        dest = parent.join(format!("{stem} {k}"));
        k += 1;
    }
    match unpack(&zip_path, &dest) {
        Ok(p) => app.open_project(&p),
        Err(e) => app.message("Open packed project", e),
    }
}

/// Used by the "Open" path when someone opens a .zip directly.
pub fn is_zip(p: &Path) -> bool {
    p.extension().map(|e| e.eq_ignore_ascii_case("zip")).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks() {
        let mut deck = vec![Card { name: "Yuuma".into(), original_name: "The Locust God".into(), mana_cost: "{4}{U}{R}".into(), commander: true, ..Default::default() }];
        deck.push(Card { original_name: "Rhystic Study".into(), mana_cost: "{2}{U}".into(), ..Default::default() });
        deck.push(Card { original_name: "Swords to Plowshares".into(), mana_cost: "{W}".into(), ..Default::default() });
        deck.push(Card { original_name: "Island".into(), type_line: "Basic Land — Island".into(), copies: 97, mana_cost: String::new(), color: "U".into(), ..Default::default() });
        let c = commander_checks(&deck);
        assert!(c[0].ok);
        assert!(c[1].ok, "{}", c[1].title);
        assert!(c[2].ok);
        assert!(!c[3].ok && c[3].detail[0].starts_with("Swords"));
        assert_eq!(c[4].detail, vec!["Rhystic Study".to_string()]);
    }
    #[test]
    fn mv() {
        assert_eq!(mana_value("{4}{U}{R}"), 6.0);
        assert_eq!(mana_value("{X}{G}"), 1.0);
        assert_eq!(mana_value("{2/W}{U/P}"), 3.0);
    }
    #[test]
    fn rename() {
        let cards = vec![Card { name: "The Locust God".into(), original_name: "The Locust God".into(), ..Default::default() }];
        let (f, m) = rename_matches(&cards, "Yuuma = The Locust God\nNobody = Nothing", &|_| true);
        assert_eq!(f, vec![(0, "Yuuma".to_string())]);
        assert_eq!(m.len(), 1);
        let (f, _) = rename_matches(&cards, "The Locust God = Yuuma", &|_| true);
        assert_eq!(f, vec![(0, "Yuuma".to_string())]);
    }
    #[test]
    fn decklist() {
        let mut a = Card { name: "Yuuma".into(), original_name: "The Locust God".into(), ..Default::default() };
        a.copies = 1;
        let t = Card { name: "Ogre".into(), original_name: "Ogre".into(), token: true, copies: 4, ..Default::default() };
        let txt = decklist_text(&[a.clone(), t], true, true);
        assert_eq!(txt, "1 The Locust God = Yuuma\n\nTokens:\n4 Ogre\n");
        assert_eq!(decklist_text(&[a], false, false), "1 The Locust God\n");
    }
    #[test]
    fn pack_roundtrip() {
        let dir = std::env::temp_dir().join(format!("pf_pack_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::write(dir.join("art/a.png"), b"fake").unwrap();
        let mut p = Project::default();
        p.path = Some(dir.join("deck.pfproj"));
        p.cards.push(Card { art_path: "art/a.png".into(), ..Default::default() });
        let z = dir.join("deck.zip");
        assert_eq!(pack(&p, &z).unwrap(), 1);
        let out = unpack(&z, &dir.join("out")).unwrap();
        let q = Project::load(&out).unwrap();
        assert_eq!(q.cards[0].art_path, "art/a.png");
        assert!(dir.join("out/art/a.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
