//! Card and project data, stored as JSON (`.pfproj`), compatible with the Python version.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const COLORS: [&str; 8] = ["W", "U", "B", "R", "G", "M", "A", "C"];
/// A custom frame color, stored as "#RRGGBB".
pub fn parse_hex(c: &str) -> Option<[u8; 3]> {
    let h = c.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

pub fn color_name(c: &str) -> &'static str {
    match c {
        "W" => "White",
        "U" => "Blue",
        "B" => "Black",
        "R" => "Red",
        "G" => "Green",
        "M" => "Gold (multicolor)",
        "A" => "Artifact",
        "C" => "Colorless",
        _ => "",
    }
}
pub const RARITIES: [(&str, &str); 7] = [
    ("", "None"),
    ("C", "Common"),
    ("U", "Uncommon"),
    ("R", "Rare"),
    ("M", "Mythic"),
    ("S", "Special"),
    ("T", "Token"),
];
pub const DEFAULT_COPYRIGHT: &str = "PROXY — NOT FOR SALE";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Ability {
    pub cost: String,
    pub text: String,
}

/// The other half of a two-part card: the Adventure or Omen spell, the right half of a
/// Split card, the second door of a Room, the bottom half of an Aftermath card.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Half {
    pub name: String,
    pub cost: String,
    pub type_line: String,
    pub rules: String,
    /// frame color code ("" = the card's own color)
    pub color: String,
    /// its own picture ("" = the card's art)
    pub art_path: String,
}

impl Half {
    pub fn is_empty(&self) -> bool {
        *self == Half::default()
    }
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// Looks that hold two cards in one (they use [`Card::half`]).
pub fn two_part(frame: &str) -> bool {
    matches!(frame, "adventure" | "omen" | "split" | "room" | "aftermath")
}

/// Looks printed sideways on the card.
pub fn sideways(frame: &str) -> bool {
    matches!(frame, "battle" | "split" | "room" | "aftermath")
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Default for Crop {
    fn default() -> Self {
        Crop { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }
    }
}

pub fn new_id() -> String {
    format!("{:012x}", fastrand::u64(..) & 0xffff_ffff_ffff)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub original_name: String,
    pub show_original_name: bool,
    pub mana_cost: String,
    pub type_line: String,
    /// The frame look: normal | planeswalker | saga | dungeon | designation (Monarch).
    pub frame: String,
    /// Token touches on any look: token frame (rounded art window), centered gold name.
    pub token: bool,
    pub borderless: bool,
    pub big_symbol: bool,
    pub color: String,
    pub color2: String,
    pub land: bool,
    pub legendary: bool,
    pub rules_text: String,
    pub flavor_text: String,
    pub power: String,
    pub toughness: String,
    pub loyalty: String,
    pub abilities: Vec<Ability>,
    pub art_path: String,
    pub crop: Option<Crop>,
    pub artist: String,
    pub set_code: String,
    pub collector_number: String,
    pub rarity: String,
    pub language: String,
    pub set_symbol_path: String,
    pub copyright: String,
    pub auto_italic_reminder: bool,
    pub center_text: bool,
    pub name_size: f32,
    pub type_size: f32,
    pub text_size: f32,
    pub copies: i64,
    pub notes: String,
    pub scryfall_id: String,
    pub face: i64,
    pub original_flavor: String,
    pub done: bool,
    /// Id of the card printed on the back of this one (double-faced cards, two-sided tokens).
    pub back: String,
    /// Only printed as another card's back, never on its own.
    pub back_only: bool,
    /// Darker "back face" colors (like the back of transforming cards).
    pub inverted: bool,
    /// Transform icon in the title bar: "" | sun | moon | modal_front | modal_back | triangle_front | triangle_back ...
    pub transform_icon: String,
    /// Which deck of the project the card belongs to ("" = no deck).
    pub deck: String,
    /// Group in the card list ("" = none). Imported decklists fill it from their section titles.
    pub category: String,
    /// The second half of Adventure, Omen, Split, Room and Aftermath cards.
    #[serde(skip_serializing_if = "Half::is_empty")]
    pub half: Half,
    /// Borderless cards: how see-through the text box is (0 = solid, up to 0.7).
    #[serde(skip_serializing_if = "is_zero")]
    pub text_see_through: f32,
    /// Alternate frame art for the Normal look ("" = standard): praetor, snow, classic, paradox.
    pub skin: String,
    /// Art adjustments, -1..1 (0 = unchanged).
    pub art_brightness: f32,
    pub art_contrast: f32,
    pub art_saturation: f32,
    /// Text colors as hex ("" = automatic).
    pub name_color: String,
    pub text_color: String,
    /// Fingerprint of the card when it was last printed (to print only what changed).
    pub printed: String,
    /// The picture is a whole card (a real card scan or a ready-made proxy): print it as is.
    pub full_image: bool,
    /// That picture includes a print bleed edge (MPCFill / print-shop files), trimmed off.
    pub image_bleed: bool,
    /// This card is the deck's commander (for the Commander checks).
    pub commander: bool,
}

impl Default for Card {
    fn default() -> Self {
        Card {
            id: new_id(),
            name: "New Card".into(),
            original_name: String::new(),
            show_original_name: true,
            mana_cost: String::new(),
            type_line: "Creature — Human".into(),
            frame: "normal".into(),
            borderless: false,
            big_symbol: false,
            color: "W".into(),
            color2: String::new(),
            land: false,
            legendary: false,
            rules_text: String::new(),
            flavor_text: String::new(),
            power: String::new(),
            toughness: String::new(),
            loyalty: String::new(),
            abilities: Vec::new(),
            art_path: String::new(),
            crop: None,
            artist: String::new(),
            set_code: "PRX".into(),
            collector_number: String::new(),
            rarity: String::new(),
            language: "EN".into(),
            set_symbol_path: String::new(),
            copyright: DEFAULT_COPYRIGHT.into(),
            auto_italic_reminder: true,
            center_text: false,
            name_size: 0.0,
            type_size: 0.0,
            text_size: 0.0,
            copies: 1,
            notes: String::new(),
            scryfall_id: String::new(),
            face: 0,
            original_flavor: String::new(),
            done: false,
            token: false,
            back: String::new(),
            back_only: false,
            inverted: false,
            transform_icon: String::new(),
            deck: String::new(),
            category: String::new(),
            half: Half::default(),
            text_see_through: 0.0,
            skin: String::new(),
            art_brightness: 0.0,
            art_contrast: 0.0,
            art_saturation: 0.0,
            name_color: String::new(),
            text_color: String::new(),
            printed: String::new(),
            full_image: false,
            image_bleed: false,
            commander: false,
        }
    }
}

impl Card {
    pub fn is_planeswalker(&self) -> bool {
        self.frame == "planeswalker"
    }
    pub fn clone_new(&self) -> Card {
        let mut c = self.clone();
        c.id = new_id();
        c
    }
    /// Fix up values from older files.
    pub fn migrate(&mut self) {
        if self.frame == "borderless" {
            self.frame = "normal".into();
            self.borderless = true;
        }
        if self.frame.is_empty() {
            self.frame = "normal".into();
        }
        if self.frame == "token" {
            self.frame = "normal".into();
            self.token = true;
        }
        if self.id.is_empty() {
            self.id = new_id();
        }
    }
    /// A fingerprint of everything that shows on the printed card.
    pub fn print_fingerprint(&self) -> String {
        let mut c = self.clone();
        c.printed.clear();
        c.done = false;
        c.notes.clear();
        c.copies = 0;
        c.deck.clear();
        c.category.clear();
        // fields added later are left out when empty, so cards printed before stay "unchanged"
        let json = serde_json::to_string(&c).unwrap_or_default().replace(",\"category\":\"\"", "");
        // FNV-1a, 64 bit
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in json.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        format!("{h:016x}")
    }
    /// Changed (or never printed) since the last print.
    pub fn changed_since_print(&self) -> bool {
        self.printed != self.print_fingerprint()
    }
    pub fn is_token(&self) -> bool {
        self.token || self.frame == "designation" || self.type_line.to_lowercase().contains("token") || self.rarity == "T"
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProjectSettings {
    pub page_size: String,
    pub bleed_mm: f32,
    pub cut_marks: bool,
    pub gap_mm: f32,
    pub export_scale: i64,
    pub default_artist: String,
    pub default_set_code: String,
    pub default_language: String,
    pub default_set_symbol: bool,
    pub default_copyright: String,
    pub defaults_on_import: bool,
    pub cal_measured_w: f32,
    pub cal_measured_h: f32,
    pub cal_measured_left: f32,
    pub cal_measured_top: f32,
    /// Add a page of card backs after each page of fronts, for double-sided printing.
    pub print_backs: bool,
    pub back_image: String,
    /// Deck names in this project (cards say which one they belong to).
    pub decks: Vec<String>,
    /// How the bleed edge is made: "stretch", "mirror" or "black".
    pub bleed_style: String,
    /// Order of the cards on the sheets.
    pub sort: String,
    /// "date — n cards — file" for each PDF saved, newest last.
    pub print_log: Vec<String>,
    /// Order of the card list's categories (also keeps empty ones).
    pub categories: Vec<String>,
    /// Categories folded shut in the card list.
    pub collapsed: Vec<String>,
    /// With the "By category" card order: each category starts on a new sheet.
    pub cat_new_sheet: bool,
    /// Sheet background (hex), e.g. black so a slightly off cut doesn't show white.
    pub page_color: String,
    /// Cut mark color (hex).
    pub cut_color: String,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        ProjectSettings {
            page_size: "A4".into(),
            bleed_mm: 0.0,
            cut_marks: true,
            gap_mm: 0.0,
            export_scale: 3,
            default_artist: String::new(),
            default_set_code: "PRX".into(),
            default_language: "EN".into(),
            default_set_symbol: true,
            default_copyright: DEFAULT_COPYRIGHT.into(),
            defaults_on_import: false,
            cal_measured_w: 150.0,
            cal_measured_h: 200.0,
            cal_measured_left: 20.0,
            cal_measured_top: 20.0,
            print_backs: false,
            back_image: String::new(),
            decks: Vec::new(),
            bleed_style: "stretch".into(),
            sort: String::new(),
            print_log: Vec::new(),
            categories: Vec::new(),
            collapsed: Vec::new(),
            cat_new_sheet: false,
            page_color: "#FFFFFF".into(),
            cut_color: "#000000".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct ProjectFile {
    format: String,
    version: i64,
    settings: ProjectSettings,
    cards: Vec<Card>,
    #[serde(skip_serializing_if = "Option::is_none")]
    original_path: Option<String>,
}

#[derive(Clone, Default)]
pub struct Project {
    pub cards: Vec<Card>,
    pub settings: ProjectSettings,
    pub path: Option<PathBuf>,
}

impl Project {
    pub fn folder(&self) -> Option<PathBuf> {
        self.path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf()))
    }

    /// Turn a stored (maybe relative) path into a full one.
    pub fn resolve(&self, p: &str) -> PathBuf {
        resolve_in(self.folder().as_deref(), p)
    }

    /// Copy an image into the project's art folder (if saved) and return the path to store.
    pub fn import_art(&self, src: &Path) -> String {
        let Some(folder) = self.folder() else {
            return src.to_string_lossy().into_owned();
        };
        let art_dir = folder.join("art");
        let _ = fs::create_dir_all(&art_dir);
        if src.parent().map(|p| same_path(p, &art_dir)).unwrap_or(false) {
            return rel(&folder, src);
        }
        let base = src.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "art.png".into());
        let (stem, ext) = match base.rfind('.') {
            Some(i) => (base[..i].to_string(), base[i..].to_string()),
            None => (base.clone(), String::new()),
        };
        let src_bytes = fs::read(src).ok();
        let mut i = 0;
        loop {
            let cand = if i == 0 { art_dir.join(&base) } else { art_dir.join(format!("{stem}_{i}{ext}")) };
            if cand.exists() {
                if let (Some(a), Ok(b)) = (&src_bytes, fs::read(&cand)) {
                    if *a == b {
                        return rel(&folder, &cand);
                    }
                }
                i += 1;
                continue;
            }
            if fs::copy(src, &cand).is_ok() {
                return rel(&folder, &cand);
            }
            return src.to_string_lossy().into_owned();
        }
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let file: ProjectFile = serde_json::from_str(&text).map_err(|e| format!("Not a ProxyForge project: {e}"))?;
        let mut p = Project { cards: file.cards, settings: file.settings, path: Some(path.to_path_buf()) };
        for c in &mut p.cards {
            c.migrate();
        }
        if let Some(orig) = file.original_path {
            p.path = if orig.is_empty() { None } else { Some(PathBuf::from(orig)) };
        }
        Ok(p)
    }

    fn data(&self, absolute_art: bool, original: Option<String>) -> ProjectFile {
        let mut cards = self.cards.clone();
        if absolute_art {
            for c in &mut cards {
                if !c.art_path.is_empty() {
                    c.art_path = self.resolve(&c.art_path).to_string_lossy().into_owned();
                }
                if !c.set_symbol_path.is_empty() {
                    c.set_symbol_path = self.resolve(&c.set_symbol_path).to_string_lossy().into_owned();
                }
            }
        }
        ProjectFile { format: "proxyforge".into(), version: 1, settings: self.settings.clone(), cards, original_path: original }
    }

    /// Save to `path`, moving art into the project's art folder. Keeps a `.bak` of the previous file.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let old_folder = self.folder();
        self.path = Some(path.to_path_buf());
        for i in 0..self.cards.len() {
            for which in 0..2 {
                let p = if which == 0 { self.cards[i].art_path.clone() } else { self.cards[i].set_symbol_path.clone() };
                if p.is_empty() {
                    continue;
                }
                let abs = resolve_in(old_folder.as_deref(), &p);
                if abs.exists() {
                    let stored = self.import_art(&abs);
                    if which == 0 {
                        self.cards[i].art_path = stored;
                    } else {
                        self.cards[i].set_symbol_path = stored;
                    }
                }
            }
        }
        if path.exists() {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            let _ = fs::copy(path, PathBuf::from(bak));
        }
        write_json_atomic(path, &serde_json::to_string_pretty(&self.data(false, None)).map_err(|e| e.to_string())?)
    }

    /// A recovery copy: art paths made absolute, original location remembered.
    pub fn write_backup(&self, path: &Path) -> Result<(), String> {
        let orig = self.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(d) = path.parent() {
            let _ = fs::create_dir_all(d);
        }
        write_json_atomic(path, &serde_json::to_string(&self.data(true, Some(orig))).map_err(|e| e.to_string())?)
    }

    /// The project file's text (paths as stored).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.data(false, None)).unwrap_or_default()
    }

    pub fn cards_json(&self) -> String {
        serde_json::to_string(&self.cards).unwrap_or_default()
    }
}

pub fn resolve_in(folder: Option<&Path>, p: &str) -> PathBuf {
    if p.is_empty() {
        return PathBuf::new();
    }
    let pb = PathBuf::from(p);
    if pb.is_absolute() {
        return pb;
    }
    // Python projects saved on Windows may contain backslashes; both work here.
    let norm: PathBuf = p.split(['/', '\\']).collect();
    match folder {
        Some(f) => f.join(norm),
        None => std::env::current_dir().unwrap_or_default().join(norm),
    }
}

fn rel(folder: &Path, p: &Path) -> String {
    match p.strip_prefix(folder) {
        Ok(r) => r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"),
        Err(_) => p.to_string_lossy().into_owned(),
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

pub fn write_json_atomic(path: &Path, text: &str) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Where settings, recent files and recovery copies live.
pub fn config_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join(".proxyforge")
}

/// The colors a mana cost asks for, in WUBRG order ("{1}{U/R}" gives U and R).
pub fn colors_of_cost(cost: &str) -> Vec<String> {
    ["W", "U", "B", "R", "G"]
        .iter()
        .filter(|x| {
            cost.split('{').skip(1).any(|sym| {
                let sym = sym.split('}').next().unwrap_or("");
                sym.split('/').any(|p| p == **x)
            })
        })
        .map(|x| x.to_string())
        .collect()
}

#[cfg(test)]
mod half_tests {
    use super::*;

    #[test]
    fn empty_half_is_not_saved() {
        let c = Card::default();
        let j = serde_json::to_string(&c).unwrap();
        assert!(!j.contains("\"half\""));
        assert!(!j.contains("text_see_through"));
        let mut c2 = c.clone();
        c2.half.name = "Stomp".into();
        let j2 = serde_json::to_string(&c2).unwrap();
        let back: Card = serde_json::from_str(&j2).unwrap();
        assert_eq!(back.half.name, "Stomp");
    }

    #[test]
    fn cost_colors() {
        assert_eq!(colors_of_cost("{1}{U/R}{R}"), vec!["U", "R"]);
        assert!(colors_of_cost("{3}").is_empty());
    }
}
