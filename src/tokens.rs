//! Built-in common tokens: made right away, offline, with the right rules text.
//! With internet they can also be looked up on Scryfall for official art, falling back to
//! the built-in version (Banana, for example, has no official token card).

use crate::app::App;
use crate::model::Card;
use eframe::egui::{self, RichText};

pub struct Tok {
    pub name: &'static str,
    /// subtypes after "Token …— "
    pub kind: &'static str,
    pub type_line: &'static str,
    pub text: &'static str,
    /// W U B R G A (artifact) C (colorless)
    pub color: &'static str,
    pub pt: (&'static str, &'static str),
    /// extra Scryfall search filters to find the official token
    pub filters: &'static str,
    pub group: &'static str,
}

const fn t(group: &'static str, name: &'static str, type_line: &'static str, text: &'static str, color: &'static str, pt: (&'static str, &'static str), filters: &'static str) -> Tok {
    Tok { name, kind: name, type_line, text, color, pt, filters, group }
}

pub const TOKENS: &[Tok] = &[
    // ---- artifacts and other non-creatures
    t("Artifacts", "Treasure", "Token Artifact — Treasure", "{T}, Sacrifice this token: Add one mana of any color.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Food", "Token Artifact — Food", "{2}, {T}, Sacrifice this token: You gain 3 life.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Clue", "Token Artifact — Clue", "{2}, Sacrifice this token: Draw a card.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Blood", "Token Artifact — Blood", "{1}, {T}, Discard a card, Sacrifice this token: Draw a card.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Gold", "Token Artifact — Gold", "Sacrifice this token: Add one mana of any color.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Map", "Token Artifact — Map", "{1}, {T}, Sacrifice this token: Target creature you control explores. Activate only as a sorcery.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Powerstone", "Token Artifact — Powerstone", "{T}: Add {C}. This mana can't be spent to cast a nonartifact spell.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Junk", "Token Artifact — Junk", "{T}, Sacrifice this token: Exile the top card of your library. You may play that card this turn. Activate only as a sorcery.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Lander", "Token Artifact — Lander", "{2}, {T}, Sacrifice this token: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Banana", "Token Artifact — Banana", "{T}, Sacrifice this token: Add {R} or {G}. You gain 2 life.", "A", ("", ""), "t:artifact"),
    t("Artifacts", "Shard", "Token Enchantment — Shard", "{2}, Sacrifice this token: Scry 1, then draw a card.", "C", ("", ""), "t:enchantment"),
    // ---- white
    t("White creatures", "Soldier", "Token Creature — Soldier", "", "W", ("1", "1"), "c:w pow=1 tou=1"),
    t("White creatures", "Human", "Token Creature — Human", "", "W", ("1", "1"), "c:w pow=1 tou=1"),
    t("White creatures", "Spirit", "Token Creature — Spirit", "Flying", "W", ("1", "1"), "c:w pow=1 tou=1 kw:flying"),
    t("White creatures", "Bird", "Token Creature — Bird", "Flying", "W", ("1", "1"), "c:w pow=1 tou=1 kw:flying"),
    t("White creatures", "Cat", "Token Creature — Cat", "", "W", ("2", "2"), "c:w pow=2 tou=2"),
    t("White creatures", "Angel", "Token Creature — Angel", "Flying", "W", ("4", "4"), "c:w pow=4 tou=4 kw:flying"),
    // ---- blue
    t("Blue creatures", "Drake", "Token Creature — Drake", "Flying", "U", ("2", "2"), "c:u pow=2 tou=2 kw:flying"),
    t("Blue creatures", "Faerie", "Token Creature — Faerie", "Flying", "U", ("1", "1"), "c:u pow=1 tou=1 kw:flying"),
    // ---- black
    t("Black creatures", "Zombie", "Token Creature — Zombie", "", "B", ("2", "2"), "c:b pow=2 tou=2"),
    t("Black creatures", "Rat", "Token Creature — Rat", "", "B", ("1", "1"), "c:b pow=1 tou=1"),
    t("Black creatures", "Bat", "Token Creature — Bat", "Flying", "B", ("1", "1"), "c:b pow=1 tou=1 kw:flying"),
    // ---- red
    t("Red creatures", "Goblin", "Token Creature — Goblin", "", "R", ("1", "1"), "c:r pow=1 tou=1"),
    t("Red creatures", "Devil", "Token Creature — Devil", "When this token dies, it deals 1 damage to any target.", "R", ("1", "1"), "c:r pow=1 tou=1"),
    t("Red creatures", "Dragon", "Token Creature — Dragon", "Flying", "R", ("4", "4"), "c:r pow=4 tou=4 kw:flying"),
    // ---- green
    t("Green creatures", "Saproling", "Token Creature — Saproling", "", "G", ("1", "1"), "c:g pow=1 tou=1"),
    t("Green creatures", "Insect", "Token Creature — Insect", "", "G", ("1", "1"), "c:g pow=1 tou=1"),
    t("Green creatures", "Squirrel", "Token Creature — Squirrel", "", "G", ("1", "1"), "c:g pow=1 tou=1"),
    t("Green creatures", "Elf Warrior", "Token Creature — Elf Warrior", "", "G", ("1", "1"), "c:g pow=1 tou=1"),
    t("Green creatures", "Wolf", "Token Creature — Wolf", "", "G", ("2", "2"), "c:g pow=2 tou=2"),
    t("Green creatures", "Beast", "Token Creature — Beast", "", "G", ("3", "3"), "c:g pow=3 tou=3"),
    t("Green creatures", "Plant", "Token Creature — Plant", "Defender", "G", ("0", "1"), "c:g pow=0 tou=1"),
    t("Green creatures", "Ape", "Token Creature — Ape", "", "G", ("1", "1"), "c:g pow=1 tou=1"),
    t("Green creatures", "Monkey", "Token Creature — Monkey", "", "G", ("2", "2"), "c:g pow=2 tou=2"),
    // ---- colorless
    t("Artifact creatures", "Thopter", "Token Artifact Creature — Thopter", "Flying", "A", ("1", "1"), "t:artifact pow=1 tou=1 kw:flying"),
    t("Artifact creatures", "Servo", "Token Artifact Creature — Servo", "", "A", ("1", "1"), "t:artifact pow=1 tou=1"),
    t("Artifact creatures", "Construct", "Token Artifact Creature — Construct", "", "A", ("1", "1"), "t:artifact pow=1 tou=1"),
    t("Artifact creatures", "Golem", "Token Artifact Creature — Golem", "", "A", ("3", "3"), "t:artifact pow=3 tou=3"),
];

/// The built-in token with this name (and, when the list gives them, matching power/toughness).
pub fn find(name: &str, filters: &str) -> Option<&'static Tok> {
    let n = name.trim().to_lowercase();
    let want = |k: &str| filters.split_whitespace().find_map(|f| f.strip_prefix(k)).map(|v| v.to_string());
    let (pw, tg) = (want("pow="), want("tou="));
    let all: Vec<&Tok> = TOKENS.iter().filter(|t| t.name.to_lowercase() == n || t.kind.to_lowercase() == n).collect();
    all.iter().copied().find(|t| pw.as_ref().is_none_or(|p| p == t.pt.0) && tg.as_ref().is_none_or(|x| x == t.pt.1)).or(all.first().copied())
}

pub fn make(t: &Tok, copies: i64) -> Card {
    let mut c = Card::default();
    c.name = t.name.to_string();
    c.original_name = t.name.to_string();
    c.type_line = t.type_line.to_string();
    c.rules_text = t.text.to_string();
    c.color = t.color.to_string();
    c.power = t.pt.0.to_string();
    c.toughness = t.pt.1.to_string();
    c.token = true;
    c.rarity = "T".into();
    c.copies = copies.max(1);
    c
}

/// The choice as a decklist "Tokens:" section (for the Scryfall lookup).
pub fn as_list(pick: &[(usize, i64)]) -> String {
    let mut s = String::from("Tokens:\n");
    for (i, n) in pick {
        let t = &TOKENS[*i];
        s += &format!("{n} {} [{}]\n", t.name, t.filters);
    }
    s
}

// ============================================================================= window
pub struct TokenDlg {
    counts: Vec<i64>,
    art: bool,
}

pub fn open(app: &mut App) {
    if app.token_dlg.is_none() {
        app.token_dlg = Some(TokenDlg { counts: vec![0; TOKENS.len()], art: true });
    }
}

pub fn ui(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.token_dlg.take() else { return };
    let mut open = true;
    let mut done = false;
    let mut cancel = false;
    egui::Window::new("Add common tokens")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(700.0)
        .default_pos(ctx.content_rect().center() - egui::vec2(350.0, 280.0))
        .show(ctx, |ui| {
            ui.label(RichText::new("Set how many of each to print, then Add.").weak());
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                let mut group = "";
                for (i, t) in TOKENS.iter().enumerate() {
                    if t.group != group {
                        group = t.group;
                        ui.add_space(6.0);
                        ui.label(RichText::new(group).strong());
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut d.counts[i]).range(0..=99).speed(0.1));
                        let pt = if t.pt.0.is_empty() { String::new() } else { format!(" {}/{}", t.pt.0, t.pt.1) };
                        ui.label(RichText::new(format!("{}{pt}", t.name)).strong());
                        let tip = if t.text.is_empty() { t.type_line.to_string() } else { format!("{} — {}", t.type_line, t.text) };
                        ui.add(egui::Label::new(RichText::new(t.text).weak().small()).truncate()).on_hover_text(tip);
                    });
                }
            });
            ui.add_space(8.0);
            ui.checkbox(&mut d.art, "Use the official token art from Scryfall (needs internet)")
                .on_hover_text("Tokens Scryfall doesn't have, like Banana, are made from the built-in version.");
            ui.add_space(6.0);
            let n: i64 = d.counts.iter().sum();
            ui.horizontal(|ui| {
                ui.weak(format!("{n} token card(s) to print"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::dialogs::primary(ui, "Add", n > 0) {
                        done = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        });
    if done {
        let pick: Vec<(usize, i64)> = d.counts.iter().enumerate().filter(|(_, n)| **n > 0).map(|(i, n)| (i, *n)).collect();
        let grouped = !app.category_order().is_empty();
        if d.art {
            crate::dialogs::import_list_now(app, &as_list(&pick), grouped);
        } else {
            let cards: Vec<Card> = pick
                .iter()
                .map(|(i, n)| {
                    let mut c = make(&TOKENS[*i], *n);
                    if grouped {
                        c.category = "Tokens".into();
                    }
                    c
                })
                .collect();
            app.add_cards(cards);
        }
        return;
    }
    if open && !cancel {
        app.token_dlg = Some(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lookup() {
        assert_eq!(find("banana", "").unwrap().color, "A");
        assert_eq!(find("Spirit", "c:w pow=1 tou=1").unwrap().text, "Flying");
        assert_eq!(find("Ape", "pow=1 tou=1").unwrap().pt, ("1", "1"));
        assert!(find("Nothing", "").is_none());
        let c = make(find("Treasure", "").unwrap(), 3);
        assert!(c.is_token() && c.copies == 3);
        let l = as_list(&[(0, 2)]);
        let t = crate::scryfall::parse_tokens(&l);
        assert_eq!((t[0].name.as_str(), t[0].qty), ("Treasure", 2));
    }
}
