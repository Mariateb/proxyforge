//! Main window: state, background work, menus, card list, preview.

use crate::dialogs::{self, Dialogs};
use crate::editor;
use crate::model::{self, Card, Project, config_dir};
use crate::render::{self, Corners, Opts};
use crate::{scryfall, updater, util};
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, RichText, Sense, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const PREVIEW_SCALE: f32 = 1.3;
pub const SMALL_TEXT: f32 = 0.68;
const AUTOSAVE: Duration = Duration::from_secs(60);

// ---- background work --------------------------------------------------------------------
pub enum JobResult {
    Imported { cards: Vec<Card>, missing: Vec<String>, builtin: Vec<String> },
    ArtDownloaded { card_id: String, path: Result<PathBuf, String>, artist: String },
    Exported(Result<(String, PathBuf), String>),
    Pages(Vec<crate::export::PreviewPage>, usize),
    Flavors(Result<HashMap<String, String>, String>),
    TextSizes(Vec<(String, f32)>),
    Search(Result<(Vec<serde_json::Value>, bool, u64), String>, bool),
    Thumb(String, Result<Vec<u8>, String>),
    FillCard(Result<(serde_json::Value, Option<serde_json::Value>), String>, bool, bool),
    Message(String),
}

pub struct Job {
    pub label: String,
    pub done: Arc<AtomicUsize>,
    pub total: usize,
    pub rx: Receiver<JobResult>,
}

struct PreviewJob {
    seq: u64,
    card: Card,
    opts: Opts,
}
struct PreviewDone {
    seq: u64,
    id: String,
    w: usize,
    h: usize,
    rgba: Vec<u8>,
    ratio: f32,
}

pub struct Toast {
    pub text: String,
    pub until: Instant,
    /// Show an Undo button with it.
    pub undo: bool,
}

pub enum Confirm {
    Unsaved(AfterConfirm),
    Recovery { auto: PathBuf, project: Option<PathBuf> },
    SmallTextExport(Vec<String>),
    Message(String, String),
    Opened(String, PathBuf),
    DeleteMany(usize),
}

#[derive(Clone)]
pub enum AfterConfirm {
    NewProject,
    Open(PathBuf),
    Quit,
}

pub struct App {
    pub project: Project,
    pub current: Option<String>,
    pub selected: Vec<String>,
    pub anchor: Option<usize>,
    pub dirty: bool,
    pub tab: editor::Tab,
    pub filter: String,
    pub progress_filter: String,
    pub type_filter: String,
    pub small_text: HashMap<String, f32>,
    pub art_exists: HashMap<String, (String, bool)>,
    pub status: String,
    pub toast: Option<Toast>,
    pub jobs: Vec<Job>,
    pub dialogs: Dialogs,
    pub confirm: Option<Confirm>,
    pub dark: bool,
    pub editor: editor::EditorState,
    pub ctx: Option<egui::Context>,
    // preview
    preview_tx: Sender<PreviewJob>,
    preview_rx: Receiver<PreviewDone>,
    preview_gen: u64,
    preview_key: String,
    pub preview_tex: Option<egui::TextureHandle>,
    preview_shown_for: String,
    pub drag_crop: Option<model::Crop>,
    // undo
    history: Vec<(String, Option<String>)>,
    hpos: usize,
    last_change: Option<Instant>,
    // autosave
    last_autosave: Instant,
    title: String,
    allow_close: bool,
    // help & updates
    /// Deck shown in the list (None = all cards).
    pub deck: Option<String>,
    deck_rename: Option<(String, String)>,
    pub tools: crate::tools::Tools,
    /// Fingerprints of the cards in the PDF being saved; stored once it succeeds.
    pub pending_printed: Vec<(String, String)>,
    /// Saved card style presets (shared by all projects).
    pub presets: Vec<(String, serde_json::Value)>,
    pub viewer: Option<crate::qol::Viewer>,
    pub palette: Option<crate::qol::Palette>,
    pub precon: Option<crate::precons::PreconDlg>,
    pub token_dlg: Option<crate::tokens::TokenDlg>,
    pub style_clip: Option<serde_json::Value>,
    /// Cards opened lately, newest first.
    pub recent_cards: Vec<String>,
    /// Card list sorted by a column (view only): (column, ascending).
    list_sort: Option<(u8, bool)>,
    drag_row: Option<String>,
    /// category being renamed in the card list: (old name, text typed, focus asked)
    cat_rename: Option<(String, String, bool)>,
    pub help_open: bool,
    pub help_topic: usize,
    auto_update: bool,
    update_check: Option<(Receiver<Result<Option<updater::UpdateInfo>, String>>, bool)>,
    update_avail: Option<updater::UpdateInfo>,
    update_hidden: bool,
    update_dl: Option<(Receiver<Result<PathBuf, String>>, Arc<AtomicU64>, u64)>,
}

pub fn prefs() -> serde_json::Value {
    std::fs::read_to_string(config_dir().join("settings.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(serde_json::json!({}))
}

pub fn save_pref(key: &str, val: serde_json::Value) {
    let mut p = prefs();
    p[key] = val;
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(config_dir().join("settings.json"), p.to_string());
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let accent = if dark { Color32::from_rgb(90, 160, 255) } else { Color32::from_rgb(0, 95, 184) };
    v.selection.bg_fill = accent.linear_multiply(if dark { 0.55 } else { 0.35 });
    v.hyperlink_color = accent;
    v.widgets.hovered.corner_radius = 6.into();
    v.widgets.inactive.corner_radius = 6.into();
    v.widgets.active.corner_radius = 6.into();
    v.window_corner_radius = 10.into();
    if dark {
        v.extreme_bg_color = Color32::from_gray(24);
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_gray(70));
    } else {
        v.panel_fill = Color32::from_rgb(244, 244, 242);
        v.window_fill = Color32::from_rgb(250, 250, 249);
        v.extreme_bg_color = Color32::from_rgb(236, 236, 233);
        v.faint_bg_color = Color32::from_rgb(238, 238, 236);
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_gray(178));
    }
    // Pin the theme so the OS light/dark setting can't override the user's choice.
    let theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.window_margin = egui::Margin::same(12);
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
    });
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> App {
        let ctx = cc.egui_ctx.clone();
        let dark = prefs()["theme"].as_str() == Some("dark");
        apply_theme(&ctx, dark);
        if let Some(z) = prefs()["zoom"].as_f64() {
            ctx.set_zoom_factor(z as f32);
        }
        // preview worker: renders the latest requested card, off the UI thread
        let (tx, jrx) = channel::<PreviewJob>();
        let (dtx, rx) = channel::<PreviewDone>();
        let wctx = ctx.clone();
        std::thread::spawn(move || {
            while let Ok(mut job) = jrx.recv() {
                while let Ok(newer) = jrx.try_recv() {
                    job = newer; // skip stale requests
                }
                let r = render::render(&job.card, &job.opts);
                let (w, h) = (r.img.width() as usize, r.img.height() as usize);
                let _ = dtx.send(PreviewDone { seq: job.seq, id: job.card.id.clone(), w, h, rgba: r.img.data().to_vec(), ratio: r.text_ratio });
                wctx.request_repaint();
            }
        });
        let mut app = App {
            project: Project::default(),
            current: None,
            selected: vec![],
            anchor: None,
            dirty: false,
            tab: match prefs()["tab"].as_str() {
                Some("art") => editor::Tab::Art,
                Some("details") => editor::Tab::Details,
                _ => editor::Tab::Card,
            },
            filter: String::new(),
            progress_filter: "All cards".into(),
            type_filter: "All types".into(),
            small_text: HashMap::new(),
            art_exists: HashMap::new(),
            status: "Ready".into(),
            toast: None,
            jobs: vec![],
            dialogs: Dialogs::default(),
            confirm: None,
            dark,
            editor: editor::EditorState::default(),
            ctx: Some(ctx.clone()),
            preview_tx: tx,
            preview_rx: rx,
            preview_gen: 0,
            preview_key: String::new(),
            preview_tex: None,
            preview_shown_for: String::new(),
            drag_crop: None,
            history: vec![],
            hpos: 0,
            last_change: None,
            last_autosave: Instant::now(),
            title: String::new(),
            allow_close: false,
            deck: None,
            deck_rename: None,
            tools: Default::default(),
            pending_printed: vec![],
            presets: crate::tools::load_presets(),
            viewer: None,
            palette: None,
            precon: None,
            token_dlg: None,
            style_clip: None,
            recent_cards: vec![],
            list_sort: None,
            drag_row: None,
            cat_rename: None,
            help_open: false,
            help_topic: 0,
            auto_update: prefs()["update_check"].as_bool().unwrap_or(true),
            update_check: None,
            update_avail: None,
            update_hidden: false,
            update_dl: None,
        };
        updater::cleanup();
        if app.auto_update {
            app.check_updates(false);
        }
        match path {
            Some(p) => app.open_project(&p),
            None => {
                app.loaded();
                let auto = app.autosave_path(None);
                if auto.exists() {
                    app.confirm = Some(Confirm::Recovery { auto, project: None });
                }
            }
        }
        app
    }

    // ---- updates ------------------------------------------------------------------------
    pub fn check_updates(&mut self, manual: bool) {
        if self.update_check.is_some() || self.update_dl.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(updater::check());
        });
        self.update_check = Some((rx, manual));
        if manual {
            self.toast("Checking for updates…");
        }
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        if let Some((rx, manual)) = &self.update_check {
            let manual = *manual;
            match rx.try_recv() {
                Ok(r) => {
                    self.update_check = None;
                    match r {
                        Ok(Some(info)) => {
                            self.update_avail = Some(info);
                            self.update_hidden = false;
                        }
                        Ok(None) if manual => self.message("Updates", format!("You have the latest version ({}).", env!("CARGO_PKG_VERSION"))),
                        Err(e) if manual => self.message("Updates", format!("Couldn't check for updates.\n{e}")),
                        _ => {}
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(300)),
                Err(_) => self.update_check = None,
            }
        }
        if let Some((rx, _, _)) = &self.update_dl {
            match rx.try_recv() {
                Ok(r) => {
                    self.update_dl = None;
                    match r.and_then(|exe| updater::restart(&exe)) {
                        Ok(()) => {
                            self.dirty = false;
                            self.allow_close = true;
                            ctx.request_repaint();
                        }
                        Err(e) => self.message("Update", e),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
                Err(_) => self.update_dl = None,
            }
        }
    }

    fn start_update(&mut self) {
        let Some(info) = self.update_avail.clone() else { return };
        if self.dirty && !self.project.cards.is_empty() && !self.save() {
            self.toast("Update cancelled: the project wasn't saved.");
            return;
        }
        let (tx, rx) = channel();
        let done = Arc::new(AtomicU64::new(0));
        let d2 = done.clone();
        std::thread::spawn(move || {
            let _ = tx.send(updater::install(&info, d2));
        });
        let size = self.update_avail.as_ref().map(|i| i.size).unwrap_or(0);
        self.update_dl = Some((rx, done, size));
    }

    fn update_bar(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.update_avail.clone() else { return };
        ui.horizontal(|ui| {
            if let Some((_, done, size)) = &self.update_dl {
                let got = done.load(Ordering::Relaxed);
                ui.label(format!("Downloading ProxyForge {}…", info.version));
                let frac = if *size > 0 { got as f32 / *size as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(frac).desired_width(220.0).text(format!("{:.1} / {:.1} MB", got as f64 / 1e6, *size as f64 / 1e6)));
                return;
            }
            ui.label(egui::RichText::new(format!("⬆ ProxyForge {} is available", info.version)).strong());
            ui.weak(format!("(you have {})", env!("CARGO_PKG_VERSION")));
            if ui.button("Update now").on_hover_text("Saves your project, downloads the new version and restarts").clicked() {
                self.start_update();
            }
            let notes = if info.notes.is_empty() { "See the release page for details.".to_string() } else { info.notes.clone() };
            if ui.button("What's new").clicked() {
                self.message(&format!("What's new in {}", info.version), notes);
            }
            if ui.button("Later").clicked() {
                self.update_hidden = true;
            }
        });
    }

    // ---- small helpers ----------------------------------------------------------------
    pub fn toast(&mut self, t: impl Into<String>) {
        let t = t.into();
        self.status = t.clone();
        self.toast = Some(Toast { text: t, until: Instant::now() + Duration::from_secs(4), undo: false });
    }

    /// A message with an Undo button, after changes that are easy to regret.
    pub fn toast_undo(&mut self, t: impl Into<String>) {
        let t = t.into();
        self.status = t.clone();
        self.toast = Some(Toast { text: t, until: Instant::now() + Duration::from_secs(7), undo: true });
    }

    pub fn select_all(&mut self) {
        self.selected = self.project.cards.iter().filter(|c| self.in_view(c)).map(|c| c.id.clone()).collect();
        if self.current.is_none() {
            self.current = self.selected.first().cloned();
        }
        let n = self.selected.len();
        self.toast(format!("{n} card(s) selected."));
    }

    pub fn copy_style(&mut self) {
        if let Some(i) = self.current_idx() {
            self.style_clip = Some(crate::tools::preset_from(&self.project.cards[i]));
            self.toast("Style copied. Select cards and use Paste style (Ctrl+Shift+V).");
        }
    }

    pub fn paste_style(&mut self) {
        let Some(p) = self.style_clip.clone() else {
            self.toast("Copy a card's style first (Ctrl+Shift+C).");
            return;
        };
        let ids = if self.selected.is_empty() { self.current.clone().into_iter().collect() } else { self.selected.clone() };
        for c in self.project.cards.iter_mut().filter(|c| ids.contains(&c.id)) {
            crate::tools::apply_preset(c, &p);
        }
        self.changed();
        self.toast_undo(format!("Style pasted on {} card(s).", ids.len()));
    }

    pub fn add_copies(&mut self, d: i64) {
        let ids = self.selected.clone();
        for c in self.project.cards.iter_mut().filter(|c| ids.contains(&c.id) && !c.back_only) {
            c.copies = (c.copies + d).clamp(0, 99);
        }
        self.changed();
    }

    pub fn message(&mut self, title: &str, body: impl Into<String>) {
        self.confirm = Some(Confirm::Message(title.into(), body.into()));
    }

    pub fn idx(&self, id: &str) -> Option<usize> {
        self.project.cards.iter().position(|c| c.id == id)
    }

    pub fn current_idx(&self) -> Option<usize> {
        self.current.as_deref().and_then(|id| self.idx(id))
    }

    // ------------------------------------------------------------------ categories
    /// Category names in list order: the saved order, then any others in card order.
    pub fn category_order(&self) -> Vec<String> {
        let mut out: Vec<String> = self.project.settings.categories.iter().filter(|c| !c.is_empty()).cloned().collect();
        for c in &self.project.cards {
            if !c.category.is_empty() && !out.contains(&c.category) {
                out.push(c.category.clone());
            }
        }
        out
    }

    /// Store the current order (so empty categories and the order survive).
    fn keep_category_order(&mut self) {
        self.project.settings.categories = self.category_order();
    }

    pub fn set_category(&mut self, ids: &[String], name: &str) {
        self.keep_category_order();
        if !name.is_empty() && !self.project.settings.categories.iter().any(|c| c == name) {
            self.project.settings.categories.push(name.to_string());
        }
        for c in self.project.cards.iter_mut() {
            if ids.contains(&c.id) {
                c.category = name.to_string();
            }
        }
        self.changed();
    }

    /// A new, empty category with a free name; the list starts renaming it.
    pub fn new_category(&mut self) -> String {
        let have = self.category_order();
        let mut name = "New category".to_string();
        let mut n = 2;
        while have.contains(&name) {
            name = format!("New category {n}");
            n += 1;
        }
        self.keep_category_order();
        self.project.settings.categories.push(name.clone());
        self.dirty = true;
        self.cat_rename = Some((name.clone(), name.clone(), false));
        name
    }

    pub fn rename_category(&mut self, old: &str, new: &str) {
        let new = new.trim();
        if new.is_empty() || new == old {
            return;
        }
        self.keep_category_order();
        let merge = self.project.settings.categories.iter().any(|c| c == new);
        if merge {
            self.project.settings.categories.retain(|c| c != old);
        } else {
            for c in self.project.settings.categories.iter_mut() {
                if c == old {
                    *c = new.to_string();
                }
            }
        }
        let col = &mut self.project.settings.collapsed;
        if col.iter().any(|c| c == old) {
            col.retain(|c| c != old);
            if !col.iter().any(|c| c == new) {
                col.push(new.to_string());
            }
        }
        for c in self.project.cards.iter_mut() {
            if c.category == old {
                c.category = new.to_string();
            }
        }
        self.changed();
        self.toast(if merge { format!("Moved the cards of \"{old}\" into \"{new}\".") } else { format!("Renamed to \"{new}\".") });
    }

    /// Remove a category; its cards stay, without a category.
    pub fn delete_category(&mut self, name: &str) {
        self.keep_category_order();
        self.project.settings.categories.retain(|c| c != name);
        self.project.settings.collapsed.retain(|c| c != name);
        for c in self.project.cards.iter_mut() {
            if c.category == name {
                c.category.clear();
            }
        }
        self.changed();
    }

    pub fn move_category(&mut self, name: &str, by: i64) {
        self.keep_category_order();
        let v = &mut self.project.settings.categories;
        if let Some(i) = v.iter().position(|c| c == name) {
            let j = (i as i64 + by).clamp(0, v.len() as i64 - 1) as usize;
            let x = v.remove(i);
            v.insert(j, x);
            self.dirty = true;
        }
    }

    pub fn toggle_category(&mut self, name: &str) {
        let col = &mut self.project.settings.collapsed;
        if col.iter().any(|c| c == name) {
            col.retain(|c| c != name);
        } else {
            col.push(name.to_string());
        }
        self.dirty = true;
    }

    pub fn fold_all(&mut self, fold: bool) {
        self.project.settings.collapsed.clear();
        if fold {
            let mut all = self.category_order();
            all.push(String::new());
            self.project.settings.collapsed = all;
        }
        self.dirty = true;
    }

    /// Add finished cards (imports, built-in tokens) to the project and select the first.
    pub fn add_cards(&mut self, cards: Vec<Card>) {
        let first = cards.first().map(|c| c.id.clone());
        for c in cards {
            if !c.deck.is_empty() && !self.project.settings.decks.contains(&c.deck) {
                self.project.settings.decks.push(c.deck.clone());
            }
            if !c.category.is_empty() && !self.project.settings.categories.contains(&c.category) {
                self.keep_category_order();
                self.project.settings.categories.push(c.category.clone());
            }
            let mut c = self.defaults(c, true);
            if !c.art_path.is_empty() {
                c.art_path = self.project.import_art(Path::new(&c.art_path));
            }
            self.project.cards.push(c);
        }
        if let Some(f) = first {
            self.select(&f);
        }
        self.changed();
        self.check_text_sizes();
    }

    pub fn select(&mut self, id: &str) {
        // a card picked from elsewhere (palette, recent, arrows) opens its folded category
        if let Some(cat) = self.project.cards.iter().find(|c| c.id == id).map(|c| c.category.clone()) {
            if self.project.settings.collapsed.contains(&cat) {
                self.project.settings.collapsed.retain(|x| *x != cat);
                self.dirty = true;
            }
        }
        self.recent_cards.retain(|x| x != id);
        self.recent_cards.insert(0, id.to_string());
        self.recent_cards.truncate(12);
        self.current = Some(id.to_string());
        self.selected = vec![id.to_string()];
        self.anchor = self.idx(id);
        self.editor.scroll_to = Some(id.to_string());
    }

    pub fn selected_cards(&self) -> Vec<Card> {
        self.project.cards.iter().filter(|c| self.selected.contains(&c.id)).cloned().collect()
    }

    pub fn art_folder(&self) -> PathBuf {
        match self.project.folder() {
            Some(f) => f.join("art"),
            None => std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default().join("ProxyForge art"),
        }
    }

    pub fn defaults(&self, mut c: Card, imported: bool) -> Card {
        let st = &self.project.settings;
        if !st.default_artist.is_empty() && (c.artist.is_empty() || (imported && st.defaults_on_import)) {
            c.artist = st.default_artist.clone();
        }
        if c.deck.is_empty() {
            if let Some(d) = &self.deck {
                c.deck = d.clone();
            }
        }
        if !imported || st.defaults_on_import {
            if !st.default_set_code.is_empty() {
                c.set_code = st.default_set_code.clone();
            }
            if !st.default_language.is_empty() {
                c.language = st.default_language.clone();
            }
            if !st.default_copyright.is_empty() {
                c.copyright = st.default_copyright.clone();
            }
        }
        c
    }

    pub fn art_exists(&mut self, c: &Card) -> bool {
        if let Some((p, e)) = self.art_exists.get(&c.id) {
            if *p == c.art_path {
                return *e;
            }
        }
        let e = !c.art_path.is_empty() && self.project.resolve(&c.art_path).exists();
        self.art_exists.insert(c.id.clone(), (c.art_path.clone(), e));
        e
    }

    /// Is the card in the deck shown in the list?
    pub fn in_view(&self, c: &Card) -> bool {
        match &self.deck {
            None => true,
            Some(d) => &c.deck == d,
        }
    }

    /// The cards the "All cards" export prints: the shown deck, plus back faces they use.
    pub fn view_cards(&self) -> Vec<Card> {
        let mut v: Vec<Card> = self.project.cards.iter().filter(|c| self.in_view(c)).cloned().collect();
        let extra: Vec<Card> = v.iter().filter_map(|c| crate::export::back_face(&self.project, c).cloned()).filter(|b| !v.iter().any(|x| x.id == b.id)).collect();
        v.extend(extra);
        v
    }

    pub fn deck_names(&self) -> Vec<String> {
        let mut v = self.project.settings.decks.clone();
        for c in &self.project.cards {
            if !c.deck.is_empty() && !v.contains(&c.deck) {
                v.push(c.deck.clone());
            }
        }
        v
    }

    pub fn issues(&mut self, c: &Card) -> util::Issues {
        let art = self.art_exists(c);
        util::issues(c, art, self.small_text.contains_key(&c.id))
    }

    // ---- change tracking / undo -------------------------------------------------------------
    pub fn changed(&mut self) {
        self.dirty = true;
        self.last_change = Some(Instant::now());
    }

    fn reset_history(&mut self) {
        self.history = vec![(self.project.cards_json(), self.current.clone())];
        self.hpos = 0;
        self.last_change = None;
    }

    fn snapshot(&mut self) {
        self.last_change = None;
        let st = self.project.cards_json();
        if self.history.get(self.hpos).map(|h| h.0 == st).unwrap_or(false) {
            return;
        }
        self.history.truncate(self.hpos + 1);
        self.history.push((st, self.current.clone()));
        if self.history.len() > 300 {
            self.history.remove(0);
        }
        self.hpos = self.history.len() - 1;
    }

    pub fn undo(&mut self) {
        if self.last_change.is_some() {
            self.snapshot();
        }
        if self.hpos == 0 {
            self.toast("Nothing to undo.");
            return;
        }
        let focus = self.history[self.hpos].1.clone();
        self.hpos -= 1;
        self.restore(focus);
        self.toast("Undone.");
    }

    pub fn redo(&mut self) {
        if self.last_change.is_some() {
            self.snapshot();
        }
        if self.hpos + 1 >= self.history.len() {
            self.toast("Nothing to redo.");
            return;
        }
        self.hpos += 1;
        let focus = self.history[self.hpos].1.clone();
        self.restore(focus);
        self.toast("Redone.");
    }

    fn restore(&mut self, focus: Option<String>) {
        if let Ok(cards) = serde_json::from_str::<Vec<Card>>(&self.history[self.hpos].0) {
            self.project.cards = cards;
            self.dirty = true;
            let target = focus.filter(|f| self.idx(f).is_some()).or_else(|| self.current.clone().filter(|c| self.idx(c).is_some()));
            match target {
                Some(t) => self.select(&t),
                None => {
                    self.current = None;
                    self.selected.clear();
                }
            }
        }
    }

    // ---- project ------------------------------------------------------------------------------
    pub fn loaded(&mut self) {
        self.small_text.clear();
        self.art_exists.clear();
        self.editor.forget_dims();
        self.preview_key.clear();
        self.current = self.project.cards.first().map(|c| c.id.clone());
        self.selected = self.current.iter().cloned().collect();
        self.reset_history();
        self.check_text_sizes();
    }

    pub fn check_text_sizes(&mut self) {
        let cards = self.project.cards.clone();
        let (tx, rx) = channel();
        let done = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            use rayon::prelude::*;
            let v: Vec<(String, f32)> = cards.par_iter().map(|c| (c.id.clone(), render::text_scale(c))).collect();
            let _ = tx.send(JobResult::TextSizes(v));
        });
        self.jobs.push(Job { label: String::new(), done, total: 0, rx });
    }

    pub fn autosave_path(&self, project: Option<&Path>) -> PathBuf {
        match project.or(self.project.path.as_deref()) {
            Some(p) => {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                p.with_file_name(format!(".{name}.autosave"))
            }
            None => config_dir().join("untitled.autosave.pfproj"),
        }
    }

    pub fn open_project(&mut self, p: &Path) {
        match Project::load(p) {
            Ok(pr) => {
                self.project = pr;
                self.dirty = false;
                self.loaded();
                self.add_recent(p);
                self.toast(format!("Opened {}", p.display()));
                let auto = self.autosave_path(Some(p));
                if auto.exists() {
                    let newer = match (std::fs::metadata(&auto).and_then(|m| m.modified()), std::fs::metadata(p).and_then(|m| m.modified())) {
                        (Ok(a), Ok(b)) => a > b,
                        _ => true,
                    };
                    if newer {
                        self.confirm = Some(Confirm::Recovery { auto, project: Some(p.to_path_buf()) });
                    } else {
                        let _ = std::fs::remove_file(auto);
                    }
                }
            }
            Err(e) => self.message("Open", format!("Could not open the project:\n{e}")),
        }
    }

    pub fn new_project(&mut self) {
        self.project = Project::default();
        self.dirty = false;
        self.loaded();
    }

    pub fn save(&mut self) -> bool {
        match self.project.path.clone() {
            None => self.save_as(),
            Some(p) => self.save_to(&p),
        }
    }

    pub fn save_as(&mut self) -> bool {
        let Some(p) = rfd::FileDialog::new().add_filter("ProxyForge project", &["pfproj"]).set_file_name("My proxies.pfproj").save_file() else {
            return false;
        };
        let p = if p.extension().is_none() { p.with_extension("pfproj") } else { p };
        let old = self.autosave_path(None);
        let ok = self.save_to(&p);
        if ok {
            let _ = std::fs::remove_file(old);
        }
        ok
    }

    fn save_to(&mut self, p: &Path) -> bool {
        crate::qol::backup_before_save(p);
        match self.project.save(p) {
            Ok(()) => {
                let _ = std::fs::remove_file(self.autosave_path(None));
                self.dirty = false;
                self.art_exists.clear();
                self.add_recent(p);
                self.toast(format!("Saved {}", p.display()));
                true
            }
            Err(e) => {
                self.message("Save", e);
                false
            }
        }
    }

    pub fn recent(&self) -> Vec<PathBuf> {
        std::fs::read_to_string(config_dir().join("recent.json")).ok().and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok()).unwrap_or_default().into_iter().map(PathBuf::from).collect()
    }

    pub fn add_recent(&self, p: &Path) {
        let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let mut v: Vec<PathBuf> = self.recent().into_iter().filter(|x| *x != p).collect();
        v.insert(0, p);
        v.truncate(10);
        let s: Vec<String> = v.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(config_dir().join("recent.json"), serde_json::to_string(&s).unwrap_or_default());
    }

    /// Run `f` now, or after asking to save unsaved changes.
    pub fn guard(&mut self, then: AfterConfirm) {
        if self.dirty && !self.project.cards.is_empty() {
            self.confirm = Some(Confirm::Unsaved(then));
        } else {
            self.after(then);
        }
    }

    pub fn after(&mut self, then: AfterConfirm) {
        match then {
            AfterConfirm::NewProject => self.new_project(),
            AfterConfirm::Open(p) => self.open_project(&p),
            AfterConfirm::Quit => self.allow_close = true,
        }
    }

    pub fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("ProxyForge project", &["pfproj"]).pick_file() {
            self.guard(AfterConfirm::Open(p));
        }
    }

    // ---- card operations ------------------------------------------------------------------------
    pub fn add_card(&mut self, c: Card) {
        let pos = self.current_idx().map(|i| i + 1).unwrap_or(self.project.cards.len());
        let id = c.id.clone();
        self.project.cards.insert(pos, c);
        self.select(&id);
        self.changed();
    }

    pub fn new_card(&mut self) {
        let c = self.defaults(Card::default(), false);
        self.add_card(c);
        self.tab = editor::Tab::Card;
    }

    pub fn duplicate(&mut self) {
        if let Some(i) = self.current_idx() {
            let c = self.project.cards[i].clone_new();
            self.add_card(c);
        }
    }

    pub fn delete_selected(&mut self, confirmed: bool) {
        if self.selected.is_empty() {
            return;
        }
        if self.selected.len() > 1 && !confirmed {
            self.confirm = Some(Confirm::DeleteMany(self.selected.len()));
            return;
        }
        let first = self.project.cards.iter().position(|c| self.selected.contains(&c.id)).unwrap_or(0);
        let sel = std::mem::take(&mut self.selected);
        self.project.cards.retain(|c| !sel.contains(&c.id));
        // fronts whose back face was deleted lose the link
        for c in self.project.cards.iter_mut() {
            if sel.contains(&c.back) {
                c.back.clear();
            }
        }
        self.current = None;
        if !self.project.cards.is_empty() {
            let id = self.project.cards[first.min(self.project.cards.len() - 1)].id.clone();
            self.select(&id);
        }
        self.changed();
        self.toast_undo(format!("Deleted {} card(s).", sel.len()));
    }

    pub fn move_card(&mut self, d: i32) {
        if let Some(i) = self.current_idx() {
            let j = i as i32 + d;
            if j >= 0 && (j as usize) < self.project.cards.len() {
                self.project.cards.swap(i, j as usize);
                self.anchor = Some(j as usize);
                self.changed();
            }
        }
    }

    pub fn toggle_done(&mut self) {
        let sel = self.selected.clone();
        if sel.is_empty() {
            return;
        }
        let all = self.project.cards.iter().filter(|c| sel.contains(&c.id)).all(|c| c.done);
        for c in self.project.cards.iter_mut().filter(|c| sel.contains(&c.id)) {
            c.done = !all;
        }
        self.changed();
        self.toast(format!("Marked {} card(s) as {}.", sel.len(), if all { "not done" } else { "done" }));
    }

    pub fn export_current_png(&mut self) {
        let Some(i) = self.current_idx() else { return };
        let card = self.project.cards[i].clone();
        let Some(p) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(format!("{}.png", crate::export::safe_filename(&card.name))).save_file() else {
            return;
        };
        let st = &self.project.settings;
        let scale = st.export_scale.clamp(1, 6) as f32;
        let opts = Opts { scale, corners: Corners::Transparent, bleed_px: 0, bleed_style: 0, default_symbol: st.default_set_symbol, art_max: None, folder: self.project.folder() };
        let r = render::render(&card, &opts);
        let rgba = crate::gfx::to_rgba(&r.img);
        match crate::export::write_png_dpi(&p, &rgba, r.img.width(), r.img.height(), crate::export::dpi_for_scale(scale)) {
            Ok(()) => self.toast(format!("Saved {}", p.display())),
            Err(e) => self.message("Save PNG", e),
        }
    }

    pub fn download_original_art(&mut self, card_id: &str) {
        let Some(i) = self.idx(card_id) else { return };
        let c = self.project.cards[i].clone();
        let folder = self.art_folder();
        let (tx, rx) = channel();
        let name = if c.original_name.is_empty() { c.name.clone() } else { c.original_name.clone() };
        std::thread::spawn(move || {
            let card = if !c.scryfall_id.is_empty() { scryfall::by_id(&c.scryfall_id) } else { scryfall::named(&name) };
            let res = card.and_then(|card| {
                let kind = if c.full_image { "png" } else { "art_crop" };
                let url = scryfall::art_url(&card, kind, c.face as usize);
                if url.is_empty() {
                    return Err("No art available for this card.".to_string());
                }
                let set = card["set"].as_str().unwrap_or("").to_string();
                let artist = card["artist"].as_str().unwrap_or("").to_string();
                let suffix = if c.full_image { " card" } else { "" };
                scryfall::download(&url, &folder, &format!("{name} ({set}){suffix}")).map(|p| (p, artist))
            });
            let msg = match res {
                Ok((p, a)) => JobResult::ArtDownloaded { card_id: c.id.clone(), path: Ok(p), artist: a },
                Err(e) => JobResult::ArtDownloaded { card_id: c.id.clone(), path: Err(e), artist: String::new() },
            };
            let _ = tx.send(msg);
        });
        self.jobs.push(Job { label: "Downloading art…".into(), done: Arc::default(), total: 0, rx });
    }

    /// Cut a card's one shared picture into the art of its two halves.
    pub fn split_art(&mut self, card_id: &str) {
        let Some(i) = self.idx(card_id) else { return };
        let c = &self.project.cards[i];
        let src = self.project.resolve(&c.art_path);
        match scryfall::split_shared_art(&src, &c.frame.clone()) {
            Some((p1, p2)) => {
                let (a, b) = (self.project.import_art(&p1), self.project.import_art(&p2));
                let c = &mut self.project.cards[i];
                c.art_path = a;
                c.half.art_path = b;
                c.crop = None;
                self.changed();
                self.toast("Each half now has its own art.");
            }
            None => self.toast("This picture doesn't look like two arts side by side."),
        }
    }

    pub fn set_art(&mut self, card_id: &str, src: &Path) {
        let stored = self.project.import_art(src);
        if let Some(i) = self.idx(card_id) {
            self.project.cards[i].art_path = stored;
            self.project.cards[i].crop = None;
            self.changed();
        }
    }

    // ---- background results ------------------------------------------------------------------------
    fn poll_jobs(&mut self, ctx: &egui::Context) {
        let mut results = vec![];
        self.jobs.retain(|j| match j.rx.try_recv() {
            Ok(r) => {
                results.push(r);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        for r in results {
            self.on_result(ctx, r);
        }
        if !self.jobs.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_result(&mut self, ctx: &egui::Context, r: JobResult) {
        match r {
            JobResult::TextSizes(v) => {
                for (id, ratio) in v {
                    if ratio < SMALL_TEXT {
                        self.small_text.insert(id, ratio);
                    } else {
                        self.small_text.remove(&id);
                    }
                }
            }
            JobResult::Imported { cards, missing, builtin } => {
                let n = cards.len();
                self.add_cards(cards);
                let mut msg = format!("Imported {n} card(s).");
                if !builtin.is_empty() {
                    msg += &format!("\n\nMade from ProxyForge's built-in tokens (no official token, or Scryfall couldn't be reached): {}", builtin.join(", "));
                }
                if !missing.is_empty() {
                    msg += &format!("\n\nNot found:\n{}", missing.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
                }
                self.message("Import", msg);
            }
            JobResult::ArtDownloaded { card_id, path, artist } => match path {
                Ok(p) => {
                    let frame = self.idx(&card_id).map(|i| (self.project.cards[i].frame.clone(), self.project.cards[i].full_image)).unwrap_or_default();
                    let parts = if crate::model::sideways(&frame.0) && crate::model::two_part(&frame.0) && !frame.1 { scryfall::split_shared_art(&p, &frame.0) } else { None };
                    match parts {
                        Some((p1, p2)) => {
                            self.set_art(&card_id, &p1);
                            let stored = self.project.import_art(&p2);
                            if let Some(i) = self.idx(&card_id) {
                                self.project.cards[i].half.art_path = stored;
                            }
                        }
                        None => self.set_art(&card_id, &p),
                    }
                    if let Some(i) = self.idx(&card_id) {
                        if self.project.cards[i].artist.is_empty() {
                            self.project.cards[i].artist = artist;
                        }
                    }
                    self.toast("Art downloaded.");
                }
                Err(e) => self.toast(e),
            },
            JobResult::Exported(r) => match r {
                Ok((m, p)) => {
                    let printed = std::mem::take(&mut self.pending_printed);
                    if !printed.is_empty() {
                        let copies: i64 = self.project.cards.iter().filter(|c| printed.iter().any(|(id, _)| *id == c.id)).map(|c| c.copies.max(0)).sum();
                        let file = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        self.project.settings.print_log.push(format!("{} — {copies} cards — {file}", crate::qol::now_label()));
                        let n = self.project.settings.print_log.len();
                        if n > 30 {
                            self.project.settings.print_log.drain(..n - 30);
                        }
                        for c in self.project.cards.iter_mut() {
                            if let Some((_, f)) = printed.iter().find(|(id, _)| *id == c.id) {
                                c.printed = f.clone();
                            }
                        }
                        self.dirty = true;
                    }
                    self.toast(m.replace('\n', " "));
                    self.confirm = Some(Confirm::Opened(m, p));
                }
                Err(e) => {
                    self.pending_printed.clear();
                    self.message("Export failed", e)
                }
            },
            JobResult::Pages(pages, total) => dialogs::open_pages(self, ctx, pages, total),
            JobResult::Flavors(r) => match r {
                Ok(map) => {
                    let n = map.len();
                    for c in &mut self.project.cards {
                        if let Some(f) = map.get(&c.id) {
                            c.original_flavor = f.clone();
                        }
                    }
                    self.changed();
                    let left = self.project.cards.clone().iter().filter(|c| util::issues(c, true, false).flavor).count();
                    self.message("Flavor text", format!("Checked {n} card(s).\n\n{left} card(s) still have the real card's flavor text. Pick \u{201c}Original flavor text\u{201d} in the list filter to see them."));
                }
                Err(e) => self.message("Flavor text", e),
            },
            JobResult::Search(r, more) => dialogs::search_result(self, r, more),
            JobResult::Thumb(id, r) => dialogs::thumb_result(self, ctx, id, r),
            JobResult::FillCard(r, replace, art) => dialogs::fill_result(self, r, replace, art),
            JobResult::Message(m) => self.toast(m),
        }
    }

    // ---- preview -------------------------------------------------------------------------------------
    fn request_preview(&mut self, ctx: &egui::Context) {
        let Some(i) = self.current_idx() else {
            self.preview_tex = None;
            return;
        };
        let mut card = self.project.cards[i].clone();
        if let Some(c) = self.drag_crop {
            card.crop = Some(c);
        }
        let ppp = ctx.pixels_per_point();
        let key = format!("{}|{}|{}|{:?}", serde_json::to_string(&card).unwrap_or_default(), ppp, self.project.settings.default_set_symbol, self.project.path);
        if key == self.preview_key {
            return;
        }
        self.preview_key = key;
        self.preview_gen += 1;
        let opts = Opts { scale: PREVIEW_SCALE * ppp, corners: Corners::Transparent, bleed_px: 0, bleed_style: 0, default_symbol: self.project.settings.default_set_symbol, art_max: Some(1600), folder: self.project.folder() };
        let _ = self.preview_tx.send(PreviewJob { seq: self.preview_gen, card, opts });
    }

    fn poll_preview(&mut self, ctx: &egui::Context) {
        let mut latest = None;
        while let Ok(d) = self.preview_rx.try_recv() {
            latest = Some(d);
        }
        if let Some(d) = latest {
            let img = egui::ColorImage::from_rgba_premultiplied([d.w, d.h], &d.rgba);
            match &mut self.preview_tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.preview_tex = Some(ctx.load_texture("preview", img, egui::TextureOptions::LINEAR)),
            }
            self.preview_shown_for = d.id.clone();
            let was = self.small_text.contains_key(&d.id);
            if d.ratio < SMALL_TEXT {
                self.small_text.insert(d.id.clone(), d.ratio);
            } else if was {
                self.small_text.remove(&d.id);
            }
            let _ = d.seq;
        }
    }

    // ---- keyboard ---------------------------------------------------------------------------------------
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        let cmd = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let hit = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));
        if hit(sc(cs, Key::S)) {
            self.save_as();
        } else if hit(sc(cmd, Key::S)) {
            self.save();
        }
        if hit(sc(cs, Key::Z)) || hit(sc(cmd, Key::Y)) {
            self.redo();
        } else if hit(sc(cmd, Key::Z)) {
            self.undo();
        }
        if hit(sc(cs, Key::N)) {
            self.guard(AfterConfirm::NewProject);
        } else if hit(sc(cmd, Key::N)) {
            self.new_card();
        }
        if hit(sc(cmd, Key::O)) {
            self.open_dialog();
        }
        if hit(sc(cmd, Key::D)) {
            self.duplicate();
        }
        if hit(sc(cmd, Key::F)) {
            dialogs::open_search(self);
        }
        if hit(sc(cmd, Key::P)) {
            dialogs::open_export(self);
        }
        if hit(sc(cmd, Key::E)) {
            dialogs::open_bulk_edit(self);
        }
        if hit(sc(cmd, Key::M)) {
            self.toggle_done();
        }
        if hit(sc(cmd, Key::K)) {
            crate::qol::open_palette(self);
        }
        if hit(sc(cs, Key::C)) {
            self.copy_style();
        }
        if hit(sc(cs, Key::V)) {
            self.paste_style();
        }
        if self.viewer.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F11)) {
            crate::qol::open_viewer(self);
        }
        // list-only keys (not while typing or in a window)
        let typing = ctx.memory(|m| m.focused().is_some());
        let busy = self.confirm.is_some() || self.dialogs.any_open() || self.tools.any_open() || self.palette.is_some() || self.viewer.is_some() || self.precon.is_some() || self.token_dlg.is_some();
        if !typing && !busy {
            if hit(sc(cmd, Key::A)) {
                self.select_all();
            }
            let (copy, paste, plus, minus) = ctx.input(|i| {
                let mut copy = false;
                let mut paste = None;
                for e in &i.events {
                    match e {
                        egui::Event::Copy => copy = true,
                        egui::Event::Paste(t) => paste = Some(t.clone()),
                        _ => {}
                    }
                }
                let plus = !i.modifiers.command && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals));
                let minus = !i.modifiers.command && i.key_pressed(Key::Minus);
                (copy, paste, plus, minus)
            });
            if copy {
                crate::qol::copy_cards(self, ctx);
            }
            if let Some(t) = paste {
                crate::qol::paste_cards(self, &t);
            }
            if plus {
                self.add_copies(1);
            }
            if minus {
                self.add_copies(-1);
            }
        }
    }

    // ---- panels -----------------------------------------------------------------------------------------
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add(egui::Button::new("New project").shortcut_text("Ctrl+Shift+N")).clicked() {
                    self.guard(AfterConfirm::NewProject);
                    ui.close();
                }
                if ui.add(egui::Button::new("Open project…").shortcut_text("Ctrl+O")).clicked() {
                    ui.close();
                    self.open_dialog();
                }
                ui.menu_button("Open recent", |ui| {
                    let rec: Vec<PathBuf> = self.recent().into_iter().filter(|p| p.exists()).collect();
                    if rec.is_empty() {
                        ui.add_enabled(false, egui::Button::new("(no recent projects)"));
                    }
                    for p in rec {
                        let label = format!("{}   — {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), p.parent().map(|d| d.display().to_string()).unwrap_or_default());
                        if ui.button(label).clicked() {
                            ui.close();
                            self.guard(AfterConfirm::Open(p));
                        }
                    }
                });
                if ui.add(egui::Button::new("Save").shortcut_text("Ctrl+S")).clicked() {
                    ui.close();
                    self.save();
                }
                if ui.add(egui::Button::new("Save as…").shortcut_text("Ctrl+Shift+S")).clicked() {
                    ui.close();
                    self.save_as();
                }
                ui.separator();
                if ui.button("Find missing art…").on_hover_text("Pictures moved or renamed folders? Point at where they are now").clicked() {
                    ui.close();
                    crate::qol::relink_dialog(self);
                }
                if ui.button("Clean up unused art…").clicked() {
                    ui.close();
                    crate::qol::clean_unused_dialog(self);
                }
                if ui.add_enabled(self.project.path.is_some(), egui::Button::new("Open the backups folder")).on_hover_text("The last 5 versions of the project, kept each time you save").clicked() {
                    ui.close();
                    if let Some(p) = &self.project.path {
                        crate::updater::open_folder(&crate::qol::backup_dir(p));
                    }
                }
                ui.separator();
                if ui.button("Pack project into a .zip…").on_hover_text("The project and all its pictures in one file, to share or move to another computer").clicked() {
                    ui.close();
                    crate::tools::pack_dialog(self);
                }
                if ui.button("Open packed project (.zip)…").clicked() {
                    ui.close();
                    if !self.dirty || self.project.cards.is_empty() || self.save() {
                        crate::tools::unpack_dialog(self);
                    }
                }
                ui.separator();
                if ui.button("Import decklist from Scryfall…").clicked() {
                    ui.close();
                    dialogs::open_decklist(self);
                }
                if ui.button("Import cards from another project…").clicked() {
                    ui.close();
                    dialogs::import_project(self);
                }
                if ui.button("Import cards from CSV/TSV…").clicked() {
                    ui.close();
                    dialogs::import_csv(self);
                }
                if ui.button("Import art from a folder…").clicked() {
                    ui.close();
                    dialogs::open_bulk_art(self);
                }
                ui.separator();
                if ui.add(egui::Button::new("Export for printing…").shortcut_text("Ctrl+P")).clicked() {
                    ui.close();
                    dialogs::open_export(self);
                }
                if ui.button("Export current card as PNG…").clicked() {
                    ui.close();
                    self.export_current_png();
                }
                if ui.button("Export decklist…").clicked() {
                    ui.close();
                    crate::tools::open_decklist(self);
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.close();
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.add(egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
                    ui.close();
                    self.undo();
                }
                if ui.add(egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
                    ui.close();
                    self.redo();
                }
                ui.separator();
                if ui.add(egui::Button::new("Select all cards").shortcut_text("Ctrl+A")).clicked() {
                    ui.close();
                    self.select_all();
                }
                if ui.add(egui::Button::new("Copy cards").shortcut_text("Ctrl+C")).on_hover_text("Paste them in this or another project with Ctrl+V").clicked() {
                    ui.close();
                    crate::qol::copy_cards(self, ui.ctx());
                }
                ui.separator();
                if ui.add(egui::Button::new("Copy style").shortcut_text("Ctrl+Shift+C")).on_hover_text("The card's look, options, colors and text sizes").clicked() {
                    ui.close();
                    self.copy_style();
                }
                if ui.add_enabled(self.style_clip.is_some(), egui::Button::new("Paste style").shortcut_text("Ctrl+Shift+V")).clicked() {
                    ui.close();
                    self.paste_style();
                }
                ui.separator();
                if ui.add(egui::Button::new("Command palette…").shortcut_text("Ctrl+K")).clicked() {
                    ui.close();
                    crate::qol::open_palette(self);
                }
            });
            ui.menu_button("Card", |ui| {
                if ui.add(egui::Button::new("New card").shortcut_text("Ctrl+N")).clicked() {
                    ui.close();
                    self.new_card();
                }
                if ui.add(egui::Button::new("Search Scryfall…").shortcut_text("Ctrl+F")).clicked() {
                    ui.close();
                    dialogs::open_search(self);
                }
                if ui.add(egui::Button::new("Duplicate").shortcut_text("Ctrl+D")).clicked() {
                    ui.close();
                    self.duplicate();
                }
                if ui.add(egui::Button::new("Delete").shortcut_text("Del")).clicked() {
                    ui.close();
                    self.delete_selected(false);
                }
                ui.separator();
                if ui.add(egui::Button::new("Move up").shortcut_text("Alt+Up")).clicked() {
                    ui.close();
                    self.move_card(-1);
                }
                if ui.add(egui::Button::new("Move down").shortcut_text("Alt+Down")).clicked() {
                    ui.close();
                    self.move_card(1);
                }
                if ui.button("Rename from a list…").clicked() {
                    ui.close();
                    crate::tools::open_rename(self);
                }
                if ui.button("Set symbol maker…").clicked() {
                    ui.close();
                    crate::tools::open_symbol(self);
                }
                if ui.button("Make tokens two-sided…").clicked() {
                    ui.close();
                    dialogs::open_token_pairs(self);
                }
                if ui.button("Sort by name").clicked() {
                    ui.close();
                    self.project.cards.sort_by_key(|c| c.name.to_lowercase());
                    self.changed();
                }
                ui.separator();
                if ui.add(egui::Button::new("Edit many cards at once…").shortcut_text("Ctrl+E")).clicked() {
                    ui.close();
                    dialogs::open_bulk_edit(self);
                }
                if ui.button("Copy selected cards to another project…").clicked() {
                    ui.close();
                    dialogs::copy_to_project(self);
                }
                ui.separator();
                if ui.add(egui::Button::new("Mark selected as done / not done").shortcut_text("Ctrl+M")).clicked() {
                    ui.close();
                    self.toggle_done();
                }
                if ui.button("Look up original flavor text on Scryfall").clicked() {
                    ui.close();
                    dialogs::lookup_flavor(self);
                }
                if ui.button("Flavor text helper…").clicked() {
                    ui.close();
                    dialogs::open_flavor(self);
                }
                if ui.button("Check all cards for text that is too small").clicked() {
                    ui.close();
                    self.check_text_sizes();
                    self.toast("Checking text sizes…");
                }
            });
            ui.menu_button("View", |ui| {
                if ui.button("📊 Deck stats").clicked() {
                    ui.close();
                    self.tools.stats = true;
                }
                if ui.add(egui::Button::new("⛶ Big preview").shortcut_text("F11")).on_hover_text("Large view with a magnifier, compare mode and real-size view").clicked() {
                    ui.close();
                    crate::qol::open_viewer(self);
                }
                ui.menu_button("Interface size", |ui| {
                    let cur = ui.ctx().zoom_factor();
                    for z in [0.85f32, 1.0, 1.1, 1.25, 1.5] {
                        if ui.radio(((cur - z).abs() < 0.01), format!("{:.0} %", z * 100.0)).clicked() {
                            ui.ctx().set_zoom_factor(z);
                            save_pref("zoom", serde_json::json!(z));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.checkbox(&mut self.dark, "Dark mode").changed() {
                    apply_theme(ui.ctx(), self.dark);
                    save_pref("theme", serde_json::json!(if self.dark { "dark" } else { "light" }));
                    ui.close();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Help me… (F1)").clicked() {
                    ui.close();
                    self.help_open = true;
                }
                if ui.button("Text markup & shortcuts").clicked() {
                    ui.close();
                    self.message("Markup", MARKUP_HELP);
                }
                ui.separator();
                if ui.button("Check for updates").clicked() {
                    ui.close();
                    self.check_updates(true);
                }
                if ui.checkbox(&mut self.auto_update, "Check for updates at startup").changed() {
                    save_pref("update_check", serde_json::json!(self.auto_update));
                }
                if ui.button("Report a problem…").clicked() {
                    ui.close();
                    updater::open_url(updater::ISSUES_URL);
                }
                ui.separator();
                if ui.button("About").clicked() {
                    ui.close();
                    self.message("About", format!("ProxyForge {}\nProxy card editor using the Magic Set Editor Full Magic Pack frames.\nCard data from Scryfall. For personal, non-commercial use.\n{}", env!("CARGO_PKG_VERSION"), updater::REPO_URL));
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("➕ New card").on_hover_text("Add an empty card (Ctrl+N)").clicked() {
                self.new_card();
            }
            if ui.button("🔍 Search Scryfall").on_hover_text("Find a real card to start from (Ctrl+F)").clicked() {
                dialogs::open_search(self);
            }
            ui.menu_button("📥 Import ⏷", |ui| {
                if ui.button("Decklist from Scryfall…").clicked() {
                    ui.close();
                    dialogs::open_decklist(self);
                }
                if ui.button("Precon deck…").on_hover_text("Any preconstructed deck: Commander decks, theme decks, Jumpstart, Secret Lair…").clicked() {
                    ui.close();
                    crate::precons::open(self);
                }
                if ui.button("Common tokens…").on_hover_text("Treasure, Food, Clue, Banana, Soldiers, Zombies… ready-made").clicked() {
                    ui.close();
                    crate::tokens::open(self);
                }
                if ui.button("Art from a folder…").clicked() {
                    ui.close();
                    dialogs::open_bulk_art(self);
                }
                ui.separator();
                if ui.button("Cards from another project…").clicked() {
                    ui.close();
                    dialogs::import_project(self);
                }
                if ui.button("Cards from CSV/TSV…").clicked() {
                    ui.close();
                    dialogs::import_csv(self);
                }
            });
            ui.separator();
            if ui.button("✏ Edit many…").on_hover_text("Change info on many cards at once (Ctrl+E)").clicked() {
                dialogs::open_bulk_edit(self);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let accent = ui.visuals().hyperlink_color;
                if ui.add(egui::Button::new(RichText::new("Export for printing").color(Color32::WHITE).strong()).fill(accent)).on_hover_text("PDF or PNG files (Ctrl+P)").clicked() {
                    dialogs::open_export(self);
                }
                if ui.button("Save").on_hover_text("Save the project (Ctrl+S)").clicked() {
                    self.save();
                }
            });
        });
    }

    fn deck_tabs(&mut self, ui: &mut egui::Ui) {
        let decks = self.deck_names();
        let mut pick: Option<Option<String>> = None;
        let mut action: Option<(&'static str, String)> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let count = |d: Option<&String>| self.project.cards.iter().filter(|c| !c.back_only && d.is_none_or(|d| &c.deck == d)).count();
            if ui.add(egui::Button::selectable(self.deck.is_none(), format!("All cards  {}", count(None)))).clicked() {
                pick = Some(None);
            }
            for d in &decks {
                let sel = self.deck.as_ref() == Some(d);
                let r = ui.add(egui::Button::selectable(sel, format!("{d}  {}", count(Some(d)))));
                if r.clicked() {
                    pick = Some(Some(d.clone()));
                }
                r.context_menu(|ui| {
                    if ui.button("Rename…").clicked() {
                        action = Some(("rename", d.clone()));
                        ui.close();
                    }
                    if ui.button("Delete deck (keeps the cards)").clicked() {
                        action = Some(("delete", d.clone()));
                        ui.close();
                    }
                });
            }
            if ui.small_button("➕ Deck").on_hover_text("Add a deck to this project. Right-click a deck to rename or delete it.").clicked() {
                action = Some(("new", String::new()));
            }
        });
        if let Some(p) = pick {
            self.deck = p;
        }
        match action {
            Some(("new", _)) => {
                let mut n = 1;
                let decks = self.deck_names();
                while decks.contains(&format!("Deck {n}")) {
                    n += 1;
                }
                let name = format!("Deck {n}");
                self.project.settings.decks.push(name.clone());
                self.deck = Some(name.clone());
                self.deck_rename = Some((name.clone(), name));
                self.changed();
            }
            Some(("rename", d)) => self.deck_rename = Some((d.clone(), d)),
            Some(("delete", d)) => {
                self.project.settings.decks.retain(|x| *x != d);
                for c in self.project.cards.iter_mut() {
                    if c.deck == d {
                        c.deck.clear();
                    }
                }
                if self.deck.as_ref() == Some(&d) {
                    self.deck = None;
                }
                self.changed();
            }
            _ => {}
        }
        // rename box
        if let Some((old, mut new)) = self.deck_rename.take() {
            let mut keep = true;
            ui.horizontal(|ui| {
                ui.label("Deck name");
                let r = ui.add(egui::TextEdit::singleline(&mut new).desired_width(180.0));
                if ui.ctx().memory(|m| m.focused().is_none()) {
                    r.request_focus();
                }
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button("OK").clicked() || enter {
                    let new_t = new.trim().to_string();
                    if !new_t.is_empty() && new_t != old && !self.deck_names().contains(&new_t) {
                        for d in self.project.settings.decks.iter_mut() {
                            if *d == old {
                                *d = new_t.clone();
                            }
                        }
                        for c in self.project.cards.iter_mut() {
                            if c.deck == old {
                                c.deck = new_t.clone();
                            }
                        }
                        if self.deck.as_ref() == Some(&old) {
                            self.deck = Some(new_t);
                        }
                        self.changed();
                    }
                    keep = false;
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    keep = false;
                }
            });
            if keep {
                self.deck_rename = Some((old, new));
            }
        }
    }

    /// Which sheet(s) each printed card lands on, for the shown deck.
    fn sheet_numbers(&self) -> HashMap<String, (usize, usize)> {
        let st = &self.project.settings;
        let g = crate::export::Grid::new(st);
        let cards = crate::export::sorted_for(&self.view_cards(), st);
        let items = crate::export::expand(&cards);
        let mut out: HashMap<String, (usize, usize)> = HashMap::new();
        for (pi, page) in crate::export::layout(&items, g.per_page(), st).iter().enumerate() {
            for c in page {
                let e = out.entry(c.id.clone()).or_insert((pi + 1, pi + 1));
                e.1 = pi + 1;
            }
        }
        out
    }

    /// Cards sharing a proxy name, or the same real card twice (basic lands and tokens aside).
    pub fn duplicates(&self) -> HashMap<String, String> {
        let mut by_name: HashMap<String, Vec<&Card>> = HashMap::new();
        let mut by_real: HashMap<String, Vec<&Card>> = HashMap::new();
        for c in self.project.cards.iter().filter(|c| self.in_view(c)) {
            let n = c.name.trim().to_lowercase();
            if !n.is_empty() && n != "new card" {
                by_name.entry(n).or_default().push(c);
            }
            let basic = c.type_line.to_lowercase().contains("basic");
            let r = c.original_name.trim().to_lowercase();
            if !r.is_empty() && !basic && !c.is_token() {
                by_real.entry(r).or_default().push(c);
            }
        }
        let mut out = HashMap::new();
        for v in by_real.values().filter(|v| v.len() > 1) {
            for c in v {
                out.insert(c.id.clone(), format!("Same real card as another card ({})", c.original_name));
            }
        }
        for v in by_name.values().filter(|v| v.len() > 1) {
            for c in v {
                // two-sided tokens copy their card on purpose
                if c.is_token() || c.back_only || !c.back.is_empty() {
                    continue;
                }
                out.insert(c.id.clone(), format!("Same proxy name as another card ({})", c.name));
            }
        }
        out
    }

    fn card_list(&mut self, ui: &mut egui::Ui) {
        self.deck_tabs(ui);
        ui.add_space(2.0);
        // search box takes what's left; the two filters have a fixed width (long choices are
        // cut short instead of widening the panel)
        ui.horizontal(|ui| {
            let combos = 108.0 + 118.0 + 30.0 + 3.0 * ui.spacing().item_spacing.x + 24.0;
            ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width((ui.available_width() - combos).max(60.0)).hint_text("🔍 Search cards"));
            egui::ComboBox::from_id_salt("tfilter").width(108.0).truncate().selected_text(self.type_filter.clone()).show_ui(ui, |ui| {
                for f in util::TYPE_FILTERS {
                    ui.selectable_value(&mut self.type_filter, f.to_string(), f);
                }
            });
            egui::ComboBox::from_id_salt("pfilter").width(118.0).truncate().selected_text(self.progress_filter.clone()).show_ui(ui, |ui| {
                ui.set_min_width(170.0);
                for f in util::FILTERS {
                    ui.selectable_value(&mut self.progress_filter, f.to_string(), f);
                }
            });
            let recent: Vec<(String, String)> = self.recent_cards.iter().skip(1).filter_map(|id| self.project.cards.iter().find(|c| &c.id == id).map(|c| (id.clone(), c.name.clone()))).collect();
            ui.menu_button("🕘", |ui| {
                ui.label(RichText::new("Recently opened").weak().small());
                if recent.is_empty() {
                    ui.label(RichText::new("Nothing yet").weak());
                }
                for (id, n) in &recent {
                    if ui.button(n).clicked() {
                        if !self.project.cards.iter().any(|c| &c.id == id && self.in_view(c)) {
                            self.deck = None;
                        }
                        self.select(id);
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Recently opened cards");
        });
        ui.add_space(4.0);
        let flt = self.filter.trim().to_lowercase();
        let pf = self.progress_filter.clone();
        let tf = self.type_filter.clone();
        let cards = self.project.cards.clone();
        let mut rows: Vec<(usize, String)> = vec![];
        let sheets = self.sheet_numbers();
        let dups = self.duplicates();
        let decks = self.deck_names();
        let mut copies_edit: Option<(usize, i64)> = None;
        let mut move_to: Option<String> = None;
        for (i, c) in cards.iter().enumerate() {
            if !self.in_view(c) {
                continue;
            }
            if pf == "Duplicates" && !dups.contains_key(&c.id) {
                continue;
            }
            if !flt.is_empty() && !c.name.to_lowercase().contains(&flt) && !c.original_name.to_lowercase().contains(&flt) && !c.type_line.to_lowercase().contains(&flt) {
                continue;
            }
            if !util::type_matches(&tf, c) {
                continue;
            }
            let iss = self.issues(c);
            if !util::matches(&pf, c, iss) {
                continue;
            }
            rows.push((i, util::status_text(c, iss)));
        }
        if let Some((col, asc)) = self.list_sort {
            let key = |c: &Card| -> String {
                match col {
                    0 => c.name.to_lowercase(),
                    1 => c.original_name.to_lowercase(),
                    2 => c.type_line.to_lowercase(),
                    3 => format!("{:06}", sheets.get(&c.id).map(|s| s.0).unwrap_or(999_999)),
                    _ => format!("{:06}", c.copies.max(0)),
                }
            };
            rows.sort_by(|a, b| {
                let o = key(&cards[a.0]).cmp(&key(&cards[b.0]));
                if asc { o } else { o.reverse() }
            });
        }
        // ---- categories: a header row per category, its cards under it (unless folded)
        enum LRow {
            Head(String, usize, i64),
            Card(usize, String),
        }
        let filtering = !flt.is_empty() || tf != util::TYPE_FILTERS[0] || pf != util::FILTERS[0];
        let grouped = !self.project.settings.categories.is_empty() || cards.iter().any(|c| !c.category.is_empty() && self.in_view(c));
        let collapsed = self.project.settings.collapsed.clone();
        let cat_list = self.category_order();
        let mut display: Vec<LRow> = vec![];
        if grouped {
            let mut order = cat_list.clone();
            order.push(String::new());
            for cat in &order {
                let members: Vec<&(usize, String)> = rows.iter().filter(|(i, _)| cards[*i].category == *cat).collect();
                if members.is_empty() && (cat.is_empty() || filtering) {
                    continue;
                }
                let printed: Vec<&Card> = members.iter().map(|(i, _)| &cards[*i]).filter(|c| !c.back_only).collect();
                display.push(LRow::Head(cat.clone(), printed.len(), printed.iter().map(|c| c.copies.max(0)).sum()));
                if !collapsed.contains(cat) {
                    display.extend(members.iter().map(|(i, st)| LRow::Card(*i, st.clone())));
                }
            }
        } else {
            display = rows.iter().map(|(i, st)| LRow::Card(*i, st.clone())).collect();
        }
        // the cards as shown, top to bottom (arrow keys and Shift+click follow this)
        let vis: Vec<(usize, String)> = display
            .iter()
            .filter_map(|r| match r {
                LRow::Card(i, st) => Some((*i, st.clone())),
                LRow::Head(..) => None,
            })
            .collect();
        let ok = if self.dark { Color32::from_rgb(110, 220, 140) } else { Color32::from_rgb(21, 128, 61) };
        let warn = if self.dark { Color32::from_rgb(251, 191, 36) } else { Color32::from_rgb(180, 83, 9) };
        let muted = ui.visuals().weak_text_color();
        let head_bg = ui.visuals().widgets.inactive.weak_bg_fill;
        let head_text = ui.visuals().strong_text_color();
        if display.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                let msg = if self.project.cards.is_empty() {
                    "No cards yet.\nAdd one with ➕ New card, 🔍 Search Scryfall or Import."
                } else if self.deck.is_some() && !self.project.cards.iter().any(|c| self.in_view(c)) {
                    "This deck is empty.\nRight-click cards in All cards > Move to deck."
                } else {
                    "No cards match these filters."
                };
                ui.label(RichText::new(msg).weak());
                if !self.filter.is_empty() || self.type_filter != util::TYPE_FILTERS[0] || self.progress_filter != util::FILTERS[0] {
                    ui.add_space(6.0);
                    if ui.button("Clear filters").clicked() {
                        self.filter.clear();
                        self.type_filter = util::TYPE_FILTERS[0].into();
                        self.progress_filter = util::FILTERS[0].into();
                    }
                }
            });
            return;
        }
        let mut clicked: Option<(usize, Modifiers)> = None;
        let mut drag_start: Option<String> = None;
        // (card id or "" for a header, its category, rect) while dragging
        let mut row_rects: Vec<(String, String, egui::Rect)> = vec![];
        let mut head_action: Option<(String, &'static str)> = None;
        let mut rename = self.cat_rename.clone();
        let mut rename_done: Option<Option<(String, String)>> = None;
        let mut move_cat: Option<String> = None;
        let mut new_cat = false;
        let scroll_to = self.editor.scroll_to.take();
        use egui_extras::{Column, TableBuilder};
        let mut tb = TableBuilder::new(ui)
            .auto_shrink([false, false])
            .striped(true)
            .resizable(false)
            .sense(Sense::click_and_drag())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(22.0))
            .column(Column::remainder().at_least(60.0).clip(true))
            .column(Column::remainder().at_least(50.0).clip(true))
            .column(Column::exact(104.0))
            .column(Column::exact(38.0))
            .column(Column::exact(44.0));
        if let Some(id) = &scroll_to {
            if let Some(pos) = display.iter().position(|r| matches!(r, LRow::Card(i, _) if cards[*i].id == *id)) {
                tb = tb.scroll_to_row(pos, None);
            }
        }
        let mut menu_action: Option<(usize, &'static str)> = None;
        let mut sort_click: Option<u8> = None;
        let cur_sort = self.list_sort;
        let head = |ui: &mut egui::Ui, k: u8, label: &str, tip: &str, sort_click: &mut Option<u8>| {
            let arrow = match cur_sort {
                Some((c, true)) if c == k => " ⏶",
                Some((c, false)) if c == k => " ⏷",
                _ => "",
            };
            let r = ui.add(egui::Label::new(RichText::new(format!("{label}{arrow}")).strong()).sense(Sense::click()).selectable(false));
            let r = if tip.is_empty() { r.on_hover_text("Click to sort the list (click again to reverse, a third time for your own order)") } else { r.on_hover_text(tip) };
            if r.clicked() {
                *sort_click = Some(k);
            }
        };
        tb.header(22.0, |mut h| {
            h.col(|_| {});
            h.col(|ui| head(ui, 0, "Proxy name", "", &mut sort_click));
            h.col(|ui| head(ui, 1, "Real card", "", &mut sort_click));
            h.col(|ui| head(ui, 2, "Type", "", &mut sort_click));
            h.col(|ui| head(ui, 3, "Sheet", "Which printed sheet the card lands on (click to sort)", &mut sort_click));
            h.col(|ui| head(ui, 4, "×", "Copies to print: drag or type, or + / − on the selected cards (click to sort)", &mut sort_click));
        })
        .body(|body| {
            body.rows(26.0, display.len(), |mut row| {
                let (i, status) = match &display[row.index()] {
                    LRow::Card(i, st) => (i, st),
                    LRow::Head(cat, n, copies) => {
                        let cat = cat.clone();
                        let open = !collapsed.contains(&cat);
                        let bg = head_bg;
                        let shade = |ui: &mut egui::Ui| {
                            let r = ui.max_rect().expand2(egui::vec2(ui.spacing().item_spacing.x, 2.0));
                            ui.painter().rect_filled(r, 0.0, bg);
                        };
                        row.col(|ui| {
                            shade(ui);
                            ui.add(egui::Label::new(RichText::new(if open { "⏷" } else { "⏵" }).strong()).selectable(false));
                        });
                        let mut renaming = false;
                        let (_, c1) = row.col(|ui| {
                            shade(ui);
                            match rename.as_mut() {
                                Some((old, buf, asked)) if *old == cat => {
                                    let r = ui.add(egui::TextEdit::singleline(buf).desired_width(ui.available_width()).hint_text("Category name"));
                                    // ask until it has the keyboard (the click that started it can take it back)
                                    if !*asked {
                                        r.request_focus();
                                        if r.has_focus() {
                                            *asked = true;
                                        }
                                    }
                                    if ui.input(|i| i.key_pressed(Key::Escape)) {
                                        rename_done = Some(None);
                                    } else if *asked && !r.has_focus() {
                                        rename_done = Some(Some((old.clone(), buf.clone())));
                                    }
                                    renaming = true;
                                }
                                _ => {}
                            }
                        });
                        let (_, c2) = row.col(|ui| shade(ui));
                        row.col(|ui| {
                            shade(ui);
                            ui.add(egui::Label::new(RichText::new(format!("{n} card{}", if *n == 1 { "" } else { "s" })).color(muted).small()).selectable(false));
                        });
                        row.col(|ui| shade(ui));
                        row.col(|ui| {
                            shade(ui);
                            ui.add(egui::Label::new(RichText::new(copies.to_string()).color(muted).small()).selectable(false)).on_hover_text("Copies to print in this category");
                        });
                        let resp = row.response();
                        if !renaming {
                            // the title runs across the name and real card columns
                            let area = egui::Rect::from_min_max(c1.rect.left_top(), c2.rect.right_bottom()).shrink2(egui::vec2(4.0, 0.0));
                            let name = if cat.is_empty() { "No category" } else { cat.as_str() };
                            let font = if cat.is_empty() { egui::FontId::proportional(14.0) } else { egui::FontId::new(14.5, egui::FontFamily::Proportional) };
                            let col = if cat.is_empty() { muted } else { head_text };
                            let painter = resp.ctx.layer_painter(resp.layer_id).with_clip_rect(area.intersect(resp.interact_rect));
                            painter.text(area.left_center(), egui::Align2::LEFT_CENTER, name, font, col);
                        }
                        if self.drag_row.is_some() {
                            row_rects.push((String::new(), cat.clone(), resp.rect));
                        }
                        if resp.double_clicked() && !cat.is_empty() {
                            head_action = Some((cat.clone(), "rename"));
                        } else if resp.clicked() {
                            head_action = Some((cat.clone(), "toggle"));
                        }
                        resp.on_hover_text(if cat.is_empty() { "Click to fold or unfold" } else { "Click to fold or unfold, double-click to rename" }).context_menu(|ui| {
                            let mut item = |ui: &mut egui::Ui, label: &str, act: &'static str| {
                                if ui.button(label).clicked() {
                                    head_action = Some((cat.clone(), act));
                                    ui.close();
                                }
                            };
                            if !cat.is_empty() {
                                item(ui, "Rename…", "rename");
                                item(ui, "Move up", "up");
                                item(ui, "Move down", "down");
                                ui.separator();
                            }
                            item(ui, "New category", "new");
                            item(ui, "Fold all", "fold");
                            item(ui, "Unfold all", "unfold");
                            if !cat.is_empty() {
                                ui.separator();
                                item(ui, "Remove category (keeps the cards)", "delete");
                            }
                        });
                        return;
                    }
                };
                let c = &cards[*i];
                row.set_selected(self.selected.contains(&c.id));
                let small = self.small_text.contains_key(&c.id) && !c.done;
                let col = if small { Some(warn) } else { None };
                let txt = |t: &str| match col {
                    Some(cl) => RichText::new(t).color(cl),
                    None => RichText::new(t),
                };
                let dup = dups.get(&c.id);
                let (icon, icol) = if small {
                    ("⚠", warn)
                } else if dup.is_some() {
                    ("⚠", warn)
                } else if status.starts_with('✔') {
                    ("✔", ok)
                } else {
                    ("○", muted)
                };
                row.col(|ui| {
                    let tip = match dup {
                        Some(d) => format!("{status}\n{d}"),
                        None => status.clone(),
                    };
                    ui.add(egui::Label::new(RichText::new(icon).color(icol)).selectable(false)).on_hover_text(tip);
                });
                row.col(|ui| {
                    // ↻ has a back face, ↪ is only printed as a back
                    let mut shown = if c.back_only { format!("↪ {}", c.name) } else if !c.back.is_empty() { format!("{} ↻", c.name) } else { c.name.clone() };
                    if c.commander {
                        shown = format!("👑 {shown}");
                    }
                    ui.add(egui::Label::new(txt(&shown)).truncate().selectable(false)).on_hover_text(status.as_str());
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(RichText::new(&c.original_name).color(muted)).truncate().selectable(false));
                });
                row.col(|ui| {
                    let t = util::card_types(c);
                    ui.add(egui::Label::new(RichText::new(&t).color(muted)).truncate().selectable(false)).on_hover_text(c.type_line.as_str());
                });
                row.col(|ui| {
                    let t = if c.back_only {
                        "back".to_string()
                    } else {
                        match sheets.get(&c.id) {
                            Some((a, b)) if a == b => a.to_string(),
                            Some((a, b)) => format!("{a}–{b}"),
                            None => "–".into(),
                        }
                    };
                    ui.add(egui::Label::new(RichText::new(t).color(muted).small()).selectable(false));
                });
                row.col(|ui| {
                    if c.back_only {
                        return;
                    }
                    let mut n = c.copies;
                    if ui.add(egui::DragValue::new(&mut n).range(0..=99).speed(0.1)).on_hover_text("Copies to print").changed() {
                        copies_edit = Some((*i, n));
                    }
                });
                let resp = row.response();
                if resp.clicked() {
                    clicked = Some((*i, ui_mods(&resp)));
                }
                // drag a row to move the card (in your own order only)
                if resp.drag_started() && (cur_sort.is_none() || grouped) {
                    drag_start = Some(c.id.clone());
                }
                if self.drag_row.is_some() {
                    row_rects.push((c.id.clone(), c.category.clone(), resp.rect));
                }
                if resp.secondary_clicked() && !self.selected.contains(&c.id) {
                    clicked = Some((*i, Modifiers::NONE));
                }
                let idx = *i;
                resp.context_menu(|ui| {
                    for (label, act) in [("Duplicate", "dup"), ("Delete", "del"), ("Mark done / not done", "done"), ("Download original art", "art"), ("Choose printing…", "prints"), ("Set / remove as commander", "cmd"), ("Move up", "up"), ("Move down", "down")] {
                        if act == "art" || act == "up" {
                            ui.separator();
                        }
                        if ui.button(label).clicked() {
                            menu_action = Some((idx, act));
                            ui.close();
                        }
                    }
                    ui.separator();
                    ui.menu_button("Move to category", |ui| {
                        for k in &cat_list {
                            if ui.add_enabled(*k != c.category, egui::Button::new(k)).clicked() {
                                move_cat = Some(k.clone());
                                ui.close();
                            }
                        }
                        if !cat_list.is_empty() {
                            ui.separator();
                        }
                        if ui.button("New category…").clicked() {
                            new_cat = true;
                            ui.close();
                        }
                        if ui.add_enabled(!c.category.is_empty(), egui::Button::new("No category")).clicked() {
                            move_cat = Some(String::new());
                            ui.close();
                        }
                    });
                    if !decks.is_empty() {
                        ui.menu_button("Move to deck", |ui| {
                            for d in &decks {
                                if ui.button(d).clicked() {
                                    move_to = Some(d.clone());
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui.button("No deck").clicked() {
                                move_to = Some(String::new());
                                ui.close();
                            }
                        });
                    }
                });
            });
        });
        if let Some((i, m)) = clicked {
            let id = cards[i].id.clone();
            if m.shift {
                // the range as shown on screen (sorted, grouped)
                let pa = self.anchor.and_then(|a| vis.iter().position(|(x, _)| *x == a));
                let pb = vis.iter().position(|(x, _)| *x == i);
                match (pa, pb) {
                    (Some(a), Some(b)) => self.selected = vis[a.min(b)..=a.max(b)].iter().map(|(x, _)| cards[*x].id.clone()).collect(),
                    _ => {
                        self.selected = vec![id.clone()];
                        self.anchor = Some(i);
                    }
                }
                self.current = Some(id);
            } else if m.command {
                if let Some(p) = self.selected.iter().position(|s| *s == id) {
                    self.selected.remove(p);
                } else {
                    self.selected.push(id.clone());
                }
                self.current = Some(id);
                self.anchor = Some(i);
            } else {
                self.current = Some(id.clone());
                self.selected = vec![id];
                self.anchor = Some(i);
            }
            self.drag_crop = None;
        }
        if let Some(k) = sort_click {
            self.list_sort = match self.list_sort {
                Some((c, true)) if c == k => Some((k, false)),
                Some((c, false)) if c == k => None,
                _ => Some((k, true)),
            };
        }
        if let Some(id) = drag_start {
            self.drag_row = Some(id);
        }
        if let Some(dragged) = self.drag_row.clone() {
            let (pos, released) = ui.ctx().input(|i| (i.pointer.interact_pos(), i.pointer.any_released()));
            // where it lands: (category, place) where place is "before id", "after id" or keep the order
            enum Place {
                Before(String),
                After(String),
                Keep,
            }
            let mut mark: Option<egui::Rect> = None;
            let target: Option<(String, Place)> = pos.and_then(|p| {
                let k = row_rects.iter().position(|(_, _, r)| p.y < r.center().y);
                let line = |y: f32| {
                    let (_, _, f) = &row_rects[0];
                    egui::Rect::from_min_max(egui::pos2(f.left(), y - 1.0), egui::pos2(f.right(), y + 1.0))
                };
                let after = |j: usize, mark: &mut Option<egui::Rect>| -> (String, Place) {
                    let (id, cat, r) = &row_rects[j];
                    if id.is_empty() {
                        // an empty or folded category: drop into it
                        *mark = Some(r.shrink(1.0));
                        (cat.clone(), Place::Keep)
                    } else {
                        *mark = Some(line(r.bottom()));
                        (cat.clone(), Place::After(id.clone()))
                    }
                };
                match k {
                    None => (!row_rects.is_empty()).then(|| after(row_rects.len() - 1, &mut mark)),
                    Some(k) => {
                        let (id, cat, r) = &row_rects[k];
                        if !id.is_empty() {
                            mark = Some(line(r.top()));
                            Some((cat.clone(), Place::Before(id.clone())))
                        } else if k > 0 {
                            Some(after(k - 1, &mut mark))
                        } else {
                            // above the first header: top of the first category
                            mark = Some(line(r.bottom()));
                            match row_rects.get(1) {
                                Some((nid, ncat, _)) if !nid.is_empty() && ncat == cat => Some((cat.clone(), Place::Before(nid.clone()))),
                                _ => Some((cat.clone(), Place::Keep)),
                            }
                        }
                    }
                }
            });
            if let Some(m) = mark {
                if m.height() > 4.0 {
                    ui.painter().rect_stroke(m, 3.0, egui::Stroke::new(2.0, ui.visuals().hyperlink_color), egui::StrokeKind::Inside);
                } else {
                    ui.painter().rect_filled(m, 1.0, ui.visuals().hyperlink_color);
                }
            }
            if released {
                self.drag_row = None;
                if let Some((cat, place)) = target {
                    // the selected cards move together when the dragged one is part of the selection
                    let group: Vec<String> = if self.selected.contains(&dragged) { self.project.cards.iter().filter(|c| self.selected.contains(&c.id)).map(|c| c.id.clone()).collect() } else { vec![dragged.clone()] };
                    let place = match place {
                        Place::Before(x) | Place::After(x) if group.contains(&x) => Place::Keep,
                        _ if self.list_sort.is_some() => Place::Keep,
                        p => p,
                    };
                    let recat = grouped && self.project.cards.iter().any(|c| group.contains(&c.id) && c.category != cat);
                    if recat {
                        self.keep_category_order();
                        for c in self.project.cards.iter_mut() {
                            if group.contains(&c.id) {
                                c.category = cat.clone();
                            }
                        }
                    }
                    let moved = !matches!(place, Place::Keep);
                    if moved {
                        let taken: Vec<Card> = self.project.cards.iter().filter(|c| group.contains(&c.id)).cloned().collect();
                        self.project.cards.retain(|c| !group.contains(&c.id));
                        let at = match &place {
                            Place::Before(x) => self.idx(x),
                            Place::After(x) => self.idx(x).map(|p| p + 1),
                            Place::Keep => None,
                        }
                        .unwrap_or(self.project.cards.len());
                        for (k, c) in taken.into_iter().enumerate() {
                            self.project.cards.insert(at + k, c);
                        }
                    }
                    if recat || moved {
                        self.anchor = self.idx(&dragged);
                        self.changed();
                    }
                }
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        // ---- category actions
        if let Some(done) = rename_done {
            rename = None;
            if let Some((old, new)) = done {
                self.rename_category(&old, &new);
            }
        }
        self.cat_rename = rename;
        if let Some((cat, act)) = head_action {
            match act {
                "toggle" => self.toggle_category(&cat),
                "rename" => {
                    // the first click of the double-click folded it: undo that
                    if ui.ctx().input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary)) {
                        self.toggle_category(&cat);
                    }
                    self.cat_rename = Some((cat.clone(), cat, false));
                }
                "up" => self.move_category(&cat, -1),
                "down" => self.move_category(&cat, 1),
                "new" => {
                    self.new_category();
                }
                "fold" => self.fold_all(true),
                "unfold" => self.fold_all(false),
                "delete" => self.delete_category(&cat),
                _ => {}
            }
        }
        if let Some(cat) = move_cat {
            let sel = self.selected.clone();
            self.set_category(&sel, &cat);
        }
        if new_cat {
            let name = self.new_category();
            let sel = self.selected.clone();
            self.set_category(&sel, &name);
        }
        if let Some((i, n)) = copies_edit {
            self.project.cards[i].copies = n;
            self.changed();
        }
        if let Some(d) = move_to {
            let sel = self.selected.clone();
            for c in self.project.cards.iter_mut() {
                if sel.contains(&c.id) {
                    c.deck = d.clone();
                    // a back face follows its front
                }
            }
            let backs: Vec<String> = self.project.cards.iter().filter(|c| sel.contains(&c.id)).map(|c| c.back.clone()).filter(|b| !b.is_empty()).collect();
            for c in self.project.cards.iter_mut() {
                if backs.contains(&c.id) {
                    c.deck = d.clone();
                }
            }
            self.changed();
        }
        if let Some((i, act)) = menu_action {
            let id = cards[i].id.clone();
            match act {
                "dup" => self.duplicate(),
                "del" => self.delete_selected(false),
                "done" => self.toggle_done(),
                "art" => self.download_original_art(&id),
                "prints" => crate::tools::open_prints(self, &id),
                "cmd" => {
                    let sel = if self.selected.is_empty() { vec![id.clone()] } else { self.selected.clone() };
                    let on = !self.project.cards.iter().filter(|c| sel.contains(&c.id)).all(|c| c.commander);
                    for c in self.project.cards.iter_mut().filter(|c| sel.contains(&c.id)) {
                        c.commander = on;
                    }
                    self.changed();
                }
                "up" => self.move_card(-1),
                _ => self.move_card(1),
            }
        }
        // list keys: Up/Down select, Alt+Up/Down reorder, Del deletes
        let focused_text = ui.ctx().memory(|m| m.focused().is_some());
        let dialog_open = self.confirm.is_some() || self.dialogs.any_open() || self.tools.any_open();
        if !focused_text && !dialog_open {
            let (del, alt, nup, ndown) = ui.ctx().input(|i| (i.key_pressed(Key::Delete), i.modifiers.alt, i.num_presses(Key::ArrowUp), i.num_presses(Key::ArrowDown)));
            let (up, down) = (nup > 0, ndown > 0);
            if del {
                self.delete_selected(false);
            }
            if alt {
                if up {
                    self.move_card(-1);
                }
                if down {
                    self.move_card(1);
                }
            } else if (up || down) && !vis.is_empty() {
                let pos = self.current.as_ref().and_then(|id| vis.iter().position(|(i, _)| cards[*i].id == *id));
                let next = match pos {
                    None => 0,
                    Some(p) => (p as i64 + ndown as i64 - nup as i64).clamp(0, vis.len() as i64 - 1) as usize,
                };
                let id = cards[vis[next].0].id.clone();
                self.select(&id);
                self.drag_crop = None;
            }
        }
    }

    /// Files dropped on the window: an image becomes the current card's art,
    /// a .pfproj opens, a .txt/.dec opens in the decklist importer.
    fn dropped_files(&mut self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let rect = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            painter.rect_filled(rect, 0.0, Color32::from_black_alpha(150));
            let msg = if self.current.is_some() { "Drop an image to use it as this card's art\nor a project / decklist to open it" } else { "Drop a project or decklist to open it" };
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(22.0), Color32::WHITE);
        }
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        let Some(p) = files.into_iter().next() else { return };
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext == "pfproj" {
            self.guard(AfterConfirm::Open(p));
        } else if ["txt", "dec", "dck"].contains(&ext.as_str()) {
            dialogs::open_decklist(self);
            if let (Some(d), Ok(t)) = (self.dialogs.decklist.as_mut(), std::fs::read(&p)) {
                dialogs::set_decklist_text(d, String::from_utf8_lossy(&t).into_owned());
            }
        } else if util::IMAGE_EXT.contains(&ext.as_str()) {
            match self.current.clone() {
                Some(id) => {
                    self.set_art(&id, &p);
                    self.editor.forget_dims();
                    self.toast("Art replaced. Drag or scroll on the preview to adjust it.");
                }
                None => self.toast("Select a card first, then drop the image on it."),
            }
        } else {
            self.toast("ProxyForge can't open that kind of file.");
        }
    }

    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        let (pw, ph) = (render::BASE_W * PREVIEW_SCALE, render::BASE_H * PREVIEW_SCALE);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(pw, ph), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let cur = self.current_idx();
        match (&self.preview_tex, cur) {
            (Some(t), Some(i)) if self.preview_shown_for == self.project.cards[i].id || self.preview_shown_for.is_empty() || true => {
                painter.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            _ => {
                painter.rect_filled(rect, 12.0, ui.visuals().faint_bg_color);
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, if cur.is_none() { "No card selected" } else { "" }, egui::FontId::proportional(14.0), ui.visuals().weak_text_color());
            }
        }
        if let Some(i) = cur {
            editor::preview_interaction(self, ui, i, rect, &resp);
        }
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Drag the art to move it • scroll to zoom • double-click to crop").weak().small());
            ui.horizontal(|ui| {
                ui.add_space((pw - 300.0).max(0.0) / 2.0);
                if ui.button("Crop art…").clicked() {
                    dialogs::open_crop(self, ui.ctx());
                }
                if ui.button("Reset crop").clicked() {
                    if let Some(i) = cur {
                        self.project.cards[i].crop = None;
                        self.changed();
                    }
                }
                if ui.button("Save as PNG…").clicked() {
                    self.export_current_png();
                }
            });
            // jump between the two faces of a double-faced card
            if let Some(i) = cur {
                let c = &self.project.cards[i];
                let other = if !c.back.is_empty() && self.idx(&c.back).is_some() {
                    Some((c.back.clone(), "↻ Show the back"))
                } else {
                    self.project.cards.iter().find(|x| x.back == c.id).map(|x| (x.id.clone(), "↻ Show the front"))
                };
                if let Some((oid, label)) = other {
                    ui.add_space(4.0);
                    if ui.button(label).clicked() {
                        self.select(&oid);
                    }
                }
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let busy: Vec<&Job> = self.jobs.iter().filter(|j| !j.label.is_empty()).collect();
            if let Some(j) = busy.first() {
                ui.spinner();
                let done = j.done.load(std::sync::atomic::Ordering::Relaxed);
                if j.total > 0 {
                    ui.add(egui::ProgressBar::new(done as f32 / j.total as f32).desired_width(160.0).text(format!("{done}/{}", j.total)));
                }
                ui.label(&j.label);
            } else {
                ui.label(&self.status);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let total: i64 = self.project.cards.iter().filter(|c| !c.back_only).map(|c| c.copies.max(0)).sum();
                let cards = self.project.cards.clone();
                let ready = cards.iter().filter(|c| c.done || !self.issues(c).any()).count();
                ui.label(RichText::new(format!("{} cards • {ready} ready • {total} to print", cards.len())).weak());
            });
        });
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let name = self.project.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Untitled".into());
        let t = format!("{}{name} — ProxyForge", if self.dirty { "• " } else { "" });
        if t != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.clone()));
            self.title = t;
        }
    }

    fn autosave(&mut self) {
        if self.last_autosave.elapsed() < AUTOSAVE {
            return;
        }
        self.last_autosave = Instant::now();
        if self.dirty && !self.project.cards.is_empty() {
            let p = self.autosave_path(None);
            if self.project.write_backup(&p).is_ok() {
                self.status = "Autosaved.".into();
            }
        }
    }
}

fn ui_mods(resp: &egui::Response) -> Modifiers {
    resp.ctx.input(|i| i.modifiers)
}

impl eframe::App for App {
    /// Paint any not-yet-drawn area in the panel color instead of black (window/panel resizing).
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // close handling
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty && !self.project.cards.is_empty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Unsaved(AfterConfirm::Quit));
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.poll_jobs(ctx);
        self.poll_preview(ctx);
        self.dropped_files(ctx);
        self.shortcuts(ctx);
        self.poll_updates(ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.help_open = !self.help_open;
        }

        egui::TopBottomPanel::top("menu").show(ctx, |ui| self.menu_bar(ui));
        if self.update_avail.is_some() && (!self.update_hidden || self.update_dl.is_some()) {
            let fill = if self.dark { Color32::from_rgb(28, 52, 84) } else { Color32::from_rgb(222, 236, 252) };
            egui::TopBottomPanel::top("update").frame(egui::Frame::side_top_panel(&ctx.style()).fill(fill).inner_margin(egui::Margin::symmetric(10, 6))).show(ctx, |ui| self.update_bar(ui));
        }
        egui::TopBottomPanel::top("toolbar").frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(10, 8))).show(ctx, |ui| self.toolbar(ui));
        egui::TopBottomPanel::bottom("status").frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(10, 5))).show(ctx, |ui| self.status_bar(ui));
        egui::SidePanel::left("list").resizable(true).default_width(470.0).width_range(300.0..=800.0).show(ctx, |ui| {
            ui.add_space(6.0);
            self.card_list(ui);
        });
        egui::SidePanel::right("preview").resizable(false).exact_width(render::BASE_W * PREVIEW_SCALE + 24.0).show(ctx, |ui| {
            ui.add_space(8.0);
            self.preview_panel(ui);
        });
        egui::CentralPanel::default().show(ctx, |ui| editor::show(self, ui));

        dialogs::show_all(self, ctx);
        crate::help::show(self, ctx);
        crate::tools::show(self, ctx);
        crate::qol::unused_ui(self, ctx);
        crate::qol::toast_ui(self, ctx);
        crate::precons::ui(self, ctx);
        crate::tokens::ui(self, ctx);
        crate::qol::viewer_ui(self, ctx);
        crate::qol::palette_ui(self, ctx);
        if let Some(t) = &self.toast {
            if Instant::now() > t.until {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if let Some(t) = self.last_change {
            if t.elapsed() > Duration::from_millis(700) {
                self.snapshot();
            } else {
                ctx.request_repaint_after(Duration::from_millis(750));
            }
        }
        self.request_preview(ctx);
        self.autosave();
        self.update_title(ctx);
    }
}

pub const MARKUP_HELP: &str = "Rules text markup

{T} {Q}  tap / untap
{W} {U} {B} {R} {G} {C}  mana
{1} {2} {X} {10}  generic mana
{W/U} {2/W} {W/P}  hybrid, two-generic, Phyrexian
{E} {S}  energy, snow
~  the card's name (proxy name)
~~  short name (before the comma)
<i>text</i>  italic
<b>text</b>  bold
(text)  reminder text, italic automatically

Flavor text goes in its own box and is always italic.
An empty line in the rules text adds paragraph spacing.

Planeswalkers: one ability per row. Leave the cost empty for a static ability.
4 abilities switch to the tall four-ability frame.

Preview: drag the art to move it, scroll on the art to zoom, double-click to crop.

Shortcuts: Ctrl+Z undo, Ctrl+Y redo, Ctrl+S save, Ctrl+N new card, Ctrl+D duplicate,
Ctrl+F search Scryfall, Ctrl+E edit many cards, Ctrl+M mark done, Ctrl+P export.";
