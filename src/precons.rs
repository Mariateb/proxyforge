//! Import > Precon deck: browse every preconstructed deck (Commander decks, theme decks,
//! intro packs, challenger decks, Jumpstart, Secret Lair…) from MTGJSON's deck lists, then
//! hand the chosen list to the decklist import, with exact set codes and collector numbers.

use crate::app::App;
use eframe::egui::{self, RichText};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LIST_URL: &str = "https://mtgjson.com/api/v5/DeckList.json";
const DECK_URL: &str = "https://mtgjson.com/api/v5/decks/";
/// the list of decks is downloaded again after a week
const LIST_MAX_AGE: u64 = 7 * 24 * 3600;

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(90))
        .try_proxy_from_env(true)
        .user_agent(concat!("ProxyForge/", env!("CARGO_PKG_VERSION"), " (precon import)"))
        .build()
});

#[derive(Clone, Debug, PartialEq)]
pub struct DeckInfo {
    pub code: String,
    pub file: String,
    pub name: String,
    pub date: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub qty: i64,
    pub name: String,
    pub set: String,
    pub number: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deck {
    pub name: String,
    pub commander: Vec<Line>,
    pub main: Vec<Line>,
    pub side: Vec<Line>,
    pub tokens: Vec<Line>,
}

impl Deck {
    pub fn count(lines: &[Line]) -> i64 {
        lines.iter().map(|l| l.qty).sum()
    }
}

// ============================================================================= data
fn cache_dir() -> PathBuf {
    crate::model::config_dir().join("precons")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn fetch(url: &str) -> Result<Value, String> {
    AGENT
        .get(url)
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(404, _) => "This deck isn't available any more.".to_string(),
            ureq::Error::Status(code, _) => format!("MTGJSON answered with error {code}. Try again later."),
            ureq::Error::Transport(t) => format!("Could not reach MTGJSON ({t}). Check your internet connection."),
        })?
        .into_json()
        .map_err(|e| format!("Unexpected answer from MTGJSON: {e}"))
}

pub fn parse_list(v: &Value) -> Vec<DeckInfo> {
    let s = |x: &Value, k: &str| x[k].as_str().unwrap_or_default().to_string();
    let mut out: Vec<DeckInfo> = v["data"]
        .as_array()
        .map(|a| a.iter().map(|d| DeckInfo { code: s(d, "code"), file: s(d, "fileName"), name: s(d, "name"), date: s(d, "releaseDate"), kind: s(d, "type") }).filter(|d| !d.file.is_empty() && !d.name.is_empty()).collect())
        .unwrap_or_default();
    // newest first
    out.sort_by(|a, b| b.date.cmp(&a.date).then(a.name.cmp(&b.name)));
    out
}

/// The list of decks: from the cache when it's recent, else downloaded (falling back to
/// an old cache when offline).
fn load_list(refresh: bool) -> Result<Vec<DeckInfo>, String> {
    let path = cache_dir().join("DeckList.json");
    let cached = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let age = cached.as_ref().and_then(|c| c["fetched"].as_u64()).map(|t| now().saturating_sub(t)).unwrap_or(u64::MAX);
    if let Some(c) = &cached {
        if !refresh && age < LIST_MAX_AGE {
            return Ok(parse_list(&c["list"]));
        }
    }
    match fetch(LIST_URL) {
        Ok(v) => {
            let _ = std::fs::create_dir_all(cache_dir());
            let _ = std::fs::write(&path, serde_json::json!({ "fetched": now(), "list": v }).to_string());
            Ok(parse_list(&v))
        }
        Err(e) => match cached {
            Some(c) => Ok(parse_list(&c["list"])),
            None => Err(e),
        },
    }
}

/// Cards of one board, with the second faces of double-faced cards left out and repeated
/// printings added together.
fn board(v: &Value) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    let mut at: HashMap<(String, String, String), usize> = HashMap::new();
    for c in v.as_array().map(|a| a.as_slice()).unwrap_or_default() {
        if c["side"].as_str().is_some_and(|s| s != "a") {
            continue;
        }
        let name = c["name"].as_str().unwrap_or_default().to_string();
        if name.is_empty() {
            continue;
        }
        let set = c["setCode"].as_str().unwrap_or_default().to_string();
        let number = c["number"].as_str().unwrap_or_default().to_string();
        let qty = c["count"].as_i64().unwrap_or(1).max(1);
        let key = (name.to_lowercase(), set.to_lowercase(), number.clone());
        match at.get(&key) {
            Some(&i) => out[i].qty += qty,
            None => {
                at.insert(key, out.len());
                out.push(Line { qty, name, set, number });
            }
        }
    }
    out
}

pub fn parse_deck(v: &Value) -> Deck {
    let d = &v["data"];
    Deck { name: d["name"].as_str().unwrap_or_default().to_string(), commander: board(&d["commander"]), main: board(&d["mainBoard"]), side: board(&d["sideBoard"]), tokens: board(&d["tokens"]) }
}

fn load_deck(file: &str) -> Result<Deck, String> {
    let safe: String = file.chars().filter(|c| c.is_ascii_alphanumeric() || "_-.".contains(*c)).collect();
    let path = cache_dir().join(format!("{safe}.json"));
    if let Some(v) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        return Ok(parse_deck(&v));
    }
    let v = fetch(&format!("{DECK_URL}{safe}.json"))?;
    let deck = parse_deck(&v);
    // keep only what we use, the full file has every card's complete data
    let slim = |ls: &[Line]| ls.iter().map(|l| serde_json::json!({"count": l.qty, "name": l.name, "setCode": l.set, "number": l.number})).collect::<Vec<_>>();
    let small = serde_json::json!({"data": {"name": deck.name, "commander": slim(&deck.commander), "mainBoard": slim(&deck.main), "sideBoard": slim(&deck.side), "tokens": slim(&deck.tokens)}});
    let _ = std::fs::create_dir_all(cache_dir());
    let _ = std::fs::write(&path, small.to_string());
    Ok(deck)
}

/// The deck as a decklist the import understands.
pub fn to_text(d: &Deck, side: bool, tokens: bool) -> String {
    let mut t = String::new();
    let mut part = |title: &str, lines: &[Line]| {
        if lines.is_empty() {
            return;
        }
        if !t.is_empty() {
            t.push('\n');
        }
        t += &format!("{title}:\n");
        for l in lines {
            if l.set.is_empty() || l.number.is_empty() {
                t += &format!("{} {}\n", l.qty, l.name);
            } else {
                t += &format!("{} {} ({}) {}\n", l.qty, l.name, l.set.to_uppercase(), l.number);
            }
        }
    };
    part("Commander", &d.commander);
    part("Deck", &d.main);
    if side {
        part("Sideboard", &d.side);
    }
    if tokens {
        // looked up by set and number like the other cards, not by name like "Tokens:"
        part("Tokens included", &d.tokens);
    }
    t
}

// ============================================================================= window
pub struct PreconDlg {
    list: Vec<DeckInfo>,
    list_err: String,
    list_job: Option<Receiver<Result<Vec<DeckInfo>, String>>>,
    query: String,
    kind: String,
    picked: Option<DeckInfo>,
    deck: Option<(String, Result<Deck, String>)>,
    deck_job: Option<(String, Receiver<Result<Deck, String>>)>,
    side: bool,
    tokens: bool,
}

fn start_list(d: &mut PreconDlg, refresh: bool) {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(load_list(refresh));
    });
    d.list_job = Some(rx);
    d.list_err.clear();
}

pub fn open(app: &mut App) {
    if app.precon.is_some() {
        return;
    }
    let mut d = PreconDlg { list: vec![], list_err: String::new(), list_job: None, query: String::new(), kind: String::new(), picked: None, deck: None, deck_job: None, side: false, tokens: true };
    start_list(&mut d, false);
    app.precon = Some(d);
}

fn matches(d: &DeckInfo, q: &str, kind: &str) -> bool {
    if !kind.is_empty() && d.kind != kind {
        return false;
    }
    q.split_whitespace().all(|w| {
        let w = w.to_lowercase();
        d.name.to_lowercase().contains(&w) || d.code.to_lowercase() == w || d.date.starts_with(&w) || d.kind.to_lowercase().contains(&w)
    })
}

pub fn ui(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.precon.take() else { return };
    // background jobs
    if let Some(rx) = &d.list_job {
        match rx.try_recv() {
            Ok(Ok(l)) => {
                d.list = l;
                d.list_job = None;
            }
            Ok(Err(e)) => {
                d.list_err = e;
                d.list_job = None;
            }
            Err(_) => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }
    if let Some((file, rx)) = &d.deck_job {
        match rx.try_recv() {
            Ok(r) => {
                d.deck = Some((file.clone(), r));
                d.deck_job = None;
            }
            Err(_) => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }
    let mut open = true;
    let mut close = false;
    let mut next = false;
    let mut go: Option<(String, String, String)> = None;
    egui::Window::new("Import a precon deck")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([820.0, 560.0])
        .min_width(640.0)
        .min_height(380.0)
        .default_pos(ctx.content_rect().center() - egui::vec2(410.0, 280.0))
        .show(ctx, |ui| {
            // kinds with their counts, most common first
            let mut kinds: Vec<(String, usize)> = vec![];
            for x in &d.list {
                match kinds.iter_mut().find(|k| k.0 == x.kind) {
                    Some(k) => k.1 += 1,
                    None => kinds.push((x.kind.clone(), 1)),
                }
            }
            kinds.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut d.query).desired_width(280.0).hint_text("🔍 Deck name, set code or year"));
                let label = if d.kind.is_empty() { "All kinds of decks".to_string() } else { d.kind.clone() };
                egui::ComboBox::from_id_salt("pkind").width(210.0).selected_text(label).show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.kind, String::new(), format!("All kinds of decks ({})", d.list.len()));
                    for (k, n) in &kinds {
                        ui.selectable_value(&mut d.kind, k.clone(), format!("{k} ({n})"));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(d.list_job.is_none(), egui::Button::new("↻ Refresh")).on_hover_text("Download the list of decks again (it is refreshed every week on its own)").clicked() {
                        start_list(&mut d, true);
                    }
                });
            });
            ui.add_space(6.0);
            let shown: Vec<DeckInfo> = d.list.iter().filter(|x| matches(x, &d.query, &d.kind)).cloned().collect();
            let footer = 40.0;
            let h = (ui.available_height() - footer).max(200.0);
            ui.horizontal_top(|ui| {
                // ---- list
                let lw = (ui.available_width() * 0.55).max(300.0);
                ui.allocate_ui_with_layout(egui::vec2(lw, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_min_size(egui::vec2(lw - 14.0, h - 14.0));
                        if d.list_job.is_some() && d.list.is_empty() {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Getting the list of decks…");
                            });
                        } else if !d.list_err.is_empty() && d.list.is_empty() {
                            ui.colored_label(ui.visuals().warn_fg_color, &d.list_err);
                            if ui.button("Try again").clicked() {
                                start_list(&mut d, true);
                            }
                        } else if shown.is_empty() {
                            ui.weak("No deck matches the search.");
                        } else {
                            let row_h = 38.0;
                            egui::ScrollArea::vertical().id_salt("plist").auto_shrink([false, false]).show_rows(ui, row_h, shown.len(), |ui, range| {
                                for x in &shown[range] {
                                    let sel = d.picked.as_ref().is_some_and(|p| p.file == x.file);
                                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::click());
                                    let v = ui.visuals();
                                    if sel {
                                        ui.painter().rect_filled(rect, 4.0, v.selection.bg_fill);
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(rect, 4.0, v.widgets.hovered.weak_bg_fill);
                                    }
                                    let p = ui.painter().with_clip_rect(rect.shrink(2.0));
                                    p.text(rect.left_top() + egui::vec2(8.0, 4.0), egui::Align2::LEFT_TOP, &x.name, egui::FontId::proportional(14.5), v.strong_text_color());
                                    let sub = format!("{} • {} • {}", x.kind, x.code, x.date.get(..4).unwrap_or(&x.date));
                                    p.text(rect.left_top() + egui::vec2(8.0, 21.0), egui::Align2::LEFT_TOP, sub, egui::FontId::proportional(12.0), v.weak_text_color());
                                    if resp.clicked() && !sel {
                                        d.picked = Some(x.clone());
                                        if d.deck.as_ref().is_none_or(|(f, _)| *f != x.file) {
                                            let (tx, rx) = channel();
                                            let file = x.file.clone();
                                            std::thread::spawn(move || {
                                                let _ = tx.send(load_deck(&file));
                                            });
                                            d.deck_job = Some((x.file.clone(), rx));
                                            d.deck = None;
                                        }
                                    }
                                }
                            });
                        }
                    });
                });
                // ---- details
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_min_size(egui::vec2(ui.available_width(), h - 14.0));
                        let Some(p) = d.picked.clone() else {
                            ui.add_space(20.0);
                            ui.vertical_centered(|ui| ui.weak("Pick a deck on the left."));
                            return;
                        };
                        ui.label(RichText::new(&p.name).size(18.0).strong());
                        ui.weak(format!("{} • {} • released {}", p.kind, p.code, p.date));
                        ui.add_space(8.0);
                        match &d.deck {
                            None => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Getting the deck…");
                                });
                            }
                            Some((_, Err(e))) => {
                                ui.colored_label(ui.visuals().warn_fg_color, e);
                            }
                            Some((_, Ok(deck))) => {
                                let deck = deck.clone();
                                if !deck.commander.is_empty() {
                                    ui.label(RichText::new("Commander").strong());
                                    for c in &deck.commander {
                                        ui.label(format!("👑 {}", c.name.split(" // ").next().unwrap_or(&c.name)));
                                    }
                                    ui.add_space(6.0);
                                }
                                let (nm, ns, nt) = (Deck::count(&deck.main) + Deck::count(&deck.commander), Deck::count(&deck.side), Deck::count(&deck.tokens));
                                ui.label(format!("{nm} cards ({} different)", deck.main.len() + deck.commander.len()));
                                if ns > 0 {
                                    ui.checkbox(&mut d.side, format!("Also the {ns} extra / sideboard card(s)"));
                                }
                                if nt > 0 {
                                    ui.checkbox(&mut d.tokens, format!("The {nt} token(s) that come with it"));
                                }
                                ui.add_space(6.0);
                                egui::ScrollArea::vertical().id_salt(("pcards", &p.file)).auto_shrink([false, false]).max_height((ui.available_height() - 4.0).max(60.0)).show(ui, |ui| {
                                    for l in &deck.main {
                                        ui.label(RichText::new(format!("{}  {}", l.qty, l.name)).size(12.5));
                                    }
                                });
                                let text = to_text(&deck, d.side, d.tokens);
                                let title = format!("{} ({}, {})", p.name, p.kind, p.date.get(..4).unwrap_or(&p.date));
                                go = Some((text, p.name.clone(), title));
                            }
                        }
                    });
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.weak("Deck lists from MTGJSON. Cards are looked up on Scryfall in the next step.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::dialogs::primary(ui, "Next: proxies or real pictures…", go.is_some()) {
                        next = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
    if next {
        if let Some((text, deck, title)) = go {
            crate::dialogs::open_decklist_with(app, text, deck, title);
            return;
        }
    }
    if open && !close {
        app.precon = Some(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn deck_to_text() {
        let v = json!({"data": {
            "name": "Quantum Quandrix",
            "commander": [{"count": 1, "name": "Adrix and Nev, Twincasters", "setCode": "C21", "number": "9", "side": null}],
            "mainBoard": [
                {"count": 1, "name": "Sol Ring", "setCode": "C21", "number": "263"},
                {"count": 5, "name": "Island", "setCode": "C21", "number": "290"},
                {"count": 2, "name": "Island", "setCode": "C21", "number": "290"},
                {"count": 1, "name": "Esika, God of the Tree // The Prismatic Bridge", "setCode": "KHM", "number": "168", "side": "a"},
                {"count": 1, "name": "Esika, God of the Tree // The Prismatic Bridge", "setCode": "KHM", "number": "168", "side": "b"}
            ],
            "sideBoard": [{"count": 1, "name": "Extra", "setCode": "C21", "number": "1"}],
            "tokens": [{"name": "Fractal", "setCode": "TC21", "number": "3"}]
        }});
        let d = parse_deck(&v);
        assert_eq!(d.main.len(), 3);
        assert_eq!(d.main[1].qty, 7);
        let t = to_text(&d, false, true);
        assert!(t.starts_with("Commander:\n1 Adrix and Nev, Twincasters (C21) 9\n"));
        assert!(!t.contains("Extra"));
        let e = crate::scryfall::parse_decklist(&t);
        assert_eq!(e.len(), 5);
        assert!(e[0].commander && !e[1].commander);
        assert_eq!((e[1].set.as_str(), e[1].number.as_str()), ("c21", "263"));
        assert_eq!(e[3].name, "Esika, God of the Tree");
        assert_eq!((e[4].name.as_str(), e[4].set.as_str()), ("Fractal", "tc21"));
        assert!(crate::scryfall::parse_tokens(&t).is_empty());
        assert!(to_text(&d, true, false).contains("Sideboard:\n1 Extra"));
    }

    #[test]
    fn proxy_names() {
        let e = crate::scryfall::parse_decklist("1 Sol Ring = Hakkero\n2 Island | Lake");
        assert_eq!((e[0].name.as_str(), e[0].proxy.as_str()), ("Sol Ring", "Hakkero"));
        assert_eq!((e[1].name.as_str(), e[1].proxy.as_str()), ("Island", "Lake"));
    }

    #[test]
    fn list_sorted() {
        let l = parse_list(&json!({"data": [
            {"code": "C20", "fileName": "A_C20", "name": "Old", "releaseDate": "2020-04-17", "type": "Commander Deck"},
            {"code": "C21", "fileName": "B_C21", "name": "New", "releaseDate": "2021-04-23", "type": "Commander Deck"}
        ]}));
        assert_eq!(l[0].name, "New");
        assert!(matches(&l[1], "old 2020", "Commander Deck"));
        assert!(!matches(&l[1], "old", "Theme Deck"));
    }
}

#[cfg(test)]
mod category_tests {
    use crate::scryfall::{category_name, parse_decklist, parse_tokens};

    #[test]
    fn section_titles() {
        assert_eq!(category_name("Ramp (cheap ones):"), "Ramp");
        assert_eq!(category_name("Deck:"), "");
        assert_eq!(category_name("Tokens included:"), "Tokens");
        assert_eq!(category_name("commander:"), "Commander");
        let t = "Commander:\n1 Kibo, Uktabi Prince\n\nMonkeys and Apes:\n1 Kird Ape\n\nDeck:\n1 Sol Ring\n\nTokens:\n2 Ape [pow=1]\n";
        let e = parse_decklist(t);
        let cats: Vec<&str> = e.iter().map(|x| x.category.as_str()).collect();
        assert_eq!(cats, ["Commander", "Monkeys and Apes", ""]);
        assert_eq!(parse_tokens(t)[0].category, "Tokens");
    }

    #[test]
    fn export_keeps_categories() {
        let mk = |name: &str, cat: &str| crate::model::Card { name: name.into(), original_name: name.into(), category: cat.into(), copies: 1, ..Default::default() };
        let cards = vec![mk("Sol Ring", ""), mk("Kird Ape", "Monkeys"), mk("Tree Monkey", "Monkeys"), mk("Abrade", "Removal")];
        let t = crate::tools::decklist_text(&cards, false, false);
        assert_eq!(t, "1 Sol Ring\n\nMonkeys:\n1 Kird Ape\n1 Tree Monkey\n\nRemoval:\n1 Abrade\n");
        let e = parse_decklist(&t);
        assert_eq!(e.iter().map(|x| x.category.as_str()).collect::<Vec<_>>(), ["", "Monkeys", "Monkeys", "Removal"]);
    }
}
