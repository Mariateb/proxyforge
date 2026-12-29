//! Dialog windows: crop, Scryfall search, decklist import, export, print preview,
//! bulk art, bulk edit, flavor helper, plus the confirmation pop-ups.

use crate::app::{AfterConfirm, App, Confirm, Job, JobResult, SMALL_TEXT};
use crate::editor::{hint, section};
use crate::model::{self, Card, Crop, Project};
use crate::render::{self, Corners};
use crate::{export, gfx, scryfall, util};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, atomic::AtomicUsize};

impl Dialogs {
    pub fn any_open(&self) -> bool {
        self.crop.is_some() || self.search.is_some() || self.decklist.is_some() || self.export.is_some() || self.pages.is_some() || self.bulk_art.is_some() || self.bulk_edit.is_some() || self.flavor.is_some() || self.tokens.is_some()
    }
}

pub fn set_decklist_text(d: &mut DeckDlg, t: String) {
    d.text = t;
}

#[derive(Default)]
pub struct Dialogs {
    pub crop: Option<CropDlg>,
    pub search: Option<SearchDlg>,
    pub decklist: Option<DeckDlg>,
    pub export: Option<ExportDlg>,
    pub pages: Option<PagesDlg>,
    pub bulk_art: Option<BulkArtDlg>,
    pub bulk_edit: Option<BulkEditDlg>,
    pub flavor: Option<FlavorDlg>,
    pub tokens: Option<TokenPairDlg>,
}

fn texture(ctx: &egui::Context, name: &str, img: &gfx::Img) -> TextureHandle {
    let ci = egui::ColorImage::from_rgba_premultiplied([img.width() as usize, img.height() as usize], img.data());
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

/// The main action of a window: filled with the accent color.
pub fn primary(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let accent = ui.visuals().hyperlink_color;
    ui.add_enabled(enabled, egui::Button::new(RichText::new(label).strong().color(Color32::WHITE)).fill(accent).min_size(Vec2::new(96.0, 30.0))).clicked()
}

fn window<'a>(ctx: &egui::Context, title: &'a str) -> egui::Window<'a> {
    egui::Window::new(title).collapsible(false).pivot(Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
}

fn spawn(app: &mut App, label: &str, total: usize, f: impl FnOnce(Arc<AtomicUsize>) -> JobResult + Send + 'static) {
    let (tx, rx) = channel();
    let done = Arc::new(AtomicUsize::new(0));
    let d2 = done.clone();
    std::thread::spawn(move || {
        let r = f(d2);
        let _ = tx.send(r);
    });
    app.jobs.push(Job { label: label.into(), done, total, rx });
}

pub fn open_path(p: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

// ============================================================================= crop
pub struct CropDlg {
    card_id: String,
    tex: TextureHandle,
    dw: f32,
    dh: f32,
    aspect: f32,
    r: [f32; 4],
    drag: Option<(Option<usize>, Pos2, [f32; 4])>,
}

const PAD: f32 = 12.0;
const HANDLE: f32 = 10.0;

impl CropDlg {
    fn clamp(&mut self) {
        let [x0, y0, x1, _] = self.r;
        let a = self.aspect;
        let mut w = x1 - x0;
        let mut h = w / a;
        if w > self.dw {
            w = self.dw;
            h = w / a;
        }
        if h > self.dh {
            h = self.dh;
            w = h * a;
        }
        w = w.max(12.0);
        h = h.max(12.0 / a);
        let x0 = x0.min(self.dw - w).max(0.0);
        let y0 = y0.min(self.dh - h).max(0.0);
        self.r = [x0, y0, x0 + w, y0 + h];
    }
    fn zoom(&mut self, f: f32) {
        let [x0, y0, x1, y1] = self.r;
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let w = (x1 - x0) * f;
        let h = w / self.aspect;
        self.r = [cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0];
        self.clamp();
    }
    fn crop(&self) -> Crop {
        let [x0, y0, x1, y1] = self.r;
        Crop { x: x0 / self.dw, y: y0 / self.dh, w: (x1 - x0) / self.dw, h: (y1 - y0) / self.dh }
    }
}

pub fn open_crop(app: &mut App, _ctx: &egui::Context) {
    if let Some(id) = app.current.clone() {
        open_crop_for(app, &id);
    }
}

pub fn open_crop_for(app: &mut App, id: &str) {
    let Some(i) = app.idx(id) else { return };
    let c = app.project.cards[i].clone();
    if c.frame == "dungeon" {
        app.toast("Dungeons don't have art.");
        return;
    }
    if c.art_path.is_empty() {
        crate::editor::load_art_dialog(app, id);
        return;
    }
    let Some(img) = render::load_art(&app.project.resolve(&c.art_path), Some(1600)) else {
        app.message("Crop", format!("Can't open the image:\n{}", c.art_path));
        return;
    };
    let Some(ctx) = app.ctx.clone() else { return };
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let k = (1000.0 / iw).min(680.0 / ih);
    let (dw, dh) = ((iw * k).max(1.0), (ih * k).max(1.0));
    let (_, _, bw, bh) = render::art_box(&c);
    let cr = c.crop.map(|cr| render::fit_crop(cr, iw, ih, bw, bh)).unwrap_or_else(|| render::card_default_crop(&c, iw, ih, bw, bh));
    let mut d = CropDlg {
        card_id: id.into(),
        tex: texture(&ctx, "crop", &img),
        dw,
        dh,
        // the box aspect in display pixels
        aspect: bw / bh,
        r: [cr.x * dw, cr.y * dh, (cr.x + cr.w) * dw, (cr.y + cr.h) * dh],
        drag: None,
    };
    d.clamp();
    app.dialogs.crop = Some(d);
}

fn crop_ui(app: &mut App, ctx: &egui::Context, d: &mut CropDlg) -> bool {
    let mut open = true;
    let mut close = false;
    window(ctx, "Crop art").open(&mut open).resizable(false).show(ctx, |ui| {
        let size = Vec2::new(d.dw + 2.0 * PAD, d.dh + 2.0 * PAD);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6.0, Color32::from_rgb(30, 31, 34));
        let o = rect.min + Vec2::splat(PAD);
        p.image(d.tex.id(), Rect::from_min_size(o, Vec2::new(d.dw, d.dh)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        let [x0, y0, x1, y1] = d.r;
        let (a, b) = (o + Vec2::new(x0, y0), o + Vec2::new(x1, y1));
        let shade = Color32::from_black_alpha(140);
        p.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.max.x, a.y)), 0.0, shade);
        p.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, b.y), rect.max), 0.0, shade);
        p.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, a.y), Pos2::new(a.x, b.y)), 0.0, shade);
        p.rect_filled(Rect::from_min_max(Pos2::new(b.x, a.y), Pos2::new(rect.max.x, b.y)), 0.0, shade);
        let gold = Color32::from_rgb(255, 213, 74);
        p.rect_stroke(Rect::from_min_max(a, b), 0.0, Stroke::new(2.0, gold), egui::StrokeKind::Middle);
        let thin = Stroke::new(1.0, gold.linear_multiply(0.55));
        for t in [1.0 / 3.0, 2.0 / 3.0] {
            let x = a.x + (b.x - a.x) * t;
            let y = a.y + (b.y - a.y) * t;
            p.line_segment([Pos2::new(x, a.y), Pos2::new(x, b.y)], thin);
            p.line_segment([Pos2::new(a.x, y), Pos2::new(b.x, y)], thin);
        }
        let corners = [a, Pos2::new(b.x, a.y), Pos2::new(a.x, b.y), b];
        for c in corners {
            p.rect(Rect::from_center_size(c, Vec2::splat(HANDLE)), 1.0, gold, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Middle);
        }
        // interaction
        if let Some(pos) = resp.hover_pos() {
            let near = corners.iter().position(|c| (c.x - pos.x).abs() <= HANDLE && (c.y - pos.y).abs() <= HANDLE);
            ctx.set_cursor_icon(match near {
                Some(0) | Some(3) => egui::CursorIcon::ResizeNwSe,
                Some(_) => egui::CursorIcon::ResizeNeSw,
                None => egui::CursorIcon::Move,
            });
            let dy = ui.input(|i| i.raw_scroll_delta.y);
            if dy != 0.0 {
                d.zoom(if dy > 0.0 { 0.92 } else { 1.08 });
            }
        }
        if resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let near = corners.iter().position(|c| (c.x - pos.x).abs() <= HANDLE && (c.y - pos.y).abs() <= HANDLE);
                d.drag = Some((near, pos, d.r));
            }
        }
        if resp.dragged() {
            if let (Some((corner, start, r0)), Some(pos)) = (d.drag, resp.interact_pointer_pos()) {
                match corner {
                    None => {
                        let (dx, dy) = (pos.x - start.x, pos.y - start.y);
                        d.r = [r0[0] + dx, r0[1] + dy, r0[2] + dx, r0[3] + dy];
                    }
                    Some(k) => {
                        let west = k == 0 || k == 2;
                        let north = k == 0 || k == 1;
                        let ax = if west { r0[2] } else { r0[0] };
                        let ay = if north { r0[3] } else { r0[1] };
                        let x = pos.x - o.x;
                        let w = (x - ax).abs().max(12.0);
                        let h = w / d.aspect;
                        let x0 = if west { ax - w } else { ax };
                        let y0 = if north { ay - h } else { ay };
                        d.r = [x0, y0, x0 + w, y0 + h];
                    }
                }
                d.clamp();
            }
        }
        if resp.drag_stopped() {
            d.drag = None;
        }
        ui.add_space(4.0);
        ui.label(RichText::new("Drag to move • drag a corner to resize • scroll to zoom").weak());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.set_width(size.x);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = primary(ui, "OK", true);
                if ok || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(i) = app.idx(&d.card_id) {
                        app.project.cards[i].crop = Some(d.crop());
                        app.changed();
                    }
                    close = true;
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                if ui.button("Fit height").clicked() {
                    let h = d.dh;
                    let w = h * d.aspect;
                    let cx = (d.r[0] + d.r[2]) / 2.0;
                    d.r = [cx - w / 2.0, 0.0, cx + w / 2.0, h];
                    d.clamp();
                }
                if ui.button("Fit width").clicked() {
                    let w = d.dw;
                    let h = w / d.aspect;
                    let cy = (d.r[1] + d.r[3]) / 2.0;
                    d.r = [0.0, cy - h / 2.0, w, cy + h / 2.0];
                    d.clamp();
                }
                if ui.button("Center").clicked() {
                    let (w, h) = (d.r[2] - d.r[0], d.r[3] - d.r[1]);
                    d.r = [(d.dw - w) / 2.0, (d.dh - h) / 2.0, (d.dw + w) / 2.0, (d.dh + h) / 2.0];
                    d.clamp();
                }
            });
        });
    });
    open && !close
}

// ============================================================================= search
pub struct SearchDlg {
    q: String,
    lang: usize,
    all_prints: bool,
    dl_art: bool,
    /// Add the real card picture instead of a custom proxy.
    real: bool,
    results: Vec<Value>,
    page: u32,
    more: bool,
    status: String,
    sel: Option<usize>,
    thumbs: HashMap<String, TextureHandle>,
    pending: HashSet<String>,
    focus: bool,
}

pub fn open_search(app: &mut App) {
    if app.dialogs.search.is_none() {
        app.dialogs.search = Some(SearchDlg {
            q: String::new(),
            lang: 0,
            all_prints: false,
            dl_art: true,
            real: false,
            results: vec![],
            page: 1,
            more: false,
            status: "Type a card name or a Scryfall query.".into(),
            sel: None,
            thumbs: HashMap::new(),
            pending: HashSet::new(),
            focus: true,
        });
    }
}

fn run_search(app: &mut App, d: &mut SearchDlg, append: bool) {
    let q = d.q.trim().to_string();
    if q.is_empty() {
        return;
    }
    if !append {
        d.page = 1;
        d.results.clear();
        d.sel = None;
    }
    let lang = scryfall::LANGS[d.lang].1.to_string();
    let unique = if d.all_prints { "prints" } else { "cards" };
    let page = d.page;
    d.status = "Searching…".into();
    spawn(app, "", 0, move |_| JobResult::Search(scryfall::search(&q, &lang, unique, page, "", false), append));
}

pub fn search_result(app: &mut App, r: Result<(Vec<Value>, bool, u64), String>, _append: bool) {
    let Some(d) = app.dialogs.search.as_mut() else { return };
    match r {
        Ok((data, more, total)) => {
            let first = d.results.is_empty();
            d.results.extend(data);
            d.more = more;
            d.status = if total > 0 { format!("{total} result(s){}", if more { " — more available" } else { "" }) } else { "No cards found.".into() };
            if first && !d.results.is_empty() {
                d.sel = Some(0);
            }
        }
        Err(e) => d.status = e,
    }
}

pub fn thumb_result(app: &mut App, ctx: &egui::Context, id: String, r: Result<Vec<u8>, String>) {
    let Some(d) = app.dialogs.search.as_mut() else { return };
    d.pending.remove(&id);
    if let Some(img) = r.ok().and_then(|b| gfx::decode(&b)) {
        let img = if img.height() > 520 { gfx::resize(&img, img.width() * 520 / img.height(), 520) } else { img };
        d.thumbs.insert(id.clone(), texture(ctx, &id, &img));
    }
}

fn import_selected(app: &mut App, d: &mut SearchDlg, replace: bool) {
    let Some(c) = d.sel.and_then(|i| d.results.get(i)).cloned() else { return };
    d.status = "Importing…".into();
    let dl = d.dl_art || d.real;
    spawn(app, "Importing from Scryfall…", 0, move |_| {
        let en = scryfall::english(&c);
        JobResult::FillCard(Ok((c, Some(en))), replace, dl)
    });
}

pub fn fill_result(app: &mut App, r: Result<(Value, Option<Value>), String>, replace: bool, art: bool) {
    let (cj, en) = match r {
        Ok(v) => v,
        Err(e) => {
            if let Some(d) = app.dialogs.search.as_mut() {
                d.status = e;
            }
            return;
        }
    };
    let en_ref = en.as_ref();
    let shown = cj["printed_name"].as_str().or(cj["name"].as_str()).unwrap_or("").to_string();
    if let Some(d) = app.dialogs.search.as_mut() {
        d.status = format!("Imported {shown}");
    }
    let real = app.dialogs.search.as_ref().is_some_and(|d| d.real);
    let mut new = scryfall::to_card(&cj, en_ref, true, 0);
    new.full_image = real;
    if !replace && scryfall::faces(en_ref.unwrap_or(&cj)).len() > 1 {
        let mut front = app.defaults(new, true);
        let mut back = app.defaults(scryfall::to_card(&cj, en_ref, true, 1), true);
        back.full_image = real;
        front.back = back.id.clone();
        back.back_only = true;
        let (fid, bid) = (front.id.clone(), back.id.clone());
        app.add_card(front);
        let pos = app.idx(&fid).map(|i| i + 1).unwrap_or(app.project.cards.len());
        app.project.cards.insert(pos, back);
        app.changed();
        if art {
            app.download_original_art(&fid);
            app.download_original_art(&bid);
        }
        app.check_text_sizes();
        return;
    }
    let mut new = app.defaults(new, true);
    let id;
    match (replace, app.current_idx()) {
        (true, Some(i)) => {
            let keep = app.project.cards[i].clone();
            new.id = keep.id.clone();
            if !keep.name.is_empty() && keep.name != "New Card" {
                new.name = keep.name.clone();
            }
            if !keep.art_path.is_empty() && !real {
                new.art_path = keep.art_path.clone();
                new.crop = keep.crop;
            }
            new.copies = keep.copies;
            id = new.id.clone();
            app.project.cards[i] = new.clone();
            app.select(&id);
            app.changed();
        }
        _ => {
            id = new.id.clone();
            app.add_card(new.clone());
        }
    }
    if art && new.art_path.is_empty() {
        app.download_original_art(&id);
    }
    app.check_text_sizes();
}

fn search_ui(app: &mut App, ctx: &egui::Context, d: &mut SearchDlg) -> bool {
    let mut open = true;
    let can_replace = app.current.is_some();
    window(ctx, "Search cards on Scryfall").open(&mut open).resizable(false).show(ctx, |ui| {
        let mut go = false;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut d.q).desired_width(600.0).margin(egui::Margin::symmetric(8, 6)).hint_text("🔍  Card name or Scryfall query"));
            if d.focus {
                r.request_focus();
                d.focus = false;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = true;
            }
            egui::ComboBox::from_id_salt("slang").width(140.0).selected_text(scryfall::LANGS[d.lang].0).show_ui(ui, |ui| {
                for (k, (n, _)) in scryfall::LANGS.iter().enumerate() {
                    ui.selectable_value(&mut d.lang, k, *n);
                }
            });
            if primary(ui, "Search", !d.q.trim().is_empty()) {
                go = true;
            }
        });
        hint(ui, "Scryfall syntax works too:  t:angel c:w  \u{2022}  o:\"draw a card\" cmc<=3  \u{2022}  set:frc  \u{2022}  !\"Sol Ring\"");
        ui.add_space(8.0);
        let mut add_new = false;
        let mut fill = false;
        let mut more = false;
        let h = 470.0;
        ui.horizontal_top(|ui| {
            // ---- results
            let v = ui.visuals().clone();
            egui::Frame::new().fill(v.extreme_bg_color).corner_radius(10).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(540.0);
                ui.set_height(h);
                if d.results.is_empty() {
                    ui.centered_and_justified(|ui| {
                        let msg = if d.status.starts_with("No cards") {
                            "No cards found. Try another spelling or a shorter name.".to_string()
                        } else if d.status.starts_with("Type a card") {
                            "Results appear here.".to_string()
                        } else {
                            d.status.clone()
                        };
                        ui.label(RichText::new(msg).weak());
                    });
                    return;
                }
                egui::ScrollArea::vertical().id_salt("sres").auto_shrink([false, false]).max_height(h - 40.0).show(ui, |ui| {
                    egui::Grid::new("sgrid").num_columns(3).striped(true).spacing([12.0, 6.0]).min_col_width(40.0).show(ui, |ui| {
                        ui.label(RichText::new("Name").small().weak());
                        ui.label(RichText::new("Set").small().weak());
                        ui.label(RichText::new("Type").small().weak());
                        ui.end_row();
                        for (k, c) in d.results.iter().enumerate() {
                            let name = c["printed_name"].as_str().or(c["name"].as_str()).unwrap_or("");
                            let r = ui.add_sized([230.0, 22.0], egui::Button::selectable(d.sel == Some(k), name).truncate());
                            if r.clicked() {
                                d.sel = Some(k);
                            }
                            if r.double_clicked() {
                                d.sel = Some(k);
                                add_new = true;
                            }
                            ui.label(RichText::new(c["set"].as_str().unwrap_or("").to_uppercase()).weak());
                            ui.add(egui::Label::new(RichText::new(c["printed_type_line"].as_str().or(c["type_line"].as_str()).unwrap_or("")).weak()).truncate());
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&d.status).weak().small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(d.more, egui::Button::new("More results")).clicked() {
                            more = true;
                        }
                    });
                });
            });
            ui.add_space(12.0);
            // ---- picture and actions
            ui.vertical(|ui| {
                ui.set_width(300.0);
                let sel = d.sel.and_then(|i| d.results.get(i)).cloned();
                let (tw, th) = (286.0, 400.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(300.0, th), Sense::hover());
                let card_rect = Rect::from_center_size(rect.center(), Vec2::new(tw, th));
                match &sel {
                    Some(c) => {
                        let id = c["id"].as_str().unwrap_or("").to_string();
                        match d.thumbs.get(&id) {
                            Some(t) => {
                                ui.painter().image(t.id(), card_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            }
                            None => {
                                ui.painter().rect_filled(card_rect, 14.0, v.extreme_bg_color);
                                ui.painter().text(card_rect.center(), Align2::CENTER_CENTER, "Loading picture…", egui::FontId::proportional(13.0), v.weak_text_color());
                                let url = scryfall::art_url(c, "normal", 0);
                                if !url.is_empty() && d.pending.insert(id.clone()) {
                                    spawn(app, "", 0, move |_| JobResult::Thumb(id, scryfall::fetch_bytes(&url)));
                                }
                            }
                        }
                    }
                    None => {
                        ui.painter().rect_filled(card_rect, 14.0, v.extreme_bg_color);
                        ui.painter().text(card_rect.center(), Align2::CENTER_CENTER, "Pick a result to see the card", egui::FontId::proportional(13.0), v.weak_text_color());
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut d.real, false, "🎨 Make a proxy").on_hover_text("Your own frame, name and art");
                    ui.selectable_value(&mut d.real, true, "🃏 Real card picture").on_hover_text("The official card image, printed as it is");
                });
                if !d.real {
                    ui.checkbox(&mut d.dl_art, "Start from the original art");
                }
                if ui.checkbox(&mut d.all_prints, "Show every printing").on_hover_text("To choose a particular art or edition").changed() {
                    go = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if primary(ui, "Add as new card", sel.is_some()) {
                        add_new = true;
                    }
                    if ui.add_enabled(sel.is_some() && can_replace, egui::Button::new("Fill current card").min_size(Vec2::new(0.0, 30.0))).on_hover_text("Keeps the proxy name, art and copies you already set").clicked() {
                        fill = true;
                    }
                });
            });
        });
        if go {
            run_search(app, d, false);
        }
        if more && d.more {
            d.page += 1;
            run_search(app, d, true);
        }
        if add_new {
            import_selected(app, d, false);
        }
        if fill {
            import_selected(app, d, true);
        }
    });
    open
}

// ============================================================================= decklist
pub struct DeckDlg {
    text: String,
    lang: usize,
    dl: bool,
    real: bool,
    /// put the cards in this deck of the project ("" = the deck shown now)
    deck: String,
    /// where the list came from, shown as the window's subtitle
    source: String,
    /// section titles of the list become categories of the card list
    cats: bool,
    /// deck link (Archidekt, Moxfield…) and its download
    link: String,
    link_job: Option<std::sync::mpsc::Receiver<Result<(String, String), String>>>,
    link_err: String,
}

fn start_link(d: &mut DeckDlg) {
    let url = d.link.trim().to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(crate::decklinks::fetch(&url));
    });
    d.link_job = Some(rx);
    d.link_err.clear();
}

pub fn open_decklist(app: &mut App) {
    if app.dialogs.decklist.is_none() {
        app.dialogs.decklist = Some(DeckDlg { text: String::new(), lang: 0, dl: true, real: false, deck: String::new(), source: String::new(), cats: true, link: String::new(), link_job: None, link_err: String::new() });
    }
}

/// Open the decklist window already filled in (used by the precon browser).
pub fn open_decklist_with(app: &mut App, text: String, deck: String, source: String) {
    app.dialogs.decklist = Some(DeckDlg { text, lang: 0, dl: true, real: false, deck, source, cats: true, link: String::new(), link_job: None, link_err: String::new() });
}

/// Import a list right away (no window), e.g. the common tokens picked in their window.
pub fn import_list_now(app: &mut App, text: &str, cats: bool) {
    start_decklist(app, text, "en", true, false, "", cats);
}

fn start_decklist(app: &mut App, text: &str, lang: &str, dl: bool, real: bool, deck: &str, cats: bool) -> bool {
    let entries = scryfall::parse_decklist(text);
    let tokens = scryfall::parse_tokens(text);
    if entries.is_empty() && tokens.is_empty() {
        app.message("Import", "No cards found in the list.");
        return false;
    }
    let folder = app.art_folder();
    let lang = lang.to_string();
    let deck = deck.trim().to_string();
    let total = entries.len() + tokens.len();
    let cats = cats;
    spawn(app, &format!("Importing {total} cards from Scryfall…"), total, move |done| {
        let (found, mut missing) = if entries.is_empty() {
            (vec![], vec![])
        } else {
            match scryfall::collection(&entries) {
                Ok(v) => v,
                Err(e) => return JobResult::Exported(Err(e)),
            }
        };
        let mut todo: Vec<(i64, Value, String, usize, bool, String)> = found.into_iter().map(|(k, sc)| (entries[k].qty, sc, entries[k].proxy.clone(), entries[k].line, entries[k].commander, entries[k].category.clone())).collect();
        let mut made: Vec<(usize, Card)> = vec![];
        let mut builtin: Vec<String> = vec![];
        for t in &tokens {
            match scryfall::find_token(&t.name, &t.filters) {
                Ok(Some(sc)) => todo.push((t.qty, sc, t.proxy.clone(), t.line, false, t.category.clone())),
                // no official token (or offline): a built-in one if ProxyForge knows it
                _ => match crate::tokens::find(&t.name, &t.filters) {
                    Some(b) => {
                        let mut card = crate::tokens::make(b, t.qty);
                        if !t.proxy.is_empty() {
                            card.name = t.proxy.clone();
                        }
                        if cats {
                            card.category = t.category.clone();
                        }
                        if !deck.is_empty() {
                            card.deck = deck.clone();
                        }
                        made.push((t.line, card));
                        builtin.push(t.name.clone());
                    }
                    None => missing.push(format!("{} (token)", t.name)),
                },
            }
        }
        todo.sort_by_key(|t| t.3);
        let mut cards: Vec<Card> = vec![];
        for (qty, sc, proxy, _, commander, category) in todo {
            let first = cards.len();
            done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let loc = if lang != "en" { scryfall::localized(&sc, &lang) } else { None };
            let pnames: Vec<String> = proxy.split("//").map(|x| x.trim().to_string()).collect();
            for fi in scryfall::faces(&sc) {
                let mut card = scryfall::to_card(loc.as_ref().unwrap_or(&sc), Some(&sc), true, fi);
                card.copies = qty;
                card.full_image = real;
                card.commander = commander && fi == 0;
                if cats {
                    card.category = category.clone();
                }
                if !deck.is_empty() {
                    card.deck = deck.clone();
                }
                if let Some(n) = pnames.get(fi).filter(|n| !n.is_empty()) {
                    card.name = n.clone();
                }
                if dl {
                    let url = scryfall::art_url(loc.as_ref().filter(|_| real).unwrap_or(&sc), if real { "png" } else { "art_crop" }, fi);
                    if !url.is_empty() {
                        let face = if card.original_name.is_empty() { sc["name"].as_str().unwrap_or("").to_string() } else { card.original_name.clone() };
                        let fname = format!("{} ({}){}", face, sc["set"].as_str().unwrap_or(""), if real { " card" } else { "" });
                        if let Ok(p) = scryfall::download(&url, &folder, &fname) {
                            card.art_path = p.to_string_lossy().into_owned();
                            // one picture with both halves' art: give each half its own
                            if !real && crate::model::sideways(&card.frame) && crate::model::two_part(&card.frame) {
                                if let Some((p1, p2)) = scryfall::split_shared_art(&p, &card.frame) {
                                    card.art_path = p1.to_string_lossy().into_owned();
                                    card.half.art_path = p2.to_string_lossy().into_owned();
                                }
                            }
                        }
                    }
                }
                cards.push(card);
            }
            // the second face goes on the back of the first
            if cards.len() - first >= 2 {
                let bid = cards[first + 1].id.clone();
                cards[first].back = bid;
                for c in &mut cards[first + 1..] {
                    c.back_only = true;
                }
            }
        }
        // built-in tokens after the official ones (they were listed together under Tokens:)
        cards.extend(made.into_iter().map(|(_, c)| c));
        JobResult::Imported { cards, missing, builtin }
    });
    true
}

fn decklist_ui(app: &mut App, ctx: &egui::Context, d: &mut DeckDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let n_lines = scryfall::parse_decklist(&d.text).len() + scryfall::parse_tokens(&d.text).len();
    window(ctx, "Import a decklist from Scryfall").open(&mut open).resizable(false).default_width(620.0).show(ctx, |ui| {
        ui.set_width(600.0);
        if !d.source.is_empty() {
            ui.label(RichText::new(&d.source).strong());
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut d.real, false, "🎨  Make proxies").on_hover_text("Your own frames, names and art");
            ui.selectable_value(&mut d.real, true, "🃏  Real card pictures").on_hover_text("The official card images, printed as they are");
        });
        ui.add_space(6.0);
        // ---- deck link
        if let Some(rx) = &d.link_job {
            match rx.try_recv() {
                Ok(Ok((name, text))) => {
                    d.text = text;
                    d.link_job = None;
                    if !name.is_empty() {
                        d.source = name.clone();
                        if d.deck.is_empty() {
                            d.deck = name;
                        }
                    }
                }
                Ok(Err(e)) => {
                    d.link_err = e;
                    d.link_job = None;
                }
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        // a link pasted in the list box moves to the link field
        if crate::decklinks::is_link(&d.text) && d.link_job.is_none() {
            d.link = d.text.trim().to_string();
            d.text.clear();
            start_link(d);
        }
        ui.horizontal(|ui| {
            let busy = d.link_job.is_some();
            let go = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut d.link).desired_width(440.0).hint_text(format!("🔗 Or paste a deck link: {}", crate::decklinks::SITES)));
            let enter = go.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if busy {
                ui.spinner();
                ui.label(RichText::new("Getting the deck…").weak());
            } else if (ui.add_enabled(!d.link.trim().is_empty(), egui::Button::new("Get the list")).clicked() || enter) && !d.link.trim().is_empty() {
                start_link(d);
            }
        });
        if !d.link_err.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &d.link_err);
        }
        ui.add_space(4.0);
        hint(ui, "One card per line: \u{201c}1 Sol Ring\u{201d} or \u{201c}1 Sol Ring (C21) 263\u{201d}. Add a proxy name after \u{201c}=\u{201d}: \u{201c}1 Sol Ring = Hakkero\u{201d}. Tokens go under a \u{201c}Tokens:\u{201d} line.");
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut d.text).desired_rows(16).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).hint_text("Commander:\n1 The Locust God = Yuuma, Avaricious Beast God\n\n1 Sol Ring\n1 Rhystic Study\n10 Island\n\nTokens:\n4 Insect"));
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Card text language");
            egui::ComboBox::from_id_salt("dlang").width(150.0).selected_text(scryfall::LANGS[d.lang].0).show_ui(ui, |ui| {
                for (k, (n, _)) in scryfall::LANGS.iter().enumerate() {
                    ui.selectable_value(&mut d.lang, k, *n);
                }
            });
            if !d.real {
                ui.checkbox(&mut d.dl, "Download original art");
            }
        });
        ui.horizontal(|ui| {
            ui.label("Put the cards in the deck");
            ui.add(egui::TextEdit::singleline(&mut d.deck).desired_width(220.0).hint_text(app.deck.clone().unwrap_or_else(|| "(no deck)".into())))
                .on_hover_text("A deck of this project. Type a new name to make a new deck; leave empty for the deck shown now.");
        });
        ui.checkbox(&mut d.cats, "Group the cards by the list's section titles")
            .on_hover_text("A line like \"Ramp:\" or \"Monkeys and Apes:\" becomes a category of the card list, with the cards under it.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("📂 Load from file…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Text", &["txt", "dec", "dck", "csv"]).pick_file() {
                    if let Ok(t) = std::fs::read(&p) {
                        d.text = String::from_utf8_lossy(&t).into_owned();
                    }
                }
            }
            ui.label(RichText::new(if n_lines > 0 { format!("{n_lines} line(s) recognised") } else { String::new() }).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Import", n_lines > 0) {
                    let (t, l, dl) = (d.text.clone(), scryfall::LANGS[d.lang].1, d.dl || d.real);
                    if start_decklist(app, &t, l, dl, d.real, &d.deck, d.cats) {
                        close = true;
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

// ============================================================================= export
pub struct ExportDlg {
    pdf: bool,
    corners: usize,
    /// 0 = all cards (shown deck), 1 = selected, 2 = changed since the last print, 3 = some categories
    scope: u8,
    /// categories to print with scope 3 ("" = cards without a category)
    picks: Vec<String>,
    st: model::ProjectSettings,
    // live preview of the sheets
    preview: Vec<(TextureHandle, bool)>,
    preview_key: String,
    preview_job: Option<(String, std::sync::mpsc::Receiver<Vec<export::PreviewPage>>)>,
    page: usize,
    back_thumb: Option<(String, TextureHandle)>,
}

const CORNERS: [&str; 3] = ["Black corners", "Transparent corners", "Square (no rounding)"];

pub fn open_export(app: &mut App) {
    if app.project.cards.is_empty() {
        app.message("Export", "There are no cards to export yet.");
        return;
    }
    let small: Vec<String> = app.project.cards.iter().filter(|c| c.copies > 0).filter_map(|c| app.small_text.get(&c.id).map(|r| format!("• {}  ({:.0}% of normal size)", c.name, r * 100.0))).collect();
    if !small.is_empty() {
        app.confirm = Some(Confirm::SmallTextExport(small));
        return;
    }
    open_export_now(app);
}

pub fn open_export_now(app: &mut App) {
    app.dialogs.export = Some(ExportDlg {
        pdf: true,
        corners: 0,
        scope: 0,
        picks: {
            let mut all = app.category_order();
            all.push(String::new());
            all
        },
        st: app.project.settings.clone(),
        preview: vec![],
        preview_key: String::new(),
        preview_job: None,
        page: 0,
        back_thumb: None,
    });
}

fn store_settings(app: &mut App, st: &model::ProjectSettings) {
    if app.project.settings != *st {
        app.project.settings = st.clone();
        app.changed();
    }
}

fn export_cards(app: &App, scope: u8, picks: &[String]) -> Vec<Card> {
    if scope == 3 {
        // the chosen categories ("" = cards without one); back faces come along
        let mut v: Vec<Card> = app.view_cards().into_iter().filter(|c| !c.back_only && picks.contains(&c.category)).collect();
        let backs: Vec<Card> = v.iter().filter_map(|c| export::back_face(&app.project, c).cloned()).filter(|b| !v.iter().any(|x| x.id == b.id)).collect();
        v.extend(backs);
        return v;
    }
    if scope == 2 {
        let mut v: Vec<Card> = app.view_cards().into_iter().filter(|c| !c.back_only && c.changed_since_print()).collect();
        let backs: Vec<Card> = v.iter().filter_map(|c| export::back_face(&app.project, c).cloned()).filter(|b| !v.iter().any(|x| x.id == b.id)).collect();
        v.extend(backs);
        return v;
    }
    if scope == 1 {
        // a selected front brings its back face along
        let mut v = app.selected_cards();
        let backs: Vec<Card> = v.iter().filter_map(|c| export::back_face(&app.project, c).cloned()).filter(|b| !v.iter().any(|x| x.id == b.id)).collect();
        v.extend(backs);
        v
    } else {
        app.view_cards()
    }
}

/// Folder and file name to suggest when saving an export: the last folder used, and the
/// project (and deck) name.
fn export_target(app: &App, ext: &str) -> (PathBuf, String) {
    let dir = crate::app::prefs()["export_dir"].as_str().map(PathBuf::from).filter(|p| p.is_dir()).or_else(|| app.project.folder()).unwrap_or_default();
    let mut name = app.project.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "proxies".into());
    if let Some(dk) = &app.deck {
        name = format!("{name} - {dk}");
    }
    (dir, format!("{name}.{ext}"))
}

fn remember_dir(p: &Path) {
    if let Some(d) = p.parent() {
        crate::app::save_pref("export_dir", serde_json::json!(d.to_string_lossy()));
    }
}

fn run_export(app: &mut App, d: &ExportDlg) -> bool {
    let cards = export_cards(app, d.scope, &d.picks);
    run_export_cards(app, d, cards, None)
}

/// A single copy of the current card on its own page, to check colors and size.
fn run_test_card(app: &mut App, d: &ExportDlg) -> bool {
    let Some(i) = app.current_idx() else { return false };
    let mut c = app.project.cards[i].clone();
    c.copies = 1;
    c.back_only = false;
    let mut cards = vec![c.clone()];
    if let Some(b) = export::back_face(&app.project, &c) {
        cards.push(b.clone());
    }
    let name = format!("test - {}.pdf", c.name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], ""));
    run_export_cards(app, d, cards, Some(name))
}

fn run_export_cards(app: &mut App, d: &ExportDlg, cards: Vec<Card>, test_name: Option<String>) -> bool {
    if cards.is_empty() {
        return false;
    }
    // remember what gets printed, so "changed since the last print" works next time
    if d.pdf {
        app.pending_printed = cards.iter().filter(|c| !c.back_only).map(|c| (c.id.clone(), c.print_fingerprint())).collect();
    }
    let project = app.project.clone();
    let (start_dir, fname) = export_target(app, "pdf");
    if d.pdf || test_name.is_some() {
        let Some(out) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(test_name.clone().unwrap_or(fname)).set_directory(&start_dir).save_file() else {
            return false;
        };
        let out = if out.extension().is_none() { out.with_extension("pdf") } else { out };
        remember_dir(&out);
        if test_name.is_some() {
            app.pending_printed.clear();
        }
        let n = cards.len();
        spawn(app, "Rendering cards for the PDF…", n, move |done| {
            JobResult::Exported(export::export_pdf(&project, &cards, &out, Some(done)).map(|n| (format!("Exported {n} card image(s) to\n{}", out.display()), out.clone())))
        });
    } else {
        let Some(folder) = rfd::FileDialog::new().set_title("Folder for the PNG files").set_directory(&start_dir).pick_folder() else {
            return false;
        };
        crate::app::save_pref("export_dir", serde_json::json!(folder.to_string_lossy()));
        let corners = match d.corners {
            1 => Corners::Transparent,
            2 => Corners::Square,
            _ => Corners::Black,
        };
        let n = cards.len();
        spawn(app, "Rendering PNG files…", n, move |done| {
            JobResult::Exported(export::export_pngs(&project, &cards, &folder, corners, Some(done)).map(|v| (format!("Exported {} card image(s) to\n{}", v.len(), folder.display()), folder.clone())))
        });
    }
    true
}

/// A big two-way switch (segmented control).
fn segmented(ui: &mut egui::Ui, value: &mut bool, a: &str, b: &str) {
    let v = ui.visuals().clone();
    let accent = v.hyperlink_color;
    egui::Frame::new().fill(v.extreme_bg_color).corner_radius(9).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (on, label) in [(true, a), (false, b)] {
                let sel = *value == on;
                let text = if sel { RichText::new(label).strong().color(Color32::WHITE) } else { RichText::new(label) };
                let btn = egui::Button::new(text).fill(if sel { accent } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(7).min_size(Vec2::new(170.0, 30.0));
                if ui.add(btn).clicked() {
                    *value = on;
                }
            }
        });
    });
}

fn swatch(ui: &mut egui::Ui, fill: Color32, ring: Color32, selected: bool, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let p = ui.painter();
    p.circle_filled(rect.center(), 9.0, fill);
    p.circle_stroke(rect.center(), 9.0, Stroke::new(1.0, ring));
    if selected {
        p.circle_stroke(rect.center(), 11.0, Stroke::new(2.0, ui.visuals().hyperlink_color));
    }
    resp.on_hover_text(tip).clicked()
}

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(150.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(150.0);
            ui.label(label);
        });
        add(ui);
    });
    ui.add_space(4.0);
}

fn export_preview_key(app: &App, d: &ExportDlg) -> String {
    format!("{}|{}|{}|{}|{}", serde_json::to_string(&d.st).unwrap_or_default(), d.scope, d.pdf, app.project.cards.len(), d.picks.join("\u{1}"))
}

fn export_ui(app: &mut App, ctx: &egui::Context, d: &mut ExportDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let view = app.view_cards();
    let fronts: i64 = view.iter().filter(|c| !c.back_only).map(|c| c.copies.max(0)).sum();
    let with_faces = view.iter().filter(|c| !c.back_only && export::back_face(&app.project, c).is_some()).count();
    let n_changed: i64 = view.iter().filter(|c| !c.back_only && c.changed_since_print()).map(|c| c.copies.max(0)).sum();
    let all_label = match &app.deck {
        Some(d) => format!("{d} ({fronts})"),
        None => format!("All cards ({fronts})"),
    };
    // categories present in the shown cards, in list order ("" last)
    let cats: Vec<String> = {
        let mut v: Vec<String> = app.category_order().into_iter().filter(|k| view.iter().any(|c| c.category == *k)).collect();
        if !v.is_empty() && view.iter().any(|c| c.category.is_empty() && !c.back_only) {
            v.push(String::new());
        }
        v
    };
    if cats.is_empty() && d.scope == 3 {
        d.scope = 0;
    }
    let n_sel = app.selected.len();
    if n_sel == 0 {
        if d.scope == 1 {
            d.scope = 0;
        }
    }
    // live preview: re-render the sheets when a setting changes
    if d.pdf {
        let key = export_preview_key(app, d);
        if let Some((k, rx)) = &d.preview_job {
            if let Ok(pages) = rx.try_recv() {
                d.preview = pages.iter().enumerate().map(|(i, p)| (texture(ctx, &format!("xprev{i}"), &p.img), p.back)).collect();
                d.preview_key = k.clone();
                d.page = d.page.min(d.preview.len().saturating_sub(1));
                d.preview_job = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
        if d.preview_job.is_none() && d.preview_key != key {
            let mut project = app.project.clone();
            project.settings = d.st.clone();
            let cards = export_cards(app, d.scope, &d.picks);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(export::preview_pages(&project, &cards, 2.4, 4));
            });
            d.preview_job = Some((key, rx));
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
    let mut test_page = false;
    let mut duplex_test = false;
    let mut enlarge = false;
    window(ctx, "Export for printing").open(&mut open).resizable(false).fixed_size([940.0, 600.0]).show(ctx, |ui| {
        // ---- top bar: format and which cards
        ui.horizontal(|ui| {
            segmented(ui, &mut d.pdf, "📄  PDF sheets to print", "🖼  One PNG per card");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.radio_value(&mut d.scope, 2, format!("Changed since last print ({n_changed})")).on_hover_text("Cards that are new or were edited since you last saved a PDF");
                if !cats.is_empty() {
                    let n_picked = d.picks.iter().filter(|p| cats.contains(p)).count();
                    let label = if d.scope == 3 { format!("Categories ({n_picked}) ⏷") } else { "Categories ⏷".to_string() };
                    let r = ui.add(egui::RadioButton::new(d.scope == 3, label)).on_hover_text("Print only some categories of the card list");
                    if r.clicked() {
                        d.scope = 3;
                    }
                    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        ui.set_min_width(220.0);
                        ui.label(RichText::new("Print these categories").weak().small());
                        for k in &cats {
                            let shown = if k.is_empty() { "No category".to_string() } else { k.clone() };
                            let n: i64 = view.iter().filter(|c| !c.back_only && c.category == *k).map(|c| c.copies.max(0)).sum();
                            let mut on = d.picks.contains(k);
                            if ui.checkbox(&mut on, format!("{shown} ({n})")).changed() {
                                if on {
                                    d.picks.push(k.clone());
                                } else {
                                    d.picks.retain(|p| p != k);
                                }
                                d.scope = 3;
                            }
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.small_button("All").clicked() {
                                d.picks = cats.clone();
                            }
                            if ui.small_button("None").clicked() {
                                d.picks.clear();
                            }
                        });
                    });
                }
                ui.add_enabled_ui(n_sel > 0, |ui| {
                    ui.radio_value(&mut d.scope, 1, format!("Selected ({n_sel})"));
                });
                ui.radio_value(&mut d.scope, 0, all_label.clone());
                ui.label(RichText::new("Print").weak());
            });
        });
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            // ---- left: settings
            ui.vertical(|ui| {
                ui.set_width(430.0);
                egui::ScrollArea::vertical().id_salt("xset").max_height(470.0).auto_shrink([false, false]).show(ui, |ui| {
                    let st = &mut d.st;
                    section(ui, if d.pdf { "Paper & quality" } else { "Quality" }, |ui| {
                        if d.pdf {
                            row(ui, "Page size", |ui| {
                                egui::ComboBox::from_id_salt("page").width(170.0).selected_text(st.page_size.clone()).show_ui(ui, |ui| {
                                    for p in export::PAGE_SIZES {
                                        ui.selectable_value(&mut st.page_size, p.to_string(), p);
                                    }
                                });
                            });
                        }
                        row(ui, "Quality", |ui| {
                            egui::ComboBox::from_id_salt("q").width(170.0).selected_text(format!("{} (~{:.0} dpi)", ["", "", "Good", "High", "Very high"][st.export_scale.clamp(2, 4) as usize], export::dpi_for_scale(st.export_scale as f32))).show_ui(ui, |ui| {
                                for (q, n) in [(2i64, "Good"), (3, "High"), (4, "Very high")] {
                                    ui.selectable_value(&mut st.export_scale, q, format!("{n} (~{:.0} dpi)", export::dpi_for_scale(q as f32)));
                                }
                            });
                        });
                        row(ui, "Bleed", |ui| {
                            ui.add(egui::DragValue::new(&mut st.bleed_mm).range(0.0..=5.0).speed(0.05).fixed_decimals(1).suffix(" mm"));
                            ui.add_enabled_ui(st.bleed_mm > 0.0, |ui| {
                                let cur = export::BLEED_STYLES.iter().find(|(k, _)| *k == st.bleed_style).map(|(_, n)| *n).unwrap_or("Stretch the edge");
                                egui::ComboBox::from_id_salt("bstyle").width(130.0).selected_text(cur).show_ui(ui, |ui| {
                                    for (k, n) in export::BLEED_STYLES {
                                        ui.selectable_value(&mut st.bleed_style, k.to_string(), n);
                                    }
                                });
                            })
                            .response
                            .on_hover_text("Extra edge around each card, trimmed off when cutting. Mirror looks best on borderless art.");
                        });
                        if d.pdf {
                            row(ui, "Card order", |ui| {
                                let cur = export::SORTS.iter().find(|(k, _)| *k == st.sort).map(|(_, n)| *n).unwrap_or("As in the card list");
                                egui::ComboBox::from_id_salt("sort").width(170.0).selected_text(cur).show_ui(ui, |ui| {
                                    for (k, n) in export::SORTS {
                                        ui.selectable_value(&mut st.sort, k.to_string(), n);
                                    }
                                })
                                .response
                                .on_hover_text("Sorting puts the commander first and tokens last. By category follows the card list's categories.");
                            });
                            if st.sort == "category" {
                                row(ui, "", |ui| {
                                    ui.checkbox(&mut st.cat_new_sheet, "Each category on a new sheet").on_hover_text("Easier to sort after cutting; leaves some empty spaces");
                                });
                            }
                            row(ui, "Gap between cards", |ui| {
                                ui.add(egui::DragValue::new(&mut st.gap_mm).range(0.0..=10.0).speed(0.05).fixed_decimals(1).suffix(" mm"));
                            });
                        } else {
                            row(ui, "Corners", |ui| {
                                egui::ComboBox::from_id_salt("corners").width(170.0).selected_text(CORNERS[d.corners]).show_ui(ui, |ui| {
                                    for (k, c) in CORNERS.iter().enumerate() {
                                        ui.selectable_value(&mut d.corners, k, *c);
                                    }
                                });
                            });
                        }
                    });
                    if d.pdf {
                        section(ui, "Cutting", |ui| {
                            row(ui, "Sheet color", |ui| {
                                let cur = model::parse_hex(&st.page_color).unwrap_or([255, 255, 255]);
                                for (name, hex, cut) in [("White", "#FFFFFF", "#000000"), ("Light grey", "#D9D9D9", "#000000"), ("Black", "#000000", "#FFFFFF")] {
                                    let c = model::parse_hex(hex).unwrap();
                                    if swatch(ui, Color32::from_rgb(c[0], c[1], c[2]), Color32::from_gray(120), cur == c, &format!("{name} sheet")) {
                                        st.page_color = hex.into();
                                        st.cut_color = cut.into();
                                    }
                                }
                                ui.add_space(6.0);
                                sheet_color(ui, &mut st.page_color, [255, 255, 255], "Any color for the paper around the cards and in their corners");
                            });
                            row(ui, "Cut marks", |ui| {
                                ui.checkbox(&mut st.cut_marks, "");
                                ui.add_enabled_ui(st.cut_marks, |ui| sheet_color(ui, &mut st.cut_color, [0, 0, 0], "Color of the cut marks"));
                            });
                            hint(ui, "Marks run from the page edge to each card edge, with a small cross where four cards meet. A black sheet hides small cutting mistakes best.");
                        });
                        section(ui, "Backs (double-sided printing)", |ui| {
                            if with_faces > 0 {
                                ui.label(format!("↻ {with_faces} card(s) have their own back face; it's printed behind them automatically."));
                                ui.add_space(4.0);
                            }
                            ui.checkbox(&mut st.print_backs, if with_faces > 0 { "Common back for the other cards" } else { "Print a card back behind every card" });
                            ui.add_enabled_ui(st.print_backs, |ui| {
                                ui.horizontal(|ui| {
                                    let has = !st.back_image.trim().is_empty();
                                    if has {
                                        let key = st.back_image.clone();
                                        if d.back_thumb.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
                                            let img = std::fs::read(app.project.resolve(&key)).ok().and_then(|b| gfx::decode(&b)).map(|im| {
                                                let h = 84u32;
                                                let w = ((im.width() as f32 / im.height().max(1) as f32) * h as f32).round().max(1.0) as u32;
                                                gfx::resize(&im, w, h)
                                            });
                                            d.back_thumb = img.map(|im| (key.clone(), texture(ctx, "backthumb", &im)));
                                        }
                                        if let Some((_, t)) = &d.back_thumb {
                                            ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::new(60.0, 84.0)).corner_radius(4));
                                        }
                                    }
                                    ui.vertical(|ui| {
                                        let name = Path::new(&st.back_image).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "No image chosen".into());
                                        ui.label(RichText::new(name).weak());
                                        if ui.button("Choose image…").clicked() {
                                            if let Some(p) = rfd::FileDialog::new().set_title("Card back image").add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file() {
                                                st.back_image = app.project.import_art(&p);
                                            }
                                        }
                                    });
                                });
                            });
                            hint(ui, "Print double-sided and flip on the LONG edge: each back page is mirrored so backs land behind their cards.");
                            if ui.button("Duplex test sheet…").on_hover_text("Two numbered pages to check that your printer lines up both sides").clicked() {
                                duplex_test = true;
                            }
                        });
                        let calibrated = export::is_calibrated(st);
                        egui::CollapsingHeader::new(RichText::new(if calibrated { "Printer calibration (on)" } else { "Printer calibration" }).strong()).id_salt("cal").show(ui, |ui| {
                            hint(ui, "Cards printing slightly too big, too small or shifted? Print the test page at 100 %, measure it, and type what you measured.");
                            egui::Grid::new("cal").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                                for (v, label) in [(&mut st.cal_measured_w, "150 mm ruler measures"), (&mut st.cal_measured_h, "200 mm ruler measures"), (&mut st.cal_measured_left, "Left line is at"), (&mut st.cal_measured_top, "Top line is at")] {
                                    ui.label(label);
                                    ui.add(egui::DragValue::new(v).range(0.0..=300.0).speed(0.1).fixed_decimals(1));
                                    ui.label("mm");
                                    ui.end_row();
                                }
                            });
                            ui.horizontal(|ui| {
                                if ui.button("Print test page…").clicked() {
                                    test_page = true;
                                }
                                if ui.button("Reset").clicked() {
                                    st.cal_measured_w = 150.0;
                                    st.cal_measured_h = 200.0;
                                    st.cal_measured_left = 20.0;
                                    st.cal_measured_top = 20.0;
                                }
                            });
                        });
                    }
                });
            });
            ui.add_space(12.0);
            // ---- right: preview
            ui.vertical(|ui| {
                let w = ui.available_width();
                let h = 440.0;
                let v = ui.visuals().clone();
                egui::Frame::new().fill(if v.dark_mode { Color32::from_gray(22) } else { Color32::from_gray(228) }).corner_radius(10).show(ui, |ui| {
                    ui.set_min_size(Vec2::new(w, h));
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
                    if !d.pdf {
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Each card is saved as its own PNG file,\nready for a print shop or for sharing.", egui::FontId::proportional(15.0), v.weak_text_color());
                    } else if let Some((t, _)) = d.preview.get(d.page) {
                        let sz = t.size_vec2();
                        let k = ((h - 24.0) / sz.y).min((w - 24.0) / sz.x);
                        let r = Rect::from_center_size(rect.center(), sz * k);
                        ui.painter().rect_filled(r.translate(Vec2::new(0.0, 3.0)), 2.0, Color32::from_black_alpha(60));
                        ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        if resp.on_hover_text("Click to enlarge").clicked() {
                            enlarge = true;
                        }
                    } else {
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Preparing the preview…", egui::FontId::proportional(15.0), v.weak_text_color());
                    }
                    if d.pdf && d.preview_job.is_some() && !d.preview.is_empty() {
                        ui.painter().text(rect.right_top() + Vec2::new(-10.0, 10.0), Align2::RIGHT_TOP, "updating…", egui::FontId::proportional(12.0), v.weak_text_color());
                    }
                });
                if d.pdf {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let n = d.preview.len();
                        if ui.add_enabled(d.page > 0, egui::Button::new("◀")).clicked() {
                            d.page -= 1;
                        }
                        if ui.add_enabled(d.page + 1 < n, egui::Button::new("▶")).clicked() {
                            d.page += 1;
                        }
                        if let Some((_, back)) = d.preview.get(d.page) {
                            let sheet = d.preview[..=d.page].iter().filter(|(_, b)| !*b).count();
                            ui.label(if *back { format!("Sheet {sheet} — back side") } else { format!("Sheet {sheet} — front") });
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_enabled(!d.preview.is_empty(), egui::Button::new("🔍 Enlarge")).clicked() {
                                enlarge = true;
                            }
                        });
                    });
                }
            });
        });
        ui.add_space(8.0);
        ui.separator();
        // ---- footer
        ui.horizontal(|ui| {
            let info = if d.pdf {
                let g = export::Grid::new(&d.st);
                let chosen = export_cards(app, d.scope, &d.picks);
                let cards: i64 = chosen.iter().filter(|c| !c.back_only).map(|c| c.copies.max(0)).sum();
                let sheets = export::sheet_count(&chosen, &d.st);
                format!("{cards} cards on {sheets} sheet(s), {} per sheet · ~{:.0} dpi · print at 100 % / actual size", g.per_page(), export::dpi_for_scale(d.st.export_scale as f32))
            } else {
                format!("~{:.0} dpi PNG files", export::dpi_for_scale(d.st.export_scale as f32))
            };
            ui.vertical(|ui| {
                ui.label(RichText::new(info).weak());
                if let Some(last) = app.project.settings.print_log.last() {
                    let all = app.project.settings.print_log.iter().rev().take(12).cloned().collect::<Vec<_>>().join("\n");
                    ui.label(RichText::new(format!("Last printed: {last}")).weak().small()).on_hover_text(format!("Print history\n{all}"));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let accent = ui.visuals().hyperlink_color;
                let st = d.st.clone();
                if ui.add(egui::Button::new(RichText::new(if d.pdf { "Save PDF…" } else { "Save PNGs…" }).strong().color(Color32::WHITE)).fill(accent).min_size(Vec2::new(110.0, 30.0))).clicked() {
                    store_settings(app, &st);
                    if run_export(app, d) {
                        close = true;
                    }
                }
                if ui.add(egui::Button::new("Cancel").min_size(Vec2::new(80.0, 30.0))).clicked() {
                    store_settings(app, &st);
                    close = true;
                }
                if d.pdf && ui.add_enabled(app.current.is_some(), egui::Button::new("Test with this card").min_size(Vec2::new(0.0, 30.0))).on_hover_text("One copy of the selected card on a page, to check colors and size before using card stock").clicked() {
                    store_settings(app, &st);
                    if run_test_card(app, d) {
                        close = true;
                    }
                }
            });
        });
    });
    if test_page {
        let st = d.st.clone();
        store_settings(app, &st);
        if let Some(out) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name("printer test page.pdf").save_file() {
            match export::export_test_page(&app.project, &out) {
                Ok(()) => open_path(&out),
                Err(e) => app.message("Test page", e),
            }
        }
    }
    if duplex_test {
        let st = d.st.clone();
        store_settings(app, &st);
        if let Some(out) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name("duplex test.pdf").save_file() {
            match export::export_duplex_test(&app.project, &out) {
                Ok(()) => open_path(&out),
                Err(e) => app.message("Duplex test", e),
            }
        }
    }
    if enlarge && !d.preview.is_empty() {
        let st = d.st.clone();
        store_settings(app, &st);
        preview_pages(app, d.scope, &d.picks.clone());
    }
    open && !close
}

// ============================================================================= two-sided tokens
pub struct TokenPairDlg {
    selected_only: bool,
    same: bool,
}

pub fn open_token_pairs(app: &mut App) {
    let any = app.project.cards.iter().any(|c| c.is_token() && !c.back_only && c.back.is_empty());
    if !any {
        app.message("Two-sided tokens", "There are no one-sided tokens in this project.\nTokens are cards with the Token option, or with \"Token\" in their type line.");
        return;
    }
    let sel_tokens = app.project.cards.iter().filter(|c| app.selected.contains(&c.id) && c.is_token()).count();
    app.dialogs.tokens = Some(TokenPairDlg { selected_only: sel_tokens > 1, same: false });
}

fn tokens_ui(app: &mut App, ctx: &egui::Context, d: &mut TokenPairDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let ids: Vec<String> = app.project.cards.iter().filter(|c| c.is_token() && !c.back_only && c.back.is_empty() && (!d.selected_only || app.selected.contains(&c.id))).map(|c| c.id.clone()).collect();
    let n_sel = app.project.cards.iter().filter(|c| app.selected.contains(&c.id) && c.is_token() && !c.back_only && c.back.is_empty()).count();
    let n_all = app.project.cards.iter().filter(|c| c.is_token() && !c.back_only && c.back.is_empty()).count();
    let (preview, summary) = util::pair_tokens(&app.project.cards, &ids, d.same);
    let before: i64 = app.project.cards.iter().filter(|c| ids.contains(&c.id)).map(|c| c.copies.max(0)).sum();
    let printed = |v: &[Card]| -> i64 { v.iter().filter(|c| !c.back_only).map(|c| c.copies.max(0)).sum() };
    let after = before - (printed(&app.project.cards) - printed(&preview));
    window(ctx, "Two-sided tokens").open(&mut open).resizable(false).default_width(520.0).show(ctx, |ui| {
        ui.add(egui::Label::new("Put tokens back to back so each printed card has a token on both sides. Print double-sided (flip on the long edge).").wrap());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.radio_value(&mut d.selected_only, false, format!("All one-sided tokens ({n_all})"));
            ui.add_enabled_ui(n_sel > 0, |ui| ui.radio_value(&mut d.selected_only, true, format!("Selected tokens ({n_sel})")));
        });
        ui.add_space(6.0);
        ui.radio_value(&mut d.same, false, RichText::new("Different tokens back to back").strong());
        hint(ui, "Saves paper: e.g. an Ogre on one side and a Wall on the other. Flip the card to the side you need.");
        ui.add_space(4.0);
        ui.radio_value(&mut d.same, true, RichText::new("Same token on both sides").strong());
        hint(ui, "Each token shows the same face whichever way up it is.");
        ui.add_space(8.0);
        section(ui, "Result", |ui| {
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                if summary.is_empty() {
                    ui.label(RichText::new("Nothing to pair.").weak());
                }
                for line in &summary {
                    ui.label(line);
                }
            });
            ui.add_space(4.0);
            if !d.same {
                ui.label(RichText::new(format!("{before} token faces on {after} printed cards")).weak());
            }
        });
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let accent = ui.visuals().hyperlink_color;
                if ui.add_enabled(!summary.is_empty(), egui::Button::new(RichText::new("Make them two-sided").strong().color(Color32::WHITE)).fill(accent)).clicked() {
                    app.project.cards = preview.clone();
                    app.changed();
                    app.toast_undo("Tokens are now two-sided.");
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

// ============================================================================= print preview
pub struct PagesDlg {
    pages: Vec<(TextureHandle, bool)>,
    size: Vec2,
    i: usize,
    total: usize,
}

fn preview_pages(app: &mut App, scope: u8, picks: &[String]) {
    let cards = export_cards(app, scope, picks);
    if cards.is_empty() {
        return;
    }
    let project = app.project.clone();
    let g = export::Grid::new(&project.settings);
    let _ = g;
    let total = export::sheet_count(&cards, &project.settings).max(1);
    spawn(app, "Preparing the preview…", 0, move |_| JobResult::Pages(export::preview_pages(&project, &cards, 4.0, 30), total));
}

pub fn open_pages(app: &mut App, ctx: &egui::Context, pages: Vec<export::PreviewPage>, total: usize) {
    if pages.is_empty() {
        return;
    }
    let size = Vec2::new(pages[0].img.width() as f32, pages[0].img.height() as f32);
    let pages = pages.iter().enumerate().map(|(k, p)| (texture(ctx, &format!("page{k}"), &p.img), p.back)).collect();
    app.dialogs.pages = Some(PagesDlg { pages, size, i: 0, total });
}

fn pages_ui(ctx: &egui::Context, d: &mut PagesDlg) -> bool {
    let mut open = true;
    let mut close = false;
    window(ctx, "Print preview").open(&mut open).resizable(false).show(ctx, |ui| {
        let maxh = (ctx.content_rect().height() - 160.0).clamp(300.0, 900.0);
        let k = (maxh / d.size.y).min(1.0);
        let sz = d.size * k;
        let (rect, _) = ui.allocate_exact_size(sz, Sense::hover());
        ui.painter().image(d.pages[d.i].0.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (l, r) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
            if (ui.button("◀ Previous").clicked() || l) && d.i > 0 {
                d.i -= 1;
            }
            if (ui.button("Next ▶").clicked() || r) && d.i + 1 < d.pages.len() {
                d.i += 1;
            }
            let sheet = d.pages[..=d.i].iter().filter(|(_, b)| !*b).count();
            let side = if d.pages[d.i].1 { "back side" } else { "front" };
            let shown = d.pages.iter().filter(|(_, b)| !*b).count();
            let extra = if d.total > shown { format!(" (showing the first {shown})") } else { String::new() };
            ui.label(format!("Sheet {sheet} of {}, {side}{extra}", d.total));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
    });
    open && !close
}

// ============================================================================= bulk art
pub struct BulkArtDlg {
    folder: Option<PathBuf>,
    matches: HashMap<String, PathBuf>,
    unmatched: usize,
    skip: HashSet<String>,
    replace: bool,
}

pub fn open_bulk_art(app: &mut App) {
    if app.project.cards.is_empty() {
        app.message("Import art", "Add some cards first.");
        return;
    }
    let mut d = BulkArtDlg { folder: None, matches: HashMap::new(), unmatched: 0, skip: HashSet::new(), replace: false };
    choose_art_folder(app, &mut d);
    app.dialogs.bulk_art = Some(d);
}

fn choose_art_folder(app: &App, d: &mut BulkArtDlg) {
    let Some(f) = rfd::FileDialog::new().set_title("Folder with your card images").pick_folder() else { return };
    let imgs = util::list_images(&f);
    let (m, un) = util::match_art(&app.project.cards, &imgs);
    d.matches = m;
    d.unmatched = un.len();
    d.skip.clear();
    d.folder = Some(f);
}

fn bulk_art_ui(app: &mut App, ctx: &egui::Context, d: &mut BulkArtDlg) -> bool {
    let mut open = true;
    let mut close = false;
    window(ctx, "Import art from a folder").open(&mut open).default_size([820.0, 560.0]).show(ctx, |ui| {
        ui.add(egui::Label::new("Name each image after the card's proxy name or real name (e.g. “Patchouli.png” or “Niv-Mizzet, Ghost Counsel.jpg”). Images are matched to cards automatically and cropped to fit; you can fine-tune the crop afterwards.").wrap());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Choose folder…").clicked() {
                choose_art_folder(app, d);
            }
            ui.label(RichText::new(d.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| "No folder chosen".into())).weak());
        });
        ui.checkbox(&mut d.replace, "Also replace art that cards already have");
        let rows: Vec<(Card, PathBuf)> = app.project.cards.iter().filter_map(|c| d.matches.get(&c.id).filter(|_| c.art_path.is_empty() || d.replace).map(|p| (c.clone(), p.clone()))).collect();
        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("bart").num_columns(4).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                ui.strong("Use");
                ui.strong("Card");
                ui.strong("Real card");
                ui.strong("Image");
                ui.end_row();
                for (c, img) in &rows {
                    let mut use_it = !d.skip.contains(&c.id);
                    if ui.checkbox(&mut use_it, "").changed() {
                        if use_it {
                            d.skip.remove(&c.id);
                        } else {
                            d.skip.insert(c.id.clone());
                        }
                    }
                    ui.label(&c.name);
                    ui.label(&c.original_name);
                    let rel = d.folder.as_ref().and_then(|f| img.strip_prefix(f).ok()).unwrap_or(img);
                    ui.label(rel.display().to_string());
                    ui.end_row();
                }
            });
        });
        let n = rows.iter().filter(|(c, _)| !d.skip.contains(&c.id)).count();
        let no_art = app.project.cards.iter().filter(|c| c.art_path.is_empty() && !d.matches.contains_key(&c.id)).count();
        ui.label(RichText::new(format!("{n} card(s) will get art • {no_art} card(s) still without art • {} image(s) not matched.", d.unmatched)).weak());
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Apply", n > 0) {
                    for (c, img) in rows.iter().filter(|(c, _)| !d.skip.contains(&c.id)) {
                        let stored = app.project.import_art(img);
                        if let Some(i) = app.idx(&c.id) {
                            app.project.cards[i].art_path = stored;
                            app.project.cards[i].crop = None;
                        }
                    }
                    app.changed();
                    app.editor.forget_dims();
                    app.message("Import art", format!("Art added to {n} card(s). Each image was cropped automatically; drag or scroll on the preview to adjust."));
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

// ============================================================================= bulk edit
const GROUPS: [&str; 10] = ["Selected cards", "All cards", "Creatures", "Planeswalkers", "Instants and sorceries", "Artifacts", "Enchantments", "Lands", "Tokens", "Everything except tokens"];
const TEXT_FIELDS: [(&str, &str); 8] = [("artist", "Artist"), ("set_code", "Set code"), ("language", "Language"), ("copyright", "Bottom-right text"), ("copies", "Copies to print"), ("name_size", "Title font size"), ("type_size", "Type line font size"), ("text_size", "Rules text start size")];
const TOGGLES: [(&str, &str); 10] = [
    ("show_original_name", "Print real name under title"),
    ("token", "Token"),
    ("borderless", "Borderless"),
    ("legendary", "Legendary crown"),
    ("land", "Land texture"),
    ("inverted", "Back-face colors"),
    ("big_symbol", "Big mana symbol (basic land)"),
    ("auto_italic_reminder", "Italicize reminder text"),
    ("center_text", "Center rules text"),
    ("done", "Marked as done"),
];
const PATTERNS: [&str; 4] = ["{n}/{total}", "{n}", "{set}-{n}", "{n}/{total} {set}"];

pub struct BulkEditDlg {
    group: usize,
    fields: Vec<String>,
    rarity: Option<String>,
    symbol: Option<String>,
    numbering: bool,
    pattern: String,
    digits: usize,
    start: i64,
    toggles: Vec<Option<bool>>,
    as_default: bool,
    on_import: bool,
    look: Option<String>,
    color: Option<String>,
    skin: Option<String>,
    deck: Option<String>,
}

fn in_group(c: &Card, g: &str, sel: &[String]) -> bool {
    let tl = c.type_line.to_lowercase();
    let token = c.is_token();
    match g {
        "Selected cards" => sel.contains(&c.id),
        "All cards" => true,
        "Tokens" => token,
        "Everything except tokens" => !token,
        _ if token => false,
        "Creatures" => tl.contains("creature"),
        "Planeswalkers" => tl.contains("planeswalker") || c.is_planeswalker(),
        "Instants and sorceries" => tl.contains("instant") || tl.contains("sorcery"),
        "Artifacts" => tl.contains("artifact"),
        "Enchantments" => tl.contains("enchantment"),
        "Lands" => tl.contains("land"),
        _ => false,
    }
}

pub fn open_bulk_edit(app: &mut App) {
    if app.project.cards.is_empty() {
        app.message("Edit many cards", "There are no cards yet.");
        return;
    }
    app.dialogs.bulk_edit = Some(BulkEditDlg {
        group: if app.selected.is_empty() { 1 } else { 0 },
        fields: vec![String::new(); TEXT_FIELDS.len()],
        rarity: None,
        symbol: None,
        numbering: false,
        pattern: PATTERNS[0].into(),
        digits: 3,
        start: 1,
        toggles: vec![None; TOGGLES.len()],
        as_default: false,
        on_import: app.project.settings.defaults_on_import,
        look: None,
        color: None,
        skin: None,
        deck: None,
    });
}

fn fmt_number(d: &BulkEditDlg, n: i64, total: i64, set: &str) -> String {
    let w = d.digits.clamp(1, 5);
    let pat = if d.pattern.is_empty() { "{n}" } else { &d.pattern };
    pat.replace("{n}", &format!("{n:0w$}")).replace("{total}", &format!("{total:0w$}")).replace("{set}", set)
}

/// Set a card field by its JSON name, converting the text to the field's type.
pub fn set_field(c: &mut Card, key: &str, val: &str) -> bool {
    let Ok(mut v) = serde_json::to_value(&*c) else { return false };
    let Some(cur) = v.get(key) else { return false };
    let new = match cur {
        Value::Bool(_) => Value::Bool(matches!(val.trim().to_lowercase().as_str(), "1" | "yes" | "true" | "x" | "on")),
        Value::Number(n) if n.is_i64() || n.is_u64() => match val.trim().parse::<f64>() {
            Ok(x) => Value::from(x.round() as i64),
            Err(_) if val.trim().is_empty() => Value::from(0),
            Err(_) => return false,
        },
        Value::Number(_) => match val.trim().replace(',', ".").parse::<f64>() {
            Ok(x) => Value::from(x),
            Err(_) if val.trim().is_empty() => Value::from(0.0),
            Err(_) => return false,
        },
        Value::String(_) => Value::String(val.to_string()),
        _ => return false,
    };
    v[key] = new;
    match serde_json::from_value::<Card>(v) {
        Ok(n) => {
            *c = n;
            true
        }
        Err(_) => false,
    }
}

fn apply_bulk(app: &mut App, d: &BulkEditDlg) -> bool {
    let sel = app.selected.clone();
    let g = GROUPS[d.group];
    let ids: Vec<String> = app.project.cards.iter().filter(|c| in_group(c, g, &sel)).map(|c| c.id.clone()).collect();
    if ids.is_empty() {
        app.message("Edit many cards", "No cards match.");
        return false;
    }
    let symbol = d.symbol.as_ref().map(|s| if s.is_empty() { String::new() } else if Path::new(s).exists() { app.project.import_art(Path::new(s)) } else { s.clone() });
    let total = d.start + ids.len() as i64 - 1;
    let mut n = d.start;
    for c in app.project.cards.iter_mut().filter(|c| ids.contains(&c.id)) {
        for (k, (key, _)) in TEXT_FIELDS.iter().enumerate() {
            let val = d.fields[k].trim();
            if val.is_empty() {
                continue;
            }
            if *key == "copies" {
                if let Ok(x) = val.parse::<i64>() {
                    c.copies = x.max(0);
                }
            } else {
                set_field(c, key, val);
            }
        }
        if let Some(r) = &d.rarity {
            c.rarity = r.clone();
        }
        if let Some(v) = &d.look {
            c.frame = v.clone();
        }
        if let Some(v) = &d.color {
            c.color = v.clone();
            c.color2.clear();
        }
        if let Some(v) = &d.skin {
            c.skin = v.clone();
        }
        if let Some(v) = &d.deck {
            c.deck = v.clone();
        }
        if let Some(s) = &symbol {
            c.set_symbol_path = s.clone();
        }
        for (k, (key, _)) in TOGGLES.iter().enumerate() {
            if let Some(b) = d.toggles[k] {
                set_field(c, key, if b { "true" } else { "false" });
            }
        }
        if d.numbering {
            let set = c.set_code.clone();
            c.collector_number = fmt_number(d, n, total, &set);
            n += 1;
        }
    }
    let st = &mut app.project.settings;
    if d.as_default {
        for (k, attr) in [(0usize, 0usize), (1, 1), (2, 2), (3, 3)] {
            let v = d.fields[k].trim().to_string();
            if v.is_empty() {
                continue;
            }
            match attr {
                0 => st.default_artist = v,
                1 => st.default_set_code = v,
                2 => st.default_language = v,
                _ => st.default_copyright = v,
            }
        }
    }
    st.defaults_on_import = d.on_import;
    app.changed();
    app.check_text_sizes();
    app.toast(format!("Updated {} card(s).", ids.len()));
    true
}

fn bulk_edit_ui(app: &mut App, ctx: &egui::Context, d: &mut BulkEditDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let sel = app.selected.clone();
    window(ctx, "Edit many cards at once").open(&mut open).resizable(false).default_width(760.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Apply to");
            egui::ComboBox::from_id_salt("grp").width(220.0).selected_text(GROUPS[d.group]).show_ui(ui, |ui| {
                for (k, g) in GROUPS.iter().enumerate() {
                    ui.selectable_value(&mut d.group, k, *g);
                }
            });
            let n = app.project.cards.iter().filter(|c| in_group(c, GROUPS[d.group], &sel)).count();
            ui.label(RichText::new(format!("{n} card(s)")).weak());
        });
        hint(ui, "Leave a field empty to keep each card's own value.");
        ui.add_space(6.0);
        ui.columns(2, |cols| {
            section(&mut cols[0], "Bottom info and text", |ui| {
                egui::Grid::new("bf").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    for (k, (key, label)) in TEXT_FIELDS.iter().enumerate() {
                        ui.label(*label);
                        let hint_txt = if key.ends_with("_size") { "number, 0 = auto" } else { "" };
                        ui.add(egui::TextEdit::singleline(&mut d.fields[k]).desired_width(200.0).hint_text(hint_txt));
                        ui.end_row();
                    }
                    ui.label("Rarity");
                    let txt = match &d.rarity {
                        None => "(unchanged)".to_string(),
                        Some(r) => model::RARITIES.iter().find(|x| x.0 == r).map(|(k, v)| if k.is_empty() { "(none)".into() } else { format!("{k} — {v}") }).unwrap_or_default(),
                    };
                    egui::ComboBox::from_id_salt("brar").width(200.0).selected_text(txt).show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.rarity, None, "(unchanged)");
                        for (k, v) in model::RARITIES {
                            ui.selectable_value(&mut d.rarity, Some(k.to_string()), if k.is_empty() { "(none)".to_string() } else { format!("{k} — {v}") });
                        }
                    });
                    ui.end_row();
                    ui.label("Set symbol image");
                    ui.horizontal(|ui| {
                        let t = match &d.symbol {
                            None => "(unchanged)".to_string(),
                            Some(s) if s.is_empty() => "(remove)".to_string(),
                            Some(s) => Path::new(s).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        };
                        ui.label(RichText::new(t).weak());
                        if ui.small_button("Choose…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "webp", "svg"]).pick_file() {
                                d.symbol = Some(p.to_string_lossy().into_owned());
                            }
                        }
                        if ui.small_button("Clear").clicked() {
                            d.symbol = Some(String::new());
                        }
                        if d.symbol.is_some() && ui.small_button("Keep").clicked() {
                            d.symbol = None;
                        }
                    });
                    ui.end_row();
                });
            });
            section(&mut cols[0], "Collector numbers", |ui| {
                ui.checkbox(&mut d.numbering, "Renumber the cards, in list order");
                ui.add_enabled_ui(d.numbering, |ui| {
                    egui::Grid::new("num").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label("Pattern");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut d.pattern).desired_width(130.0));
                            egui::ComboBox::from_id_salt("pat").width(24.0).selected_text("").show_ui(ui, |ui| {
                                for p in PATTERNS {
                                    ui.selectable_value(&mut d.pattern, p.to_string(), p);
                                }
                            });
                        });
                        ui.end_row();
                        ui.label("Digits");
                        ui.add(egui::DragValue::new(&mut d.digits).range(1..=5));
                        ui.end_row();
                        ui.label("Start at");
                        ui.add(egui::DragValue::new(&mut d.start).range(0..=999));
                        ui.end_row();
                    });
                    ui.label(RichText::new(format!("Example: {}", fmt_number(d, d.start, 100, "PRX"))).weak());
                });
            });
            section(&mut cols[1], "Frame and deck", |ui| {
                let decks = app.deck_names();
                egui::Grid::new("bframe").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    let looks: Vec<(String, String)> = [("normal", "Normal"), ("planeswalker", "Planeswalker"), ("saga", "Saga"), ("dungeon", "Dungeon")].iter().chain(crate::editor::OTHER_LOOKS.iter()).map(|(a, b)| (a.to_string(), b.to_string())).collect();
                    let colors: Vec<(String, String)> = model::COLORS.iter().map(|c| (c.to_string(), format!("{c} — {}", model::color_name(c)))).collect();
                    let skins: Vec<(String, String)> = render::SKINS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
                    let mut deck_opts: Vec<(String, String)> = decks.iter().map(|d| (d.clone(), d.clone())).collect();
                    deck_opts.push((String::new(), "No deck".into()));
                    for (label, val, opts, id) in [("Look", &mut d.look, looks, "blook"), ("Color", &mut d.color, colors, "bcol"), ("Frame art", &mut d.skin, skins, "bskin"), ("Deck", &mut d.deck, deck_opts, "bdeck")] {
                        ui.label(label);
                        let shown = match val {
                            None => "(unchanged)".to_string(),
                            Some(v) => opts.iter().find(|(k, _)| k == v).map(|(_, n)| n.clone()).unwrap_or_else(|| v.clone()),
                        };
                        egui::ComboBox::from_id_salt(id).width(150.0).selected_text(shown).show_ui(ui, |ui| {
                            ui.selectable_value(val, None, "(unchanged)");
                            for (k, n) in &opts {
                                ui.selectable_value(val, Some(k.clone()), n);
                            }
                        });
                        ui.end_row();
                    }
                });
            });
            section(&mut cols[1], "Options", |ui| {
                egui::Grid::new("tog").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    for (k, (_, label)) in TOGGLES.iter().enumerate() {
                        ui.label(*label);
                        let t = match d.toggles[k] {
                            None => "(unchanged)",
                            Some(true) => "On",
                            Some(false) => "Off",
                        };
                        egui::ComboBox::from_id_salt(("tg", k)).width(110.0).selected_text(t).show_ui(ui, |ui| {
                            ui.selectable_value(&mut d.toggles[k], None, "(unchanged)");
                            ui.selectable_value(&mut d.toggles[k], Some(true), "On");
                            ui.selectable_value(&mut d.toggles[k], Some(false), "Off");
                        });
                        ui.end_row();
                    }
                });
            });
        });
        ui.checkbox(&mut d.as_default, "Also use artist, set code, language and bottom-right text as defaults for new cards");
        ui.checkbox(&mut d.on_import, "…and for cards imported from Scryfall (replaces their real set code and language)");
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if primary(ui, "Apply", true) && apply_bulk(app, d) {
                close = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    open && !close
}

// ============================================================================= flavor helper
pub struct FlavorDlg {
    card_id: String,
    quote: bool,
    text: String,
    speaker: String,
    source: String,
    cache: Option<(String, f32)>,
}

pub fn open_flavor(app: &mut App) {
    let Some(i) = app.current_idx() else { return };
    let c = &app.project.cards[i];
    if c.is_planeswalker() {
        app.message("Flavor text", "Planeswalkers have no flavor text box.");
        return;
    }
    let mut d = FlavorDlg { card_id: c.id.clone(), quote: true, text: String::new(), speaker: String::new(), source: String::new(), cache: None };
    let t = c.flavor_text.trim();
    if !t.is_empty() {
        let lines: Vec<&str> = t.split('\n').collect();
        let last = lines.last().map(|l| l.trim_start()).unwrap_or("");
        if lines.len() >= 2 && (last.starts_with('—') || last.starts_with("--") || last.starts_with('-')) {
            let mut spk = last.trim_start_matches(['—', '-', ' ']).trim().to_string();
            if spk.ends_with(')') {
                if let Some(k) = spk.rfind('(') {
                    d.source = spk[k + 1..spk.len() - 1].trim().to_string();
                    spk = spk[..k].trim().to_string();
                }
            }
            d.speaker = spk;
            d.text = lines[..lines.len() - 1].join("\n").trim().trim_matches(['"', '“', '”']).to_string();
        } else {
            d.quote = false;
            d.text = t.to_string();
        }
    }
    app.dialogs.flavor = Some(d);
}

fn flavor_formatted(d: &FlavorDlg) -> String {
    let body = d.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !d.quote {
        return body;
    }
    let body = body.trim_matches(['"', '“', '”', ' ']);
    let mut out = format!("\"{body}\"");
    let spk = d.speaker.trim();
    if !spk.is_empty() {
        out += &format!("\n\u{2014}{spk}");
        let src = d.source.trim();
        if !src.is_empty() {
            out += &format!(" ({src})");
        }
    }
    out
}

fn flavor_ui(app: &mut App, ctx: &egui::Context, d: &mut FlavorDlg) -> bool {
    let mut open = true;
    let mut close = false;
    let Some(i) = app.idx(&d.card_id) else { return false };
    window(ctx, "Flavor text helper").open(&mut open).resizable(false).default_width(560.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.radio_value(&mut d.quote, true, "Quote (with speaker)");
            ui.radio_value(&mut d.quote, false, "Narration / description");
        });
        ui.add_space(6.0);
        egui::Grid::new("fl").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Text");
            ui.add(egui::TextEdit::multiline(&mut d.text).desired_rows(4).desired_width(420.0));
            ui.end_row();
            ui.label("Speaker");
            ui.add_enabled(d.quote, egui::TextEdit::singleline(&mut d.speaker).desired_width(300.0));
            ui.end_row();
            ui.label("Game (optional)");
            ui.add_enabled(d.quote, egui::TextEdit::singleline(&mut d.source).desired_width(300.0));
            ui.end_row();
            ui.label("");
            hint(ui, "Real cards don't name the game; leave it empty unless you want it printed.");
            ui.end_row();
        });
        ui.separator();
        let txt = flavor_formatted(d);
        let shown = if d.quote {
            let mut s = txt.replacen('"', "\u{201c}", 1);
            if let Some(k) = s.rfind('"') {
                s.replace_range(k..k + 1, "\u{201d}");
            }
            s
        } else {
            txt.clone()
        };
        ui.horizontal_top(|ui| {
            ui.label("Result");
            ui.add(egui::Label::new(RichText::new(&shown).italics()).wrap());
        });
        if !txt.trim().is_empty() {
            let ratio = match &d.cache {
                Some((t, r)) if *t == txt => *r,
                _ => {
                    let mut c = app.project.cards[i].clone();
                    c.flavor_text = txt.clone();
                    let r = render::text_scale(&c);
                    d.cache = Some((txt.clone(), r));
                    r
                }
            };
            let (msg, col) = if ratio >= 0.99 {
                ("✔ Fits at full size".to_string(), Color32::from_rgb(40, 160, 80))
            } else if ratio >= SMALL_TEXT {
                (format!("Fits, but the card text shrinks to {:.0}% of normal size", ratio * 100.0), Color32::from_rgb(200, 130, 20))
            } else {
                (format!("⚠ Too long: text shrinks to {:.0}%, hard to read once printed", ratio * 100.0), Color32::from_rgb(220, 60, 50))
            };
            ui.label(RichText::new(msg).color(col));
        }
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(RichText::new("Use this flavor text").strong())).clicked() {
                app.project.cards[i].flavor_text = txt.clone();
                app.changed();
                close = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    open && !close
}

// ============================================================================= simple actions
pub fn import_project(app: &mut App) {
    let Some(p) = rfd::FileDialog::new().add_filter("ProxyForge project", &["pfproj"]).pick_file() else { return };
    let other = match Project::load(&p) {
        Ok(o) => o,
        Err(e) => {
            app.message("Import", e);
            return;
        }
    };
    let n = other.cards.len();
    for c in &other.cards {
        let mut c = c.clone_new();
        for which in 0..2 {
            let val = if which == 0 { c.art_path.clone() } else { c.set_symbol_path.clone() };
            if val.is_empty() {
                continue;
            }
            let abs = other.resolve(&val);
            let stored = if abs.exists() { app.project.import_art(&abs) } else { val };
            if which == 0 {
                c.art_path = stored;
            } else {
                c.set_symbol_path = stored;
            }
        }
        app.project.cards.push(c);
    }
    app.changed();
    app.check_text_sizes();
    app.toast(format!("Imported {n} card(s) from {}.", p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()));
}

fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or("");
    let delim = [',', ';', '\t'].into_iter().max_by_key(|d| first.matches(*d).count()).unwrap_or(',');
    let mut rows = vec![];
    let mut row = vec![];
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(ch);
            }
        } else if ch == '"' && cell.is_empty() {
            quoted = true;
        } else if ch == delim {
            row.push(std::mem::take(&mut cell));
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            if row.iter().any(|c| !c.is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            cell.push(ch);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

pub fn import_csv(app: &mut App) {
    let Some(p) = rfd::FileDialog::new().add_filter("CSV / TSV", &["csv", "tsv", "txt"]).pick_file() else { return };
    let Ok(bytes) = std::fs::read(&p) else { return };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    let rows = parse_csv(text);
    if rows.len() < 2 {
        return;
    }
    let alias = |k: &str| -> String {
        let k = k.trim().to_lowercase();
        match k.as_str() {
            "proxy name" | "proxy" => "name".into(),
            "card" | "real card" | "original" | "real name" => "original_name".into(),
            "type" => "type_line".into(),
            "text" | "rules" => "rules_text".into(),
            "flavor" => "flavor_text".into(),
            "cost" => "mana_cost".into(),
            "qty" | "quantity" | "count" => "copies".into(),
            _ => k.replace(' ', "_"),
        }
    };
    let header: Vec<String> = rows[0].iter().map(|h| alias(h)).collect();
    let mut n = 0;
    for r in &rows[1..] {
        let mut c = app.defaults(Card::default(), false);
        for (k, val) in r.iter().enumerate() {
            let Some(key) = header.get(k) else { continue };
            if ["abilities", "crop", "id"].contains(&key.as_str()) {
                continue;
            }
            set_field(&mut c, key, val);
        }
        if c.name.is_empty() || c.name == "New Card" {
            c.name = if c.original_name.is_empty() { "New Card".into() } else { c.original_name.clone() };
        }
        app.project.cards.push(c);
        n += 1;
    }
    app.changed();
    app.check_text_sizes();
    app.toast(format!("Imported {n} card(s) from {}. Use Search > Fill current card to pull rules text.", p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()));
}

pub fn copy_to_project(app: &mut App) {
    let sel = app.selected_cards();
    if sel.is_empty() {
        app.message("Copy cards", "Select the cards to copy in the list first.");
        return;
    }
    let Some(p) = rfd::FileDialog::new().set_title("Copy to which project? (pick one, or type a new name)").add_filter("ProxyForge project", &["pfproj"]).save_file() else { return };
    let p = if p.extension().is_none() { p.with_extension("pfproj") } else { p };
    if let Some(cur) = &app.project.path {
        if cur.canonicalize().ok() == p.canonicalize().ok() && p.exists() {
            app.message("Copy cards", "That's the project you have open; use Duplicate instead.");
            return;
        }
    }
    let mut target = if p.exists() {
        match Project::load(&p) {
            Ok(t) => t,
            Err(e) => {
                app.message("Copy cards", e);
                return;
            }
        }
    } else {
        Project::default()
    };
    for c in &sel {
        let mut n = c.clone_new();
        if !n.art_path.is_empty() {
            n.art_path = app.project.resolve(&n.art_path).to_string_lossy().into_owned();
        }
        if !n.set_symbol_path.is_empty() {
            n.set_symbol_path = app.project.resolve(&n.set_symbol_path).to_string_lossy().into_owned();
        }
        target.cards.push(n);
    }
    match target.save(&p) {
        Ok(()) => {
            app.add_recent(&p);
            let name = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            app.message("Copy cards", format!("Copied {} card(s) to {name}.", sel.len()));
        }
        Err(e) => app.message("Copy cards", e),
    }
}

pub fn lookup_flavor(app: &mut App) {
    let cards: Vec<Card> = app.project.cards.iter().filter(|c| !c.scryfall_id.is_empty() || !c.original_name.is_empty()).cloned().collect();
    if cards.is_empty() {
        return;
    }
    spawn(app, "Looking up original flavor text on Scryfall…", 0, move |_| {
        let res = (|| -> Result<HashMap<String, String>, String> {
            let ids: Vec<String> = cards.iter().filter(|c| !c.scryfall_id.is_empty()).map(|c| c.scryfall_id.clone()).collect();
            let found = scryfall::by_ids(&ids)?;
            let names: Vec<scryfall::DeckEntry> = cards
                .iter()
                .filter(|c| c.scryfall_id.is_empty() && !c.original_name.is_empty())
                .map(|c| scryfall::DeckEntry { qty: 1, name: c.original_name.clone(), set: String::new(), number: String::new(), proxy: String::new(), line: 0, commander: false, category: String::new() })
                .collect();
            let mut by_name = HashMap::new();
            if !names.is_empty() {
                for (_, sc) in scryfall::collection(&names)?.0 {
                    by_name.insert(sc["name"].as_str().unwrap_or("").to_lowercase(), sc);
                }
            }
            let mut out = HashMap::new();
            for c in &cards {
                if let Some(sc) = found.get(&c.scryfall_id).or_else(|| by_name.get(&c.original_name.to_lowercase())) {
                    out.insert(c.id.clone(), scryfall::face_flavor(sc, c.face as usize));
                }
            }
            Ok(out)
        })();
        JobResult::Flavors(res)
    });
}

// ============================================================================= confirmations
fn ago(p: &Path) -> String {
    let secs = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(0);
    match secs {
        0..=89 => "just now".into(),
        90..=5399 => format!("{} minutes ago", (secs + 30) / 60),
        5400..=172_799 => format!("{} hours ago", (secs + 1800) / 3600),
        _ => format!("{} days ago", secs / 86400),
    }
}

fn confirm_ui(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.confirm.take() else { return };
    let mut keep = true;
    let modal = egui::Modal::new(egui::Id::new("confirm")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        let row = |ui: &mut egui::Ui, f: &mut dyn FnMut(&mut egui::Ui)| {
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| f(ui));
        };
        match &c {
            Confirm::Message(title, body) => {
                ui.heading(title);
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    ui.add(egui::Label::new(body.as_str()).wrap());
                });
                row(ui, &mut |ui| {
                    if primary(ui, "OK", true) || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        keep = false;
                    }
                });
            }
            Confirm::Opened(msg, path) => {
                ui.heading("Export");
                ui.add_space(6.0);
                ui.label(format!("{msg}\n\nOpen it now?"));
                let path = path.clone();
                row(ui, &mut |ui| {
                    if primary(ui, "Open", true) {
                        open_path(&path);
                        keep = false;
                    }
                    if ui.button("Close").clicked() {
                        keep = false;
                    }
                });
            }
            Confirm::DeleteMany(n) => {
                ui.heading("Delete cards");
                ui.label(format!("Delete {n} cards?"));
                row(ui, &mut |ui| {
                    if primary(ui, "Delete", true) {
                        app.delete_selected(true);
                        keep = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            }
            Confirm::SmallTextExport(lines) => {
                ui.heading("Small text");
                let mut s = format!("The rules text of {} card(s) had to shrink a lot and may be hard to read once printed:\n\n", lines.len());
                s += &lines.iter().take(15).cloned().collect::<Vec<_>>().join("\n");
                if lines.len() > 15 {
                    s += &format!("\n…and {} more", lines.len() - 15);
                }
                s += "\n\nThey are marked ⚠ in the list. Export anyway?";
                ui.label(s);
                row(ui, &mut |ui| {
                    if primary(ui, "Export anyway", true) {
                        open_export_now(app);
                        keep = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            }
            Confirm::Unsaved(then) => {
                ui.heading("Unsaved changes");
                ui.label("Save your changes first?");
                let then = then.clone();
                row(ui, &mut |ui| {
                    if primary(ui, "Save", true) {
                        keep = false;
                        if app.save() {
                            app.after(then.clone());
                        }
                    }
                    if ui.button("Don't save").clicked() {
                        keep = false;
                        let _ = std::fs::remove_file(app.autosave_path(None));
                        app.dirty = false;
                        app.after(then.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            }
            Confirm::Recovery { auto, project } => {
                ui.heading("Recover unsaved work");
                ui.label(format!("ProxyForge closed without saving changes (last autosave: {}).\n\nRestore those changes?", ago(auto)));
                let (auto, project) = (auto.clone(), project.clone());
                row(ui, &mut |ui| {
                    if primary(ui, "Restore", true) {
                        keep = false;
                        match Project::load(&auto) {
                            Ok(mut rec) => {
                                rec.path = project.clone();
                                app.project = rec;
                                app.loaded();
                                app.dirty = true;
                            }
                            Err(e) => app.message("Recover", format!("Could not read the autosave:\n{e}")),
                        }
                    }
                    if ui.button("Discard").clicked() {
                        let _ = std::fs::remove_file(&auto);
                        keep = false;
                    }
                });
            }
        }
    });
    if modal.should_close() && !matches!(c, Confirm::Unsaved(_) | Confirm::Recovery { .. }) {
        keep = false;
    }
    if keep && app.confirm.is_none() {
        app.confirm = Some(c);
    }
}

pub fn show_all(app: &mut App, ctx: &egui::Context) {
    if let Some(mut d) = app.dialogs.crop.take() {
        if crop_ui(app, ctx, &mut d) {
            app.dialogs.crop = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.search.take() {
        if search_ui(app, ctx, &mut d) {
            app.dialogs.search = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.decklist.take() {
        if decklist_ui(app, ctx, &mut d) {
            app.dialogs.decklist = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.tokens.take() {
        if tokens_ui(app, ctx, &mut d) {
            app.dialogs.tokens = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.export.take() {
        if export_ui(app, ctx, &mut d) {
            app.dialogs.export = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.pages.take() {
        if pages_ui(ctx, &mut d) {
            app.dialogs.pages = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.bulk_art.take() {
        if bulk_art_ui(app, ctx, &mut d) {
            app.dialogs.bulk_art = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.bulk_edit.take() {
        if bulk_edit_ui(app, ctx, &mut d) {
            app.dialogs.bulk_edit = Some(d);
        }
    }
    if let Some(mut d) = app.dialogs.flavor.take() {
        if flavor_ui(app, ctx, &mut d) {
            app.dialogs.flavor = Some(d);
        }
    }
    confirm_ui(app, ctx);
    // toast
    if let Some(t) = app.toast.as_ref().filter(|t| !t.undo) {
        let txt = t.text.clone();
        egui::Area::new(egui::Id::new("toast")).anchor(Align2::CENTER_BOTTOM, [0.0, -44.0]).interactable(false).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).corner_radius(8).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.label(txt);
            });
        });
    }
    let _ = AfterConfirm::Quit;
}

/// Color button plus hex field for a sheet color.
fn sheet_color(ui: &mut egui::Ui, hex: &mut String, default: [u8; 3], tip: &str) {
    let mut rgb = crate::model::parse_hex(hex).unwrap_or(default);
    if ui.color_edit_button_srgb(&mut rgb).on_hover_text(tip).changed() {
        *hex = crate::model::to_hex(rgb);
    }
    let mut h = hex.clone();
    if ui.add(egui::TextEdit::singleline(&mut h).desired_width(62.0).font(egui::TextStyle::Monospace)).changed() {
        *hex = h;
    }
}
