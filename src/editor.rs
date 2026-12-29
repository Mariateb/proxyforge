//! The editor tabs (Card / Art / Details) and the art drag/zoom on the preview.

use crate::app::App;
use crate::dialogs;
use crate::model::{self, Ability, Card, Crop};
use crate::render::{self, BASE_W};
use eframe::egui::{self, Color32, DragValue, RichText, TextEdit, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Card,
    Art,
    Details,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Mana,
    Rules,
    Flavor,
    Ability(usize),
}

impl Field {
    fn id(self) -> egui::Id {
        egui::Id::new(("pf_field", format!("{self:?}")))
    }
}

#[derive(Default)]
pub struct EditorState {
    pub scroll_to: Option<String>,
    pub last_field: Option<Field>,
    drag: Option<(egui::Pos2, Crop)>,
    dims: HashMap<PathBuf, Option<(u32, u32)>>,
}

impl EditorState {
    pub fn dims(&mut self, p: &Path) -> Option<(u32, u32)> {
        if let Some(d) = self.dims.get(p) {
            return *d;
        }
        let d = render::art_size(p);
        self.dims.insert(p.to_path_buf(), d);
        d
    }
    pub fn forget_dims(&mut self) {
        self.dims.clear();
    }
}

pub const SYMBOLS: [&str; 15] = ["W", "U", "B", "R", "G", "C", "X", "T", "Q", "1", "2", "3", "E", "W/U", "W/P"];

enum Action {
    LoadArt,
    PasteArt,
    DownloadArt,
    Crop,
    ResetCrop,
    RemoveArt,
    BulkArt,
    Flavor,
    ChooseSymbol,
    Symbol(String),
    /// Put this card (by id, "" = none) on the back of the current one.
    SetBack(String),
    NewBack,
    Goto(String),
    SavePreset,
    ApplyPreset(String),
    DeletePreset(String),
    SymbolMaker,
    Prints,
    HalfArt,
    RemoveHalfArt,
    SplitArt,
}

/// What the "Back side" section needs to know about the other cards.
pub struct BackInfo {
    /// (id, label) of every other card, for the back side list.
    others: Vec<(String, String)>,
    /// Cards that have this one on their back.
    fronts: Vec<(String, String)>,
    /// Saved preset names.
    presets: Vec<String>,
    /// How many cards a preset would be applied to.
    targets: usize,
    /// Words the project uses on purpose (spell check skips them).
    words: std::collections::HashSet<String>,
}

/// What you can do with several selected cards at once.
fn many_selected(app: &mut App, ui: &mut Ui) {
    let sel = app.selected_cards();
    let n = sel.len();
    let copies: i64 = sel.iter().filter(|c| !c.back_only).map(|c| c.copies.max(0)).sum();
    ui.add_space(8.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        section(ui, &format!("{n} cards selected"), |ui| {
            ui.label(RichText::new(format!("{copies} printed copies • Ctrl+click or Shift+click in the list to change the selection")).weak().small());
            ui.add_space(8.0);
            let bw = ((ui.available_width() - 12.0) / 3.0).floor();
            egui::Grid::new("manyb").num_columns(3).spacing([6.0, 6.0]).show(ui, |ui| {
                let b = |ui: &mut Ui, t: &str| ui.add(egui::Button::new(t).truncate().min_size(egui::vec2(bw, 30.0))).clicked();
                if b(ui, "✏ Edit many…") {
                    crate::dialogs::open_bulk_edit(app);
                }
                if b(ui, "✔ Mark done") {
                    app.toggle_done();
                }
                if b(ui, "🗑 Delete") {
                    app.delete_selected(false);
                }
                ui.end_row();
                if b(ui, "Paste style") {
                    app.paste_style();
                }
                if b(ui, "📋 Copy cards") {
                    crate::qol::copy_cards(app, ui.ctx());
                }
                if b(ui, "Two-sided tokens…") {
                    crate::dialogs::open_token_pairs(app);
                }
                ui.end_row();
                if b(ui, "+1 copy") {
                    app.add_copies(1);
                }
                if b(ui, "−1 copy") {
                    app.add_copies(-1);
                }
                if b(ui, "⛶ Big preview") {
                    crate::qol::open_viewer(app);
                }
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if !app.presets.is_empty() {
                    ui.menu_button("Apply a preset ⏷", |ui| {
                        let names: Vec<String> = app.presets.iter().map(|(n, _)| n.clone()).collect();
                        for p in names {
                            if ui.button(&p).clicked() {
                                crate::tools::apply_preset_to_selection(app, &p);
                                ui.close();
                            }
                        }
                    });
                }
                let cats = app.category_order();
                ui.menu_button("Move to category ⏷", |ui| {
                    let ids = app.selected.clone();
                    for k in &cats {
                        if ui.button(k).clicked() {
                            app.set_category(&ids, k);
                            ui.close();
                        }
                    }
                    if !cats.is_empty() {
                        ui.separator();
                    }
                    if ui.button("New category…").clicked() {
                        let name = app.new_category();
                        app.set_category(&ids, &name);
                        ui.close();
                    }
                    if ui.button("No category").clicked() {
                        app.set_category(&ids, "");
                        ui.close();
                    }
                });
                let decks = app.deck_names();
                if !decks.is_empty() {
                    ui.menu_button("Move to deck ⏷", |ui| {
                        for d in decks.iter().cloned().chain(std::iter::once(String::new())) {
                            if ui.button(if d.is_empty() { "No deck".to_string() } else { d.clone() }).clicked() {
                                let ids = app.selected.clone();
                                for c in app.project.cards.iter_mut().filter(|c| ids.contains(&c.id)) {
                                    c.deck = d.clone();
                                }
                                app.changed();
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
        section(ui, "In the selection", |ui| {
            for c in sel.iter().take(40) {
                ui.horizontal(|ui| {
                    if ui.link(&c.name).on_hover_text("Open only this card").clicked() {
                        let id = c.id.clone();
                        app.select(&id);
                    }
                    ui.label(RichText::new(format!("{} • ×{}", c.type_line, c.copies)).weak().small());
                });
            }
            if n > 40 {
                ui.label(RichText::new(format!("…and {} more", n - 40)).weak());
            }
        });
    });
}

/// Mana symbols as they'll print, under the mana cost box.
fn mana_preview(ui: &mut Ui, cost: &str) {
    static TEX: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, egui::TextureHandle>>> = std::sync::LazyLock::new(Default::default);
    let codes = crate::symbols::parse_cost(cost);
    if codes.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for code in codes {
            let t = {
                let mut m = TEX.lock().unwrap();
                m.entry(code.clone())
                    .or_insert_with(|| {
                        let img = crate::symbols::symbol(&code, 40, false);
                        let ci = egui::ColorImage::from_rgba_premultiplied([img.width() as usize, img.height() as usize], img.data());
                        ui.ctx().load_texture(format!("sym{code}"), ci, egui::TextureOptions::LINEAR)
                    })
                    .clone()
            };
            let sz = t.size_vec2();
            ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(18.0 * sz.x / sz.y, 18.0))).on_hover_text(format!("{{{code}}}"));
        }
        let mv = crate::tools::mana_value(cost);
        ui.label(RichText::new(format!("  mana value {mv}")).weak().small());
    });
}

/// Unknown {symbols} and likely typos, under a text box.
fn text_checks(ui: &mut Ui, text: &str, words: &std::collections::HashSet<String>) {
    let warn = if ui.visuals().dark_mode { Color32::from_rgb(240, 170, 70) } else { Color32::from_rgb(180, 90, 0) };
    let bad = crate::qol::unknown_symbols(text);
    if !bad.is_empty() {
        ui.label(RichText::new(format!("⚠ Unknown symbol: {} (Help > Text markup lists them)", bad.join(" "))).color(warn).small());
    }
    let t = crate::qol::typos(text, words);
    if !t.is_empty() {
        let shown: Vec<String> = t.iter().take(6).cloned().collect();
        ui.label(RichText::new(format!("Possible typo: {}{}", shown.join(", "), if t.len() > 6 { " …" } else { "" })).color(warn).small())
            .on_hover_text("Words that aren't in the dictionary. Names and capitalized words are skipped.");
    }
}

fn card_label(c: &Card) -> String {
    if c.original_name.trim().is_empty() || c.original_name == c.name { c.name.clone() } else { format!("{} ({})", c.name, c.original_name) }
}

pub const TRANSFORM_ICONS: [(&str, &str); 14] = [
    ("", "None"),
    ("sun", "Sun (transforming front)"),
    ("moon", "Moon (transformed back)"),
    ("modal_front", "Modal double-faced, front"),
    ("modal_back", "Modal double-faced, back"),
    ("triangle_front", "Triangle, front"),
    ("triangle_back", "Triangle, back"),
    ("moon2", "Crescent moon"),
    ("meld", "Meld"),
    ("lesson", "Lesson"),
    ("creature", "Creature"),
    ("planeswalker", "Planeswalker"),
    ("land", "Land"),
    ("enchantment", "Enchantment"),
];

pub fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    section_with(ui, title, |_| {}, add);
}

/// A card-style panel with a title and optional controls on the right of the title.
pub fn section_with(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui)) {
    let v = ui.visuals();
    let fill = if v.dark_mode { Color32::from_gray(36) } else { Color32::WHITE };
    let stroke = egui::Stroke::new(1.0, if v.dark_mode { Color32::from_gray(52) } else { Color32::from_gray(222) });
    egui::Frame::new().fill(fill).stroke(stroke).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong().size(15.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
        });
        ui.add_space(8.0);
        add(ui);
    });
    ui.add_space(8.0);
}

/// A small caption above a control (keeps rows compact and lined up).
fn field(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().weak());
        ui.add_space(1.0);
        add(ui);
    });
}

/// An on/off chip.
fn chip(ui: &mut Ui, on: &mut bool, label: &str, enabled: bool, tip: &str) {
    let sel = *on && enabled;
    let text = if sel { RichText::new(format!("✔ {label}")).strong() } else { RichText::new(label) };
    let r = ui.add_enabled(enabled, egui::Button::new(text).selected(sel).min_size(egui::vec2(0.0, 26.0)).corner_radius(13));
    let r = if enabled { r.on_hover_text(tip) } else { r.on_disabled_hover_text("Not available with this look") };
    if r.clicked() {
        *on = !*on;
    }
}

pub fn hint(ui: &mut Ui, t: &str) {
    ui.add(egui::Label::new(RichText::new(t).weak().small()).wrap());
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([14.0, 8.0]).min_col_width(120.0).show(ui, add);
}

fn line(ui: &mut Ui, s: &mut String) -> egui::Response {
    ui.add(TextEdit::singleline(s).margin(egui::Margin::symmetric(6, 4)).desired_width(ui.available_width().max(120.0)))
}

fn short(ui: &mut Ui, s: &mut String, w: f32) -> egui::Response {
    ui.add(TextEdit::singleline(s).margin(egui::Margin::symmetric(6, 4)).desired_width(w))
}

pub fn size_field(ui: &mut Ui, v: &mut f32, auto: f32) {
    ui.horizontal(|ui| {
        ui.add(
            DragValue::new(v)
                .range(0.0..=48.0)
                .speed(0.1)
                .custom_formatter(|n, _| if n <= 0.0 { "auto".into() } else { format!("{n:.1}") })
                .custom_parser(|s| {
                    let s = s.trim();
                    if s.is_empty() || s.eq_ignore_ascii_case("auto") { Some(0.0) } else { s.replace(',', ".").parse().ok() }
                }),
        );
        ui.label(RichText::new(format!("auto = {auto}")).weak().small());
    });
}

fn color_label(c: &str) -> String {
    if c.is_empty() {
        "(none)".into()
    } else if model::parse_hex(c).is_some() {
        format!("Custom {}", c.to_uppercase())
    } else {
        format!("{c} — {}", model::color_name(c))
    }
}

/// Frame color picker: the stock colors, or "Custom" with a color wheel.
fn color_choice(ui: &mut Ui, id: &str, v: &mut String, allow_none: bool) -> egui::Response {
    ui.horizontal(|ui| {
        let custom = model::parse_hex(v);
        egui::ComboBox::from_id_salt(id).width(140.0).selected_text(color_label(v)).show_ui(ui, |ui| {
            if allow_none {
                ui.selectable_value(v, String::new(), "(none)");
            }
            for col in model::COLORS {
                ui.selectable_value(v, col.to_string(), color_label(col));
            }
            if ui.selectable_label(custom.is_some(), "Custom color…").clicked() && custom.is_none() {
                *v = "#7A4FB5".into();
            }
        });
        if let Some(mut rgb) = model::parse_hex(v) {
            if ui.color_edit_button_srgb(&mut rgb).on_hover_text("Pick any color for the frame").changed() {
                *v = model::to_hex(rgb);
            }
            let mut hex = v.clone();
            if ui.add(TextEdit::singleline(&mut hex).desired_width(62.0).char_limit(7).font(egui::TextStyle::Monospace)).changed() {
                let h = if hex.starts_with('#') { hex.clone() } else { format!("#{hex}") };
                if model::parse_hex(&h).is_some() {
                    *v = h.to_uppercase();
                }
            }
        }
    })
    .response
}

fn rarity_label(r: &str) -> String {
    model::RARITIES.iter().find(|x| x.0 == r).map(|(k, v)| if k.is_empty() { "(none)".to_string() } else { format!("{k} — {v}") }).unwrap_or_else(|| r.to_string())
}

fn track(st: &mut EditorState, r: &egui::Response, f: Field) {
    if r.has_focus() || r.gained_focus() {
        st.last_field = Some(f);
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(i) = app.current_idx() else {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new("Select a card in the list, or add one with New card / Search Scryfall / Import decklist.").weak());
        });
        return;
    };
    if app.selected.len() > 1 {
        many_selected(app, ui);
        return;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (t, label) in [(Tab::Card, "✏  Card"), (Tab::Art, "🖼  Art"), (Tab::Details, "⚙  Details")] {
            let sel = app.tab == t;
            let txt = RichText::new(label).size(14.5);
            if ui.add(egui::Button::new(if sel { txt.strong() } else { txt }).selected(sel).min_size(egui::vec2(96.0, 30.0)).corner_radius(8)).clicked() {
                app.tab = t;
                crate::app::save_pref("tab", serde_json::json!(match t {
                    Tab::Card => "card",
                    Tab::Art => "art",
                    Tab::Details => "details",
                }));
            }
        }
        if app.project.cards[i].done {
            ui.label(RichText::new("✔ marked as done").color(if app.dark { Color32::from_rgb(110, 220, 140) } else { Color32::from_rgb(21, 128, 61) }));
        }
    });
    ui.separator();
    let mut c = app.project.cards[i].clone();
    let mut actions: Vec<Action> = vec![];
    let mut default_symbol = app.project.settings.default_set_symbol;
    let art_exists = app.art_exists(&c);
    let art_info = art_info(app, &c, art_exists);
    let tab = app.tab;
    let backs = BackInfo {
        others: app.project.cards.iter().filter(|x| x.id != c.id).map(|x| (x.id.clone(), card_label(x))).collect(),
        fronts: app.project.cards.iter().filter(|x| x.back == c.id && x.id != c.id).map(|x| (x.id.clone(), card_label(x))).collect(),
        presets: app.presets.iter().map(|(n, _)| n.clone()).collect(),
        targets: app.selected.len().max(1),
        words: crate::qol::project_words(&app.project.cards),
    };
    let st = &mut app.editor;
    egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("editor", tab as u8)).show(ui, |ui| {
        ui.add_space(4.0);
        match tab {
            Tab::Card => card_tab(ui, st, &mut c, &mut actions, &backs),
            Tab::Art => art_tab(ui, &mut c, &mut actions, art_exists, &art_info),
            Tab::Details => details_tab(ui, &mut c, &mut actions, &mut default_symbol),
        }
    });
    if default_symbol != app.project.settings.default_set_symbol {
        app.project.settings.default_set_symbol = default_symbol;
        app.changed();
    }
    if c != app.project.cards[i] {
        app.project.cards[i] = c;
        app.changed();
    }
    let id = app.project.cards[i].id.clone();
    for a in actions {
        run(app, ui.ctx(), &id, a);
    }
}

fn symbol_bar(ui: &mut Ui, actions: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 3.0);
        ui.spacing_mut().button_padding = egui::vec2(3.0, 2.0);
        ui.label(RichText::new("Insert").weak().small());
        for s in SYMBOLS {
            let b = egui::Button::new(RichText::new(s).monospace().size(12.0)).min_size(egui::vec2(24.0, 22.0));
            if ui.add(b).on_hover_text(format!("Insert {{{s}}} where the cursor is")).clicked() {
                actions.push(Action::Symbol(s.to_string()));
            }
        }
    });
}

fn label_row(ui: &mut Ui, label: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
}

fn card_tab(ui: &mut Ui, st: &mut EditorState, c: &mut Card, actions: &mut Vec<Action>, backs: &BackInfo) {
    if c.full_image {
        section(ui, "Whole card picture", |ui| {
            ui.label("This card prints its picture as it is, with no frame or text drawn by ProxyForge.");
            ui.horizontal(|ui| {
                if ui.button("Use a custom frame instead").clicked() {
                    c.full_image = false;
                }
                ui.label(RichText::new("Picture options are in the Art tab.").weak().small());
            });
        });
        section(ui, "Card", |ui| {
            field(ui, "Name (for the list and your decklist)", |ui| {
                line(ui, &mut c.name);
            });
            ui.add_space(6.0);
            field(ui, "Real card name", |ui| {
                line(ui, &mut c.original_name);
            });
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui(egui::vec2((ui.available_width() - 150.0).max(120.0), 50.0), |ui| {
                    field(ui, "Mana cost (for deck stats)", |ui| {
                        let r = ui.add(TextEdit::singleline(&mut c.mana_cost).margin(egui::Margin::symmetric(6, 4)).id(Field::Mana.id()).desired_width(ui.available_width()));
                        track(st, &r, Field::Mana);
                    });
                });
            });
            ui.add_space(6.0);
            field(ui, "Type line (for filters and stats)", |ui| {
                line(ui, &mut c.type_line);
            });
        });
        back_side(ui, c, actions, backs);
        return;
    }
    section(ui, "Card", |ui| {
        field(ui, "Proxy name", |ui| {
            line(ui, &mut c.name);
        });
        ui.add_space(6.0);
        field(ui, "Real card name", |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 124.0).max(120.0);
                short(ui, &mut c.original_name, w);
                if ui.small_button("Swap").on_hover_text("Swap the proxy name and the real card name").clicked() {
                    std::mem::swap(&mut c.name, &mut c.original_name);
                }
                ui.checkbox(&mut c.show_original_name, "print it").on_hover_text("Print the real name in a banner under the title");
            });
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            let w = ui.available_width();
            ui.allocate_ui(egui::vec2(w - 150.0, 80.0), |ui| {
                field(ui, "Mana cost", |ui| {
                    let r = ui.add(TextEdit::singleline(&mut c.mana_cost).margin(egui::Margin::symmetric(6, 4)).id(Field::Mana.id()).desired_width(ui.available_width()).hint_text("{2}{U}{R}"));
                    track(st, &r, Field::Mana);
                    mana_preview(ui, &c.mana_cost);
                    let bad = crate::qol::unknown_symbols(&c.mana_cost);
                    if !bad.is_empty() {
                        ui.label(RichText::new(format!("⚠ Unknown symbol: {}", bad.join(" "))).color(Color32::from_rgb(220, 140, 40)).small());
                    }
                });
            });
            ui.add_space(8.0);
            if c.is_planeswalker() || c.frame == "battle" {
                field(ui, if c.frame == "battle" { "Defense" } else { "Loyalty" }, |ui| {
                    short(ui, &mut c.loyalty, 50.0);
                });
            } else {
                field(ui, "Power / toughness", |ui| {
                    ui.horizontal(|ui| {
                        short(ui, &mut c.power, 40.0);
                        ui.label("/");
                        short(ui, &mut c.toughness, 40.0);
                    });
                });
            }
        });
        ui.add_space(6.0);
        field(ui, "Type line", |ui| {
            line(ui, &mut c.type_line);
        });
    });
    let sup = render::support(c);
    section_with(
        ui,
        "Frame",
        |ui| {
            ui.menu_button("Presets ⏷", |ui| {
                if ui.button("💾 Save this card's style as a preset…").clicked() {
                    actions.push(Action::SavePreset);
                    ui.close();
                }
                if !backs.presets.is_empty() {
                    ui.separator();
                    ui.label(RichText::new(format!("Apply to {} card(s):", backs.targets)).weak().small());
                    for n in &backs.presets {
                        ui.horizontal(|ui| {
                            if ui.button(n).clicked() {
                                actions.push(Action::ApplyPreset(n.clone()));
                                ui.close();
                            }
                            if ui.small_button("🗑").on_hover_text("Delete this preset").clicked() {
                                actions.push(Action::DeletePreset(n.clone()));
                            }
                        });
                    }
                }
            })
            .response
            .on_hover_text("Save a card's look, options, colors and text sizes, and apply it to other cards");
        },
        |ui| {
            // look: one row of segmented buttons
            // look: one row of equal buttons that always fits the panel
            let looks = [("normal", "Normal"), ("planeswalker", "Planeswalker"), ("saga", "Saga"), ("dungeon", "Dungeon")];
            let other = OTHER_LOOKS.iter().find(|(k, _)| *k == c.frame);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // widths follow the label lengths, so "Planeswalker" gets the room it needs
                let more = "Other looks ##".len() as f32 + 5.0;
                let total = ui.available_width() - 4.0 * looks.len() as f32 - 1.0;
                let weight: f32 = looks.iter().map(|(_, t)| t.len() as f32 + 5.0).sum::<f32>() + more;
                for (v, t) in looks {
                    let w = (total * (t.len() as f32 + 5.0) / weight).floor();
                    if ui.add_sized([w, 28.0], egui::Button::new(t).truncate().selected(c.frame == v)).on_hover_text(t).clicked() {
                        c.frame = v.into();
                    }
                }
                let w = (total * more / weight).floor();
                let label = other.map(|(_, n)| format!("{n} \u{23f7}")).unwrap_or_else(|| "Other looks \u{23f7}".into());
                let r = ui.add_sized([w, 28.0], egui::Button::new(label).truncate().selected(other.is_some())).on_hover_text("Monarch, Class, Case, Adventure, Omen, Battle, Split, Room, Aftermath");
                egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClick).show(|ui| {
                    ui.set_min_width(200.0);
                    for (k, n) in OTHER_LOOKS {
                        if ui.selectable_label(c.frame == *k, *n).clicked() {
                            c.frame = k.to_string();
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(sup.color, |ui| {
                    field(ui, "Color", |ui| {
                        color_choice(ui, "color", &mut c.color, false);
                    });
                })
                .response
                .on_disabled_hover_text("The Monarch look has its own gold frame");
                ui.add_space(10.0);
                ui.add_enabled_ui(sup.color, |ui| {
                    field(ui, "Second color", |ui| {
                        color_choice(ui, "color2", &mut c.color2, true).on_hover_text("For split two-color frames (hybrid cards, dual lands). Leave on (none) for one color.");
                    });
                });
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(sup.skin, |ui| {
                    field(ui, "Frame art", |ui| {
                        let cur = render::SKINS.iter().find(|(k, _)| *k == c.skin).map(|(_, n)| *n).unwrap_or("Standard");
                        egui::ComboBox::from_id_salt("skin").width(150.0).selected_text(cur).show_ui(ui, |ui| {
                            for (k, n) in render::SKINS {
                                ui.selectable_value(&mut c.skin, k.to_string(), n);
                            }
                        });
                    });
                })
                .response
                .on_disabled_hover_text("Showcase frames are for the Normal and Saga looks (not tokens)");
                ui.add_space(10.0);
                ui.add_enabled_ui(sup.icon, |ui| {
                    field(ui, "Transform icon", |ui| {
                        let cur = TRANSFORM_ICONS.iter().find(|(k, _)| *k == c.transform_icon).map(|(_, n)| *n).unwrap_or("None");
                        egui::ComboBox::from_id_salt("ticon").width(200.0).selected_text(cur).show_ui(ui, |ui| {
                            for (k, n) in TRANSFORM_ICONS {
                                ui.selectable_value(&mut c.transform_icon, k.to_string(), n);
                            }
                        });
                    });
                })
                .response
                .on_disabled_hover_text("Not available with this look");
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Options").small().weak());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                chip(ui, &mut c.token, "Token", true, "Token frame with a rounded art window and a centered name (on other looks: centered name)");
                chip(ui, &mut c.borderless, "Borderless", true, "The art fills the whole card");
                chip(ui, &mut c.legendary, "Legendary crown", sup.crown, "The legendary crown over the title");
                chip(ui, &mut c.land, "Land texture", sup.land, "The land version of the frame");
                chip(ui, &mut c.inverted, "Back-face colors", sup.inverted, "Darker frame with white text, like the back of transforming cards");
                chip(ui, &mut c.big_symbol, "Big mana symbol", sup.big_symbol, "A large mana symbol in the text box, like basic lands");
            });
            if c.borderless {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("See-through text box");
                    let mut pct = (c.text_see_through * 100.0).round();
                    if ui.add(egui::Slider::new(&mut pct, 0.0..=70.0).suffix(" %").step_by(5.0)).on_hover_text("Lets the art show through the rules text box. Keep it low on busy art so the text stays readable.").changed() {
                        c.text_see_through = pct / 100.0;
                    }
                });
            }
        },
    );
    back_side(ui, c, actions, backs);
    card_text(ui, st, c, actions, &backs.words);
    if model::two_part(&c.frame) {
        second_half(ui, c, actions);
    }
}

/// Looks reached through the "Other looks" menu.
pub const OTHER_LOOKS: &[(&str, &str)] = &[
    ("designation", "Monarch"),
    ("class", "Class"),
    ("case", "Case"),
    ("adventure", "Adventure"),
    ("omen", "Omen"),
    ("battle", "Battle"),
    ("split", "Split"),
    ("room", "Room"),
    ("aftermath", "Aftermath"),
];

fn second_half(ui: &mut Ui, c: &mut Card, actions: &mut Vec<Action>) {
    let title = match c.frame.as_str() {
        "adventure" => "Adventure spell",
        "omen" => "Omen spell",
        "room" => "Second door",
        "aftermath" => "Aftermath half",
        _ => "Second half",
    };
    let frame = c.frame.clone();
    let has_art = !c.art_path.is_empty();
    section(ui, title, |ui| {
        let h = &mut c.half;
        egui::Grid::new("half").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add(TextEdit::singleline(&mut h.name).desired_width(220.0));
            ui.end_row();
            ui.label("Mana cost");
            ui.add(TextEdit::singleline(&mut h.cost).desired_width(120.0).hint_text("{1}{R}"));
            ui.end_row();
            ui.label("Type");
            let hint_t = match frame.as_str() {
                "adventure" => "Instant \u{2014} Adventure",
                "omen" => "Sorcery \u{2014} Omen",
                "room" => "Enchantment \u{2014} Room",
                _ => "Same as the main half",
            };
            ui.add(TextEdit::singleline(&mut h.type_line).desired_width(220.0).hint_text(hint_t));
            ui.end_row();
            ui.label("Color");
            color_choice(ui, "halfcol", &mut h.color, true).on_hover_text("(none) uses the card's color");
            ui.end_row();
            if matches!(frame.as_str(), "split" | "room" | "aftermath") {
                ui.label("Art");
                ui.horizontal(|ui| {
                    let name = if h.art_path.is_empty() { "Same as the main half".to_string() } else { std::path::Path::new(&h.art_path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default() };
                    ui.label(RichText::new(name).weak());
                    if ui.small_button("Choose…").clicked() {
                        actions.push(Action::HalfArt);
                    }
                    if !h.art_path.is_empty() && ui.small_button("Remove").clicked() {
                        actions.push(Action::RemoveHalfArt);
                    }
                    if h.art_path.is_empty() && has_art && ui.small_button("Split the main art").on_hover_text("For a picture that holds both halves' art (like Scryfall's art for Rooms and split cards): cut it in two, one art per half.").clicked() {
                        actions.push(Action::SplitArt);
                    }
                });
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Rules text").strong());
        ui.add(TextEdit::multiline(&mut h.rules).desired_rows(4).desired_width(ui.available_width()));
    });
}

fn back_side(ui: &mut Ui, c: &mut Card, actions: &mut Vec<Action>, backs: &BackInfo) {
    section(ui, "Back side", |ui| {
        for (fid, label) in &backs.fronts {
            ui.horizontal(|ui| {
                ui.label(format!("↻ This is the back of {label}"));
                if ui.small_button("Go to front").clicked() {
                    actions.push(Action::Goto(fid.clone()));
                }
                ui.checkbox(&mut c.back_only, "only print as a back").on_hover_text("Untick to also print this card on its own");
            });
        }
        let cur = backs.others.iter().find(|(id, _)| *id == c.back).map(|(_, l)| l.clone());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("backof").width((ui.available_width() - 130.0).clamp(160.0, 320.0)).selected_text(cur.clone().unwrap_or_else(|| "Nothing on the back".into())).show_ui(ui, |ui| {
                if ui.selectable_label(cur.is_none(), "Nothing on the back").clicked() {
                    actions.push(Action::SetBack(String::new()));
                }
                for (id, label) in &backs.others {
                    if ui.selectable_label(*id == c.back, label).clicked() {
                        actions.push(Action::SetBack(id.clone()));
                    }
                }
            });
            if cur.is_some() {
                if ui.button("Go to back").clicked() {
                    actions.push(Action::Goto(c.back.clone()));
                }
            } else if ui.button("➕ New back face").on_hover_text("Make a new card for the back of this one").clicked() {
                actions.push(Action::NewBack);
            }
        });
        hint(ui, "Double-faced cards and two-sided tokens: the back face prints right behind this card (print double-sided).");
    });
}

fn card_text(ui: &mut Ui, st: &mut EditorState, c: &mut Card, actions: &mut Vec<Action>, words: &std::collections::HashSet<String>) {
    if c.is_planeswalker() {
        section(ui, "Abilities", |ui| {
            symbol_bar(ui, actions);
            ui.add_space(6.0);
            let mut rows: Vec<Ability> = c.abilities.clone();
            rows.resize(4, Ability::default());
            egui::Grid::new("pw").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
                ui.label(RichText::new("Cost").weak().small());
                ui.label(RichText::new("Text (leave the cost empty for a static ability)").weak().small());
                ui.end_row();
                for (k, ab) in rows.iter_mut().enumerate() {
                    ui.add(TextEdit::singleline(&mut ab.cost).margin(egui::Margin::symmetric(6, 4)).desired_width(46.0).hint_text("+1"));
                    ui.vertical(|ui| {
                        let r = ui.add(TextEdit::multiline(&mut ab.text).id(Field::Ability(k).id()).desired_rows(3).desired_width(ui.available_width()));
                        track(st, &r, Field::Ability(k));
                        text_checks(ui, &ab.text, words);
                    });
                    ui.end_row();
                }
            });
            let keep: Vec<Ability> = rows.into_iter().filter(|a| !a.cost.trim().is_empty() || !a.text.trim().is_empty()).collect();
            if keep != c.abilities {
                c.abilities = keep;
            }
        });
    } else {
        section(ui, "Text", |ui| {
            symbol_bar(ui, actions);
            ui.add_space(6.0);
            ui.label(RichText::new(match c.frame.as_str() {
                "saga" => "Chapters",
                "dungeon" => "Rooms",
                "class" => "Levels",
                "adventure" | "omen" | "split" | "room" | "aftermath" => "Rules text (main half)",
                _ => "Rules text",
            }).strong());
            match c.frame.as_str() {
                "saga" => hint(ui, "One chapter per line: \u{201c}I \u{2014} text\u{201d}, \u{201c}II, III \u{2014} text\u{201d}. A line in (parentheses) before the chapters is the reminder text; leave it out to get the standard one."),
                "dungeon" => hint(ui, "One room per line: \u{201c}Room name \u{2014} effect (Leads to: Next room, Other room)\u{201d}. Without \u{201c}Leads to\u{201d}, an empty line starts the next floor and rooms connect to the ones below them."),
                "class" => hint(ui, "Level 1 text first. Start each next level with a line like \u{201c}{1}{G}: Level 2\u{201d}, then that level's text."),
                "case" => hint(ui, "The case's ability first, then \u{201c}To solve \u{2014} condition\u{201d} and \u{201c}Solved \u{2014} ability\u{201d}."),
                "battle" => hint(ui, "Put the defense in the Defense field. Use the Back side section for the card it turns into."),
                _ => {}
            }
            let r = ui.add(TextEdit::multiline(&mut c.rules_text).id(Field::Rules.id()).desired_rows(7).desired_width(ui.available_width()));
            track(st, &r, Field::Rules);
            text_checks(ui, &c.rules_text, words);
            if c.frame != "saga" && c.frame != "dungeon" {
                ui.add_space(6.0);
                label_row(ui, "Flavor text", |ui| {
                    if ui.small_button("Quote helper…").on_hover_text("Format a quote and check that it fits").clicked() {
                        actions.push(Action::Flavor);
                    }
                });
                let r = ui.add(TextEdit::multiline(&mut c.flavor_text).id(Field::Flavor.id()).desired_rows(3).desired_width(ui.available_width()));
                track(st, &r, Field::Flavor);
                text_checks(ui, &c.flavor_text, words);
            }
        });
    }
    hint(ui, "~ = the card's name • {T} tap • {2}{W} mana • <i>italic</i> • (reminder text) is italic automatically. Help > Text markup has the full list.");
}

fn art_info(app: &mut App, c: &Card, exists: bool) -> String {
    if c.art_path.is_empty() {
        return "No image — a placeholder is shown.".into();
    }
    if !exists {
        return format!("Image not found: {}", c.art_path);
    }
    let p = app.project.resolve(&c.art_path);
    let Some((w, h)) = app.editor.dims(&p) else {
        return "Unreadable image".into();
    };
    let (_, _, bw, bh) = render::art_box(c);
    let crop = c.crop.unwrap_or_else(|| render::card_default_crop(c, w as f32, h as f32, bw, bh));
    let eff = w as f32 * crop.w;
    let dpi = eff / (bw / BASE_W * 63.0 / 25.4);
    let warn = if dpi < 200.0 { "  ⚠ low resolution for print" } else { "" };
    format!("{w} × {h} px • ~{dpi:.0} dpi in the art box{warn}")
}

fn art_tab(ui: &mut Ui, c: &mut Card, actions: &mut Vec<Action>, exists: bool, info: &str) {
    section(ui, "What the picture is", |ui| {
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.full_image, false, "Art for the frame").on_hover_text("ProxyForge draws the frame, name and text around it");
            ui.radio_value(&mut c.full_image, true, "A whole card").on_hover_text("A real card scan or a ready-made proxy: printed as it is");
        });
        if c.full_image {
            ui.checkbox(&mut c.image_bleed, "The picture has a print bleed edge (MPCFill and print-shop files)").on_hover_text("Trims the 1/8\" extra border so the card prints at the right size");
            hint(ui, "Real card pictures come from \"Download original art\" below, or from Search Scryfall / Import decklist with \"Real card picture\" chosen.");
        }
    });
    section(ui, "Image", |ui| {
        let bw = ((ui.available_width() - 12.0) / 3.0).floor();
        egui::Grid::new("artbtns").num_columns(3).spacing([6.0, 6.0]).show(ui, |ui| {
            let b = |ui: &mut Ui, t: &str, tip: &str| ui.add(egui::Button::new(t).truncate().min_size(egui::vec2(bw, 28.0))).on_hover_text(tip).clicked();
            if b(ui, "Load image…", "Pick an image file") {
                actions.push(Action::LoadArt);
            }
            if b(ui, "Paste", "Paste an image you copied") {
                actions.push(Action::PasteArt);
            }
            if b(ui, if c.full_image { "Download card" } else { "Download art" }, if c.full_image { "The official card picture, from Scryfall" } else { "The real card's art, from Scryfall" }) {
                actions.push(Action::DownloadArt);
            }
            ui.end_row();
            if b(ui, "Crop…", "Choose which part of the image is shown") {
                actions.push(Action::Crop);
            }
            if b(ui, "Reset crop", "Back to the automatic crop") {
                actions.push(Action::ResetCrop);
            }
            if b(ui, "Remove", "Remove the image from this card") {
                actions.push(Action::RemoveArt);
            }
            ui.end_row();
            if b(ui, "🖼 Printings…", "See every printing of the real card and pick its art") {
                actions.push(Action::Prints);
            }
            ui.end_row();
        });
        ui.add_space(6.0);
        grid(ui, "artinfo", |ui| {
            ui.label("File");
            let name = Path::new(&c.art_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "No image yet".into());
            ui.label(if exists || c.art_path.is_empty() { RichText::new(name) } else { RichText::new(name).color(Color32::from_rgb(220, 80, 60)) });
            ui.end_row();
            ui.label("Size");
            ui.label(RichText::new(info).weak());
            ui.end_row();
            ui.label("Artist");
            ui.add(TextEdit::singleline(&mut c.artist).margin(egui::Margin::symmetric(6, 4)).desired_width(ui.available_width() - 4.0));
            ui.end_row();
        });
    });
    section_with(
        ui,
        "Adjust the art",
        |_| {},
        |ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 230.0).clamp(120.0, 320.0);
            grid(ui, "adj", |ui| {
                for (label, v) in [("Brightness", &mut c.art_brightness), ("Contrast", &mut c.art_contrast), ("Saturation", &mut c.art_saturation)] {
                    ui.label(label);
                    let mut pct = *v * 100.0;
                    if ui.add(egui::Slider::new(&mut pct, -100.0..=100.0).step_by(1.0).suffix(" %")).changed() {
                        *v = pct / 100.0;
                    }
                    ui.end_row();
                }
            });
            if c.art_brightness != 0.0 || c.art_contrast != 0.0 || c.art_saturation != 0.0 {
                if ui.small_button("Reset adjustments").clicked() {
                    c.art_brightness = 0.0;
                    c.art_contrast = 0.0;
                    c.art_saturation = 0.0;
                }
            }
            hint(ui, "Darken busy art so borderless text stays readable, or brighten dark scans. The original image file isn't changed.");
        },
    );
    section(ui, "Many cards", |ui| {
        if ui.button("Import a folder of art…").clicked() {
            actions.push(Action::BulkArt);
        }
        hint(ui, "Name each image after its card (“Patchouli.png”, “Sol Ring.jpg”) and they're matched and cropped automatically.");
    });
    hint(ui, "Tips: drag and scroll on the preview to position the art. Use images at least 1000 px wide (1500 px for borderless cards) so prints stay sharp.");
}

fn details_tab(ui: &mut Ui, c: &mut Card, actions: &mut Vec<Action>, default_symbol: &mut bool) {
    section(ui, "Bottom info", |ui| {
        grid(ui, "info", |ui| {
            ui.label("Set code");
            short(ui, &mut c.set_code, 90.0);
            ui.end_row();
            ui.label("Collector number");
            short(ui, &mut c.collector_number, 110.0);
            ui.end_row();
            ui.label("Rarity");
            egui::ComboBox::from_id_salt("rarity").width(150.0).selected_text(rarity_label(&c.rarity)).show_ui(ui, |ui| {
                for (k, _) in model::RARITIES {
                    ui.selectable_value(&mut c.rarity, k.to_string(), rarity_label(k));
                }
            });
            ui.end_row();
            ui.label("Language");
            short(ui, &mut c.language, 60.0);
            ui.end_row();
            ui.label("Bottom-right text");
            line(ui, &mut c.copyright);
            ui.end_row();
            ui.label("Set symbol");
            ui.horizontal(|ui| {
                let name = Path::new(&c.set_symbol_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "None".into());
                ui.label(name);
                if ui.button("Choose…").clicked() {
                    actions.push(Action::ChooseSymbol);
                }
                if ui.button("Clear").clicked() {
                    c.set_symbol_path.clear();
                }
            });
            ui.end_row();
            ui.label("");
            ui.checkbox(default_symbol, "Generic symbol when there's no image");
            ui.end_row();
            ui.label("");
            if ui.button("✏ Make a set symbol…").on_hover_text("Draw a simple set symbol (shape, letters, rarity color)").clicked() {
                actions.push(Action::SymbolMaker);
            }
            ui.end_row();
        });
        hint(ui, "To change these on many cards at once, use Edit many… (Ctrl+E).");
    });
    section(ui, "Printing and text size", |ui| {
        grid(ui, "style", |ui| {
            ui.label("Copies to print");
            ui.add(DragValue::new(&mut c.copies).range(0..=99));
            ui.end_row();
            ui.label("Title size");
            size_field(ui, &mut c.name_size, 16.0);
            ui.end_row();
            ui.label("Type line size");
            size_field(ui, &mut c.type_size, 13.0);
            ui.end_row();
            ui.label("Rules text size");
            size_field(ui, &mut c.text_size, 14.0);
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Quick sizes").small().weak());
            for (label, v) in [("Auto", 0.0f32), ("Small", 0.85), ("Large", 1.15)] {
                if ui.small_button(label).on_hover_text("Set title, type line and rules text sizes together").clicked() {
                    if v == 0.0 {
                        c.name_size = 0.0;
                        c.type_size = 0.0;
                        c.text_size = 0.0;
                    } else {
                        c.name_size = (16.0 * v * 10.0f32).round() / 10.0;
                        c.type_size = (13.0 * v * 10.0f32).round() / 10.0;
                        c.text_size = (14.0 * v * 10.0f32).round() / 10.0;
                    }
                }
            }
        });
        ui.checkbox(&mut c.auto_italic_reminder, "Italicize reminder text in parentheses");
        ui.checkbox(&mut c.center_text, "Center rules text");
    });
    section(ui, "Text colors", |ui| {
        grid(ui, "tcol", |ui| {
            for (label, v) in [("Name", &mut c.name_color), ("Rules text", &mut c.text_color)] {
                ui.label(label);
                ui.horizontal(|ui| {
                    let mut on = !v.is_empty();
                    let cap = if on { "" } else { "automatic" };
                    if ui.checkbox(&mut on, cap).changed() {
                        *v = if on { "#1A1A1A".into() } else { String::new() };
                    }
                    if let Some(mut rgb) = model::parse_hex(v) {
                        if ui.color_edit_button_srgb(&mut rgb).changed() {
                            *v = model::to_hex(rgb);
                        }
                        let mut hex = v.clone();
                        if ui.add(TextEdit::singleline(&mut hex).desired_width(62.0).char_limit(7).font(egui::TextStyle::Monospace)).changed() {
                            let h = if hex.starts_with('#') { hex.clone() } else { format!("#{hex}") };
                            if model::parse_hex(&h).is_some() {
                                *v = h.to_uppercase();
                            }
                        }
                        for (n, hx) in [("Black", "#000000"), ("White", "#FFFFFF"), ("Gold", "#F2D777")] {
                            if ui.small_button(n).clicked() {
                                *v = hx.into();
                            }
                        }
                    }
                });
                ui.end_row();
            }
        });
        hint(ui, "Automatic follows the frame (black, or white on dark frames). Presets save these colors too.");
    });
    section(ui, "Notes (not printed)", |ui| {
        ui.add(TextEdit::multiline(&mut c.notes).desired_rows(4).desired_width(ui.available_width()));
    });
}

// ---- actions ------------------------------------------------------------------------------
pub fn load_art_dialog(app: &mut App, id: &str) {
    let Some(p) = rfd::FileDialog::new().set_title("Choose art").add_filter("Images", &crate::util::IMAGE_EXT).pick_file() else {
        return;
    };
    set_art_and_crop(app, id, &p);
}

fn set_art_and_crop(app: &mut App, id: &str, p: &Path) {
    app.set_art(id, p);
    if app.current.as_deref() == Some(id) {
        app.editor.forget_dims();
        dialogs::open_crop_for(app, id);
    }
}

fn paste_art(app: &mut App, id: &str) {
    let mut cb = match arboard::Clipboard::new() {
        Ok(c) => c,
        Err(e) => {
            app.message("Paste", format!("Can't read the clipboard: {e}"));
            return;
        }
    };
    // a copied file?
    if let Ok(files) = cb.get().file_list() {
        if let Some(f) = files.into_iter().find(|f| f.exists()) {
            set_art_and_crop(app, id, &f);
            return;
        }
    }
    let Ok(img) = cb.get_image() else {
        app.message("Paste", "The clipboard doesn't contain an image.");
        return;
    };
    let folder = app.art_folder();
    let _ = std::fs::create_dir_all(&folder);
    let name = app.idx(id).map(|i| app.project.cards[i].name.clone()).unwrap_or_default();
    let base: String = name.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect();
    let base = if base.trim().is_empty() { "pasted".to_string() } else { base.trim().to_string() };
    let mut p = folder.join(format!("{base}.png"));
    let mut k = 1;
    while p.exists() {
        p = folder.join(format!("{base}_{k}.png"));
        k += 1;
    }
    let (w, h) = (img.width as u32, img.height as u32);
    match image::RgbaImage::from_raw(w, h, img.bytes.into_owned()) {
        Some(buf) => match buf.save(&p) {
            Ok(()) => set_art_and_crop(app, id, &p),
            Err(e) => app.message("Paste", e.to_string()),
        },
        None => app.message("Paste", "Unsupported clipboard image."),
    }
}

fn insert_symbol(app: &mut App, ctx: &egui::Context, id: &str, sym: &str) {
    let Some(i) = app.idx(id) else { return };
    let field = app.editor.last_field.unwrap_or(Field::Rules);
    let field = match field {
        Field::Rules | Field::Flavor if app.project.cards[i].is_planeswalker() => Field::Ability(0),
        Field::Ability(_) if !app.project.cards[i].is_planeswalker() => Field::Rules,
        f => f,
    };
    let token = format!("{{{sym}}}");
    let c = &mut app.project.cards[i];
    if let Field::Ability(k) = field {
        while c.abilities.len() <= k {
            c.abilities.push(Ability::default());
        }
    }
    let s: &mut String = match field {
        Field::Mana => &mut c.mana_cost,
        Field::Rules => &mut c.rules_text,
        Field::Flavor => &mut c.flavor_text,
        Field::Ability(k) => &mut c.abilities[k].text,
    };
    let fid = field.id();
    let mut state = TextEdit::load_state(ctx, fid).unwrap_or_default();
    let n = s.chars().count();
    let at = state.cursor.char_range().map(|r| r.primary.index.min(n)).unwrap_or(n);
    let byte = s.char_indices().nth(at).map(|(b, _)| b).unwrap_or(s.len());
    s.insert_str(byte, &token);
    let new = egui::text::CCursor::new(at + token.chars().count());
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(new)));
    state.store(ctx, fid);
    ctx.memory_mut(|m| m.request_focus(fid));
    app.editor.last_field = Some(field);
    app.changed();
}

fn run(app: &mut App, ctx: &egui::Context, id: &str, a: Action) {
    match a {
        Action::LoadArt => load_art_dialog(app, id),
        Action::HalfArt => {
            if let Some(p) = rfd::FileDialog::new().set_title("Choose art for the second half").add_filter("Images", &crate::util::IMAGE_EXT).pick_file() {
                let stored = app.project.import_art(&p);
                if let Some(i) = app.idx(id) {
                    app.project.cards[i].half.art_path = stored;
                    app.changed();
                }
            }
        }
        Action::SplitArt => app.split_art(id),
        Action::RemoveHalfArt => {
            if let Some(i) = app.idx(id) {
                app.project.cards[i].half.art_path.clear();
                app.changed();
            }
        }
        Action::PasteArt => paste_art(app, id),
        Action::DownloadArt => app.download_original_art(id),
        Action::Crop => dialogs::open_crop_for(app, id),
        Action::ResetCrop => {
            if let Some(i) = app.idx(id) {
                app.project.cards[i].crop = None;
                app.changed();
            }
        }
        Action::RemoveArt => {
            if let Some(i) = app.idx(id) {
                app.project.cards[i].art_path.clear();
                app.project.cards[i].crop = None;
                app.changed();
            }
        }
        Action::BulkArt => dialogs::open_bulk_art(app),
        Action::Flavor => dialogs::open_flavor(app),
        Action::ChooseSymbol => {
            if let Some(p) = rfd::FileDialog::new().set_title("Set symbol image").add_filter("Images", &["png", "jpg", "jpeg", "webp", "svg"]).pick_file() {
                let stored = app.project.import_art(&p);
                if let Some(i) = app.idx(id) {
                    app.project.cards[i].set_symbol_path = stored;
                    app.changed();
                }
            }
        }
        Action::Symbol(s) => insert_symbol(app, ctx, id, &s),
        Action::SetBack(b) => set_back(app, id, &b),
        Action::NewBack => {
            let Some(i) = app.idx(id) else { return };
            let front = &app.project.cards[i];
            let mut back = front.clone_new();
            back.name = format!("{} (back)", front.name);
            back.original_name.clear();
            back.copies = 1;
            back.back.clear();
            back.back_only = true;
            back.done = false;
            back.art_path.clear();
            back.crop = None;
            back.mana_cost.clear();
            if front.transform_icon == "sun" {
                back.transform_icon = "moon".into();
                if render::support(&back).inverted {
                    back.inverted = true;
                }
            } else if front.transform_icon == "modal_front" {
                back.transform_icon = "modal_back".into();
            }
            let bid = back.id.clone();
            app.project.cards.insert(i + 1, back);
            app.project.cards[i].back = bid.clone();
            app.changed();
            app.select(&bid);
        }
        Action::SavePreset => app.tools.preset_name = Some(String::new()),
        Action::ApplyPreset(n) => crate::tools::apply_preset_to_selection(app, &n),
        Action::DeletePreset(n) => crate::tools::delete_preset(app, &n),
        Action::SymbolMaker => crate::tools::open_symbol(app),
        Action::Prints => crate::tools::open_prints(app, id),
        Action::Goto(g) => {
            if app.idx(&g).is_some() {
                app.select(&g);
                app.editor.scroll_to = Some(g);
            }
        }
    }
}

/// Link `back` (card id, or "" for none) as the back side of card `id`.
pub fn set_back(app: &mut App, id: &str, back: &str) {
    let Some(i) = app.idx(id) else { return };
    let old = std::mem::take(&mut app.project.cards[i].back);
    if !back.is_empty() && back != id {
        app.project.cards[i].back = back.to_string();
        if let Some(j) = app.idx(back) {
            app.project.cards[j].back_only = true;
        }
    }
    // a card no longer used as anyone's back prints on its own again
    if !old.is_empty() && old != back && !app.project.cards.iter().any(|c| c.back == old) {
        if let Some(j) = app.idx(&old) {
            app.project.cards[j].back_only = false;
        }
    }
    app.changed();
}

// ---- drag / zoom the art on the preview ------------------------------------------------------
pub fn preview_interaction(app: &mut App, ui: &mut Ui, i: usize, rect: egui::Rect, resp: &egui::Response) {
    let c = &app.project.cards[i];
    if model::sideways(&c.frame) {
        // the art sits rotated on these; the crop dialog still works
        return;
    }
    let k = rect.width() / BASE_W;
    let (l, t, w, h) = render::art_box(c);
    let art = egui::Rect::from_min_size(rect.min + egui::vec2(l * k, t * k), egui::vec2(w * k, h * k));
    let id = c.id.clone();
    let has_art = !c.art_path.is_empty();
    let path = app.project.resolve(&c.art_path);
    let dims = if has_art { app.editor.dims(&path) } else { None };
    let crop = dims.map(|(iw, ih)| c.crop.unwrap_or_else(|| render::card_default_crop(c, iw as f32, ih as f32, w, h)));
    let pos = resp.interact_pointer_pos().or(resp.hover_pos());
    let over = pos.map(|p| art.contains(p)).unwrap_or(false);

    if over && resp.hovered() {
        ui.ctx().set_cursor_icon(if !has_art {
            egui::CursorIcon::PointingHand
        } else if app.editor.drag.is_some() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        });
    }
    if resp.drag_started() && over {
        if let (Some(p), Some(c0)) = (pos, crop) {
            app.editor.drag = Some((p, c0));
        }
    }
    if resp.dragged() {
        if let (Some((start, c0)), Some(p)) = (app.editor.drag, resp.interact_pointer_pos()) {
            let nx = c0.x - (p.x - start.x) / art.width() * c0.w;
            let ny = c0.y - (p.y - start.y) / art.height() * c0.h;
            let nc = Crop { x: nx.clamp(0.0, (1.0 - c0.w).max(0.0)), y: ny.clamp(0.0, (1.0 - c0.h).max(0.0)), w: c0.w, h: c0.h };
            if app.project.cards[i].crop != Some(nc) {
                app.project.cards[i].crop = Some(nc);
                app.changed();
            }
        }
    }
    if resp.drag_stopped() {
        app.editor.drag = None;
    }
    if resp.clicked() && over && !has_art {
        load_art_dialog(app, &id);
        return;
    }
    if resp.double_clicked() && over && has_art {
        dialogs::open_crop_for(app, &id);
        return;
    }
    // zoom around the pointer
    if resp.hovered() && over {
        let dy = ui.input(|inp| inp.raw_scroll_delta.y);
        if dy != 0.0 {
            if let (Some(p), Some(c0)) = (pos, crop) {
                let f = if dy > 0.0 { 0.92 } else { 1.08 };
                let fx = (p.x - art.left()) / art.width();
                let fy = (p.y - art.top()) / art.height();
                let (px, py) = (c0.x + fx * c0.w, c0.y + fy * c0.h);
                let (mut nw, mut nh) = (c0.w * f, c0.h * f);
                if nw > 1.0 || nh > 1.0 {
                    let kk = (1.0 / nw).min(1.0 / nh);
                    nw *= kk;
                    nh *= kk;
                }
                let nx = (px - fx * nw).clamp(0.0, (1.0 - nw).max(0.0));
                let ny = (py - fy * nh).clamp(0.0, (1.0 - nh).max(0.0));
                app.project.cards[i].crop = Some(Crop { x: nx, y: ny, w: nw, h: nh });
                app.changed();
            }
        }
    }
}
