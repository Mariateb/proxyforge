//! Scryfall API client: search, decklist import, tokens, art download.

use crate::model::{Ability, Card};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const API: &str = "https://api.scryfall.com";
pub const LANGS: [(&str, &str); 11] = [
    ("English", "en"),
    ("French", "fr"),
    ("German", "de"),
    ("Italian", "it"),
    ("Spanish", "es"),
    ("Portuguese", "pt"),
    ("Japanese", "ja"),
    ("Korean", "ko"),
    ("Russian", "ru"),
    ("Chinese (Simplified)", "zhs"),
    ("Chinese (Traditional)", "zht"),
];

static LAST: LazyLock<Mutex<Instant>> = LazyLock::new(|| Mutex::new(Instant::now() - Duration::from_secs(1)));
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).try_proxy_from_env(true).user_agent(concat!("ProxyForge/", env!("CARGO_PKG_VERSION"), " (personal proxy editor)")).build());

fn wait() {
    let mut l = LAST.lock().unwrap();
    let dt = l.elapsed();
    if dt < Duration::from_millis(110) {
        std::thread::sleep(Duration::from_millis(110) - dt);
    }
    *l = Instant::now();
}

fn err_of(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let details = resp.into_json::<Value>().ok().and_then(|v| v.get("details").and_then(|d| d.as_str()).map(String::from)).unwrap_or_default();
            if code == 404 { if details.is_empty() { "Not found".into() } else { details } } else { format!("Scryfall error {code}: {details}") }
        }
        ureq::Error::Transport(t) => format!("Could not reach Scryfall ({t}). Check your internet connection."),
    }
}

fn get(url: &str) -> Result<Value, String> {
    wait();
    AGENT.get(url).set("Accept", "application/json;q=0.9,*/*;q=0.8").call().map_err(err_of)?.into_json().map_err(|e| e.to_string())
}

fn post(url: &str, body: Value) -> Result<Value, String> {
    wait();
    AGENT.post(url).set("Accept", "application/json").send_json(body).map_err(err_of)?.into_json().map_err(|e| e.to_string())
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn search(query: &str, lang: &str, unique: &str, page: u32, order: &str, extras: bool) -> Result<(Vec<Value>, bool, u64), String> {
    let mut q = query.trim().to_string();
    if !lang.is_empty() && lang != "en" && !q.contains("lang:") {
        q += &format!(" lang:{lang}");
    }
    let mut url = format!("{API}/cards/search?q={}&unique={unique}&page={page}&include_multilingual={}", enc(&q), if lang != "en" { "true" } else { "false" });
    if !order.is_empty() {
        url += &format!("&order={order}&dir={}", if order == "released" { "desc" } else { "auto" });
    }
    let ql = q.to_lowercase();
    if extras || ql.contains("t:token") || ql.contains("type:token") || ql.contains("is:token") {
        url += "&include_extras=true";
    }
    match get(&url) {
        Ok(v) => Ok((
            v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default(),
            v.get("has_more").and_then(|b| b.as_bool()).unwrap_or(false),
            v.get("total_cards").and_then(|n| n.as_u64()).unwrap_or(0),
        )),
        Err(e) if e.contains("No cards found") || e.contains("didn't match") => Ok((vec![], false, 0)),
        Err(e) => Err(e),
    }
}

pub fn named(name: &str) -> Result<Value, String> {
    get(&format!("{API}/cards/named?fuzzy={}", enc(name)))
}

pub fn by_id(id: &str) -> Result<Value, String> {
    get(&format!("{API}/cards/{id}"))
}

/// The English version of a (possibly localized) printing.
pub fn english(card: &Value) -> Value {
    if card["lang"].as_str().unwrap_or("en") == "en" {
        return card.clone();
    }
    if let (Some(set), Some(num)) = (card["set"].as_str(), card["collector_number"].as_str()) {
        if let Ok(v) = get(&format!("{API}/cards/{set}/{num}")) {
            return v;
        }
    }
    card.clone()
}

/// The same printing in another language, or the newest printing in that language.
pub fn localized(card: &Value, lang: &str) -> Option<Value> {
    if lang.is_empty() || lang == "en" || card["lang"].as_str() == Some(lang) {
        return Some(card.clone());
    }
    if let (Some(set), Some(num)) = (card["set"].as_str(), card["collector_number"].as_str()) {
        if let Ok(v) = get(&format!("{API}/cards/{set}/{num}/{lang}")) {
            return Some(v);
        }
    }
    let name = card["name"].as_str().unwrap_or("");
    if let Ok((data, _, _)) = search(&format!("!\"{name}\""), lang, "prints", 1, "", false) {
        return data.into_iter().find(|c| c["lang"].as_str() == Some(lang));
    }
    None
}

#[derive(Clone, Debug)]
pub struct DeckEntry {
    pub qty: i64,
    pub name: String,
    pub set: String,
    pub number: String,
    pub proxy: String,
    pub line: usize,
    /// listed under a "Commander:" line
    pub commander: bool,
    /// the section title it was listed under ("" for none or a plain "Deck:")
    pub category: String,
}

#[derive(Clone, Debug)]
pub struct TokenEntry {
    pub qty: i64,
    pub name: String,
    pub filters: String,
    pub proxy: String,
    pub line: usize,
    pub category: String,
}

const HEADERS: [&str; 5] = ["deck", "sideboard", "commander", "maybeboard", "companion"];

fn split_proxy(raw: &str) -> (String, String) {
    let line = raw.trim();
    // "1 Sol Ring = Hakkero" or "1 Sol Ring | Hakkero"
    match line.split_once(" = ").or_else(|| line.split_once('|')) {
        Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
        None => (line.to_string(), String::new()),
    }
}

/// A section title as a card list category: "Ramp (cheap ones):" -> "Ramp",
/// plain titles like "Deck" or "Mainboard" -> "".
pub fn category_name(title: &str) -> String {
    let mut t = title.trim().trim_end_matches(':').trim().to_string();
    // drop a trailing "(explanation)"
    if t.ends_with(')') {
        if let Some(p) = t.rfind('(') {
            if p > 0 {
                t = t[..p].trim().to_string();
            }
        }
    }
    let low = t.to_lowercase();
    match low.as_str() {
        "deck" | "main" | "mainboard" | "main deck" | "maindeck" | "cards" | "decklist" => String::new(),
        "commander" | "commanders" => "Commander".into(),
        "tokens" | "token" | "tokens included" => "Tokens".into(),
        _ => t,
    }
}

/// Walk the list; `f(line, proxy, in_tokens, lineno, in_commander, category)` for each content line.
fn walk(text: &str, mut f: impl FnMut(&str, &str, bool, usize, bool, &str)) {
    let mut in_tokens = false;
    let mut in_commander = false;
    let mut category = String::new();
    for (n, raw) in text.lines().enumerate() {
        let (line, proxy) = split_proxy(raw);
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let head = line.trim_end_matches(':').trim().to_lowercase();
        if line.ends_with(':') || HEADERS.contains(&head.as_str()) || head == "tokens" || head == "token" {
            in_tokens = head == "tokens" || head == "token";
            in_commander = head == "commander" || head == "commanders";
            category = category_name(&line);
            continue;
        }
        f(&line, &proxy, in_tokens, n, in_commander, &category);
    }
}

/// "2x Island" / "2 Island" -> (Some(2), "Island")
fn leading_qty(line: &str) -> (Option<i64>, &str) {
    let d = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if d == 0 {
        return (None, line);
    }
    let qty = line[..d].parse().ok();
    let after = &line[d..];
    let r1 = after.trim_start_matches([' ', '\t']);
    if let Some(r2) = r1.strip_prefix(['x', 'X']) {
        if r2.starts_with([' ', '\t']) {
            return (qty, r2.trim_start());
        }
    }
    if after.starts_with([' ', '\t']) && !r1.is_empty() {
        return (qty, r1);
    }
    (None, line)
}

pub fn parse_decklist(text: &str) -> Vec<DeckEntry> {
    let mut out = vec![];
    walk(text, |line, proxy, in_tokens, n, commander, category| {
        if in_tokens {
            return;
        }
        let line = line.trim_end_matches("*F*").trim();
        let (qty, rest) = leading_qty(line);
        let mut name = rest.trim().to_string();
        let (mut set, mut number) = (String::new(), String::new());
        // "(SET) 123" at the end
        if let Some(open) = name.rfind('(') {
            if let Some(close) = name[open..].find(')') {
                let code = &name[open + 1..open + close];
                let after = name[open + close + 1..].trim().to_string();
                if (2..=6).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphanumeric()) && !after.contains(' ') {
                    set = code.to_lowercase();
                    number = after;
                    name = name[..open].trim().to_string();
                }
            }
        }
        if let Some((a, _)) = name.split_once(" // ") {
            name = a.to_string();
        }
        if name.is_empty() {
            return;
        }
        out.push(DeckEntry { qty: qty.unwrap_or(1), name, set, number, proxy: proxy.to_string(), line: n, commander, category: category.to_string() });
    });
    out
}

pub fn parse_tokens(text: &str) -> Vec<TokenEntry> {
    let mut out = vec![];
    walk(text, |line, proxy, in_tokens, n, _, category| {
        if !in_tokens {
            return;
        }
        let mut filters = vec![];
        let mut rest = String::new();
        let mut cur = line;
        while let Some(i) = cur.find('[') {
            rest.push_str(&cur[..i]);
            if let Some(j) = cur[i..].find(']') {
                filters.push(cur[i + 1..i + j].to_string());
                cur = &cur[i + j + 1..];
            } else {
                cur = &cur[i..];
                break;
            }
        }
        rest.push_str(cur);
        let (qty, name) = leading_qty(rest.trim());
        out.push(TokenEntry { qty: qty.unwrap_or(1), name: name.trim().to_string(), filters: filters.join(" ").trim().to_string(), proxy: proxy.to_string(), line: n, category: category.to_string() });
    });
    out
}

pub fn find_token(name: &str, filters: &str) -> Result<Option<Value>, String> {
    let mut q = format!("!\"{name}\" {filters}").trim().to_string();
    let fl = filters.to_lowercase();
    if !(fl.contains("t:") || fl.contains("type:")) {
        q += " t:token";
    }
    let (mut data, _, _) = search(&q, "en", "cards", 1, "released", true)?;
    if data.is_empty() && !filters.is_empty() {
        data = search(&format!("!\"{name}\" t:token"), "en", "cards", 1, "released", true)?.0;
    }
    Ok(data.into_iter().next())
}

/// Resolve many cards (75 per request). Returns ([(entry index, card)], [missing names]).
pub fn collection(entries: &[DeckEntry]) -> Result<(Vec<(usize, Value)>, Vec<String>), String> {
    let (mut found, missing) = collection_pass(entries)?;
    // a set code or number Scryfall doesn't know (other sites number some printings
    // differently): try again by name only
    let retry: Vec<usize> = missing.iter().copied().filter(|&i| !entries[i].set.is_empty()).collect();
    let mut still: Vec<usize> = missing.iter().copied().filter(|&i| entries[i].set.is_empty()).collect();
    if !retry.is_empty() {
        let by_name: Vec<DeckEntry> = retry.iter().map(|&i| DeckEntry { set: String::new(), number: String::new(), ..entries[i].clone() }).collect();
        let (f2, m2) = collection_pass(&by_name)?;
        found.extend(f2.into_iter().map(|(k, c)| (retry[k], c)));
        still.extend(m2.into_iter().map(|k| retry[k]));
    }
    found.sort_by_key(|f| f.0);
    still.sort();
    Ok((found, still.into_iter().map(|i| entries[i].name.clone()).collect()))
}

/// One lookup of every entry. Returns ([(entry index, card)], [indexes not found]).
fn collection_pass(entries: &[DeckEntry]) -> Result<(Vec<(usize, Value)>, Vec<usize>), String> {
    let mut found = vec![];
    let mut missing = vec![];
    for (ci, chunk) in entries.chunks(75).enumerate() {
        let ids: Vec<Value> = chunk
            .iter()
            .map(|e| {
                if !e.set.is_empty() && !e.number.is_empty() {
                    json!({"set": e.set, "collector_number": e.number})
                } else if !e.set.is_empty() {
                    json!({"name": e.name, "set": e.set})
                } else {
                    json!({"name": e.name})
                }
            })
            .collect();
        let res = post(&format!("{API}/cards/collection"), json!({ "identifiers": ids }))?;
        let data = res["data"].as_array().cloned().unwrap_or_default();
        let mut by_name: HashMap<String, Value> = HashMap::new();
        for c in &data {
            let n = c["name"].as_str().unwrap_or("").to_lowercase();
            if let Some((a, _)) = n.split_once(" // ") {
                by_name.insert(a.to_string(), c.clone());
            }
            by_name.insert(n, c.clone());
        }
        let nf: Vec<String> = res["not_found"].as_array().cloned().unwrap_or_default().iter().map(|v| v.to_string()).collect();
        for (k, (e, ident)) in chunk.iter().zip(ids.iter()).enumerate() {
            if nf.contains(&ident.to_string()) {
                missing.push(ci * 75 + k);
                continue;
            }
            let card = by_name.get(&e.name.to_lowercase()).cloned().or_else(|| data.iter().find(|c| c["set"].as_str() == Some(&e.set) && c["collector_number"].as_str() == Some(&e.number)).cloned());
            match card {
                Some(c) => found.push((ci * 75 + k, c)),
                None => missing.push(ci * 75 + k),
            }
        }
    }
    Ok((found, missing))
}

pub fn by_ids(ids: &[String]) -> Result<HashMap<String, Value>, String> {
    let mut out = HashMap::new();
    let ids: Vec<&String> = ids.iter().filter(|i| !i.is_empty()).collect();
    for chunk in ids.chunks(75) {
        let body = json!({ "identifiers": chunk.iter().map(|x| json!({"id": x})).collect::<Vec<_>>() });
        let res = post(&format!("{API}/cards/collection"), body)?;
        for c in res["data"].as_array().cloned().unwrap_or_default() {
            if let Some(id) = c["id"].as_str() {
                out.insert(id.to_string(), c.clone());
            }
        }
    }
    Ok(out)
}

fn face_obj(card: &Value, face: usize) -> &Value {
    match card["card_faces"].as_array() {
        Some(fs) if !fs.is_empty() && card.get("oracle_text").is_none() => fs.get(face).unwrap_or(&fs[0]),
        _ => card,
    }
}

pub fn face_flavor(card: &Value, face: usize) -> String {
    face_obj(card, face)["flavor_text"].as_str().unwrap_or("").to_string()
}

pub fn art_url(card: &Value, kind: &str, face: usize) -> String {
    if let Some(u) = card["image_uris"][kind].as_str() {
        return u.to_string();
    }
    if let Some(fs) = card["card_faces"].as_array() {
        if let Some(f) = fs.get(face).or(fs.first()) {
            if let Some(u) = f["image_uris"][kind].as_str() {
                return u.to_string();
            }
        }
    }
    String::new()
}

/// Faces to import: both faces of a double-faced card (each with its own picture), else one.
pub fn faces(card: &Value) -> Vec<usize> {
    if card.get("image_uris").is_none() {
        if let Some(fs) = card["card_faces"].as_array() {
            if fs.len() >= 2 && fs.iter().all(|f| f.get("image_uris").is_some()) {
                return (0..fs.len()).collect();
            }
        }
    }
    vec![0]
}

pub fn download(url: &str, folder: &Path, filename: &str) -> Result<PathBuf, String> {
    wait();
    let resp = AGENT.get(url).call().map_err(err_of)?;
    let mut data = vec![];
    resp.into_reader().take(40_000_000).read_to_end(&mut data).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let ext = if url.contains(".jpg") { "jpg" } else { "png" };
    let safe: String = filename.chars().filter(|c| c.is_alphanumeric() || " -_()".contains(*c)).collect();
    let p = folder.join(format!("{}.{ext}", safe.trim()));
    std::fs::write(&p, data).map_err(|e| e.to_string())?;
    Ok(p)
}

/// Thumbnail bytes (for the search dialog).
pub fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    wait();
    let resp = AGENT.get(url).call().map_err(err_of)?;
    let mut data = vec![];
    resp.into_reader().take(10_000_000).read_to_end(&mut data).map_err(|e| e.to_string())?;
    Ok(data)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn wubrg(cols: &Value) -> Vec<String> {
    let have: Vec<String> = cols.as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default();
    ["W", "U", "B", "R", "G"].iter().filter(|c| have.iter().any(|h| h == *c)).map(|c| c.to_string()).collect()
}

/// Convert one face of a Scryfall card into an editable Card.
pub fn to_card(sc: &Value, english: Option<&Value>, replace_name: bool, face_index: usize) -> Card {
    let en = english.unwrap_or(sc);
    let split = sc["card_faces"].as_array().map(|a| !a.is_empty()).unwrap_or(false) && sc.get("oracle_text").is_none();
    let face = face_obj(sc, face_index);
    let en_face = face_obj(en, face_index);
    let mut printed = face["printed_name"].as_str().map(String::from).unwrap_or_else(|| s(&face["name"]));
    if let Some((a, _)) = printed.clone().split_once(" // ") {
        printed = a.to_string();
    }
    let en_type = en_face["type_line"].as_str().map(String::from).unwrap_or_else(|| s(&face["type_line"]));
    let type_line = face["printed_type_line"].as_str().map(String::from).unwrap_or_else(|| s(&face["type_line"]));
    let mut txt = face["printed_text"].as_str().map(String::from).unwrap_or_else(|| s(&face["oracle_text"]));
    let mut c = Card::default();
    c.name = printed.clone();
    c.original_name = printed.clone();
    c.mana_cost = if split { s(&face["mana_cost"]) } else { s(&sc["mana_cost"]) };
    c.face = face_index as i64;
    c.type_line = type_line;
    c.flavor_text = s(&face["flavor_text"]);
    c.original_flavor = c.flavor_text.clone();
    c.power = s(&face["power"]);
    c.toughness = s(&face["toughness"]);
    c.loyalty = s(&face["loyalty"]);
    c.artist = face["artist"].as_str().map(String::from).unwrap_or_else(|| s(&sc["artist"]));
    c.set_code = s(&sc["set"]).to_uppercase();
    c.collector_number = s(&sc["collector_number"]);
    c.rarity = match sc["rarity"].as_str().unwrap_or("") {
        "common" => "C",
        "uncommon" => "U",
        "rare" => "R",
        "mythic" => "M",
        "special" | "bonus" => "S",
        _ => "",
    }
    .into();
    c.language = sc["lang"].as_str().unwrap_or("en").to_uppercase();
    c.scryfall_id = s(&sc["id"]);
    c.legendary = en_type.contains("Legendary");
    c.land = en_type.contains("Land") && !en_type.contains("Creature");
    let designation = en_type.trim() == "Card";
    if designation {
        c.type_line = "Designation".into();
    }
    if replace_name && !printed.is_empty() {
        txt = txt.replace(&printed, "~");
        if let Some((short, _)) = printed.split_once(',') {
            let short = short.trim();
            if short.chars().count() > 2 {
                txt = replace_word(&txt, short, "~~");
            }
        }
    }
    if en_type.contains("Planeswalker") {
        c.frame = "planeswalker".into();
        c.abilities = txt
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|line| {
                let l = line.trim();
                if let Some((cost, rest)) = l.split_once(':') {
                    let cs = cost.trim();
                    let body = cs.trim_start_matches(['+', '-', '−']);
                    if !cs.is_empty() && (body == "X" || (!body.is_empty() && body.chars().all(|ch| ch.is_ascii_digit()))) {
                        return Ability { cost: cs.replace('−', "-"), text: rest.trim().to_string() };
                    }
                }
                Ability { cost: String::new(), text: l.to_string() }
            })
            .collect();
    } else {
        c.rules_text = txt;
    }
    let colors = if face.get("colors").is_some() { wubrg(&face["colors"]) } else { wubrg(&sc["colors"]) };
    let cost = c.mana_cost.clone();
    let hybrid = cost.contains('/') && ["W", "U", "B", "R", "G"].iter().filter(|x| cost.contains(&format!("{{{x}/")) || cost.contains(&format!("/{x}}}"))).count() >= 2;
    if c.land {
        let ident = if sc.get("produced_mana").is_some() { wubrg(&sc["produced_mana"]) } else { wubrg(&sc["color_identity"]) };
        match ident.len() {
            1 => c.color = ident[0].clone(),
            2 => {
                c.color = ident[0].clone();
                c.color2 = ident[1].clone();
            }
            0 => c.color = "C".into(),
            _ => c.color = "M".into(),
        }
    } else if colors.is_empty() {
        c.color = if en_type.contains("Artifact") { "A" } else { "C" }.into();
    } else if colors.len() == 1 {
        c.color = colors[0].clone();
    } else if colors.len() == 2 && hybrid {
        c.color = colors[0].clone();
        c.color2 = colors[1].clone();
    } else {
        c.color = "M".into();
    }
    let layout = sc["layout"].as_str().unwrap_or("");
    if designation {
        c.frame = "designation".into();
        c.rarity = "T".into();
    } else if en_type.contains("Token") || layout == "token" || layout == "double_faced_token" {
        c.rarity = "T".into();
        c.token = true;
    }
    // double-faced cards: transform icons, darker back face
    if faces(sc).len() > 1 {
        match layout {
            "transform" => {
                c.transform_icon = if face_index == 0 { "sun" } else { "moon" }.into();
                c.inverted = face_index > 0;
            }
            "modal_dfc" => c.transform_icon = if face_index == 0 { "modal_front" } else { "modal_back" }.into(),
            _ => {}
        }
    }
    if en_type.contains("Dungeon") {
        c.frame = "dungeon".into();
        c.color = "C".into();
        c.color2.clear();
    } else if en_type.contains("Saga") && c.frame == "normal" {
        c.frame = "saga".into();
    }
    // one-image cards with two parts, and the other new layouts
    let en_face0 = face_obj(en, 0);
    let en_face1 = face_obj(en, 1);
    let t1 = en_face1["type_line"].as_str().unwrap_or("");
    let kind = match layout {
        "class" => Some("class"),
        "case" => Some("case"),
        "adventure" if t1.contains("Omen") => Some("omen"),
        "adventure" => Some("adventure"),
        "split" if s(&en_face0["type_line"]).contains("Room") => Some("room"),
        "split" if s(&en_face1["oracle_text"]).starts_with("Aftermath") => Some("aftermath"),
        "split" => Some("split"),
        "flip" => None,
        _ if en_type.contains("Battle") => Some("battle"),
        _ if en_type.contains("Class") && c.frame == "normal" => Some("class"),
        _ if en_type.contains("Case") && en_type.contains("Enchantment") && c.frame == "normal" => Some("case"),
        _ => None,
    };
    if let Some(k) = kind {
        c.frame = k.into();
        if k == "battle" {
            c.loyalty = s(&face["defense"]);
        }
        if crate::model::two_part(k) && faces(sc).len() == 1 {
            let f1 = face_obj(sc, 1);
            let mut half = crate::model::Half::default();
            half.name = f1["printed_name"].as_str().map(String::from).unwrap_or_else(|| s(&f1["name"]));
            half.cost = s(&f1["mana_cost"]);
            half.type_line = f1["printed_type_line"].as_str().map(String::from).unwrap_or_else(|| s(&f1["type_line"]));
            let mut ht = f1["printed_text"].as_str().map(String::from).unwrap_or_else(|| s(&f1["oracle_text"]));
            if replace_name && !half.name.is_empty() {
                ht = ht.replace(&half.name, "~");
            }
            half.rules = ht;
            // the half's own color when it differs from the card's
            let hc = if f1.get("colors").is_some() { wubrg(&f1["colors"]) } else { crate::model::colors_of_cost(&half.cost) };
            let col = match hc.len() {
                0 => String::new(),
                1 => hc[0].clone(),
                _ => "M".into(),
            };
            // split halves each show their own color; the main half follows its own cost
            if matches!(k, "split" | "room" | "aftermath") {
                let mc = crate::model::colors_of_cost(&c.mana_cost);
                if mc.len() == 1 {
                    c.color = mc[0].clone();
                    c.color2.clear();
                } else if mc.len() > 1 {
                    c.color = "M".into();
                    c.color2.clear();
                }
            }
            if col != c.color {
                half.color = col;
            }
            c.half = half;
        }
    }
    if sc["border_color"].as_str() == Some("borderless") {
        c.borderless = true;
    }
    c.big_symbol = en_type.contains("Basic") && en_type.contains("Land");
    c
}

fn replace_word(text: &str, word: &str, with: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(word) {
        let before_ok = rest[..i].chars().last().map(|c| !c.is_alphanumeric()).unwrap_or(true);
        let after = &rest[i + word.len()..];
        let after_ok = after.chars().next().map(|c| !c.is_alphanumeric()).unwrap_or(true);
        out.push_str(&rest[..i]);
        out.push_str(if before_ok && after_ok { with } else { word });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use serde_json::json;

    fn card(layout: &str, f0: Value, f1: Value) -> Value {
        json!({"layout": layout, "set": "tst", "rarity": "rare", "lang": "en", "colors": [], "card_faces": [f0, f1], "image_uris": {"normal": "x"}})
    }

    #[test]
    fn adventure_and_omen() {
        let c = to_card(&card("adventure",
            json!({"name": "Bonecrusher Giant", "mana_cost": "{2}{R}", "type_line": "Creature — Giant", "oracle_text": "Whenever ~ becomes the target...", "power": "4", "toughness": "3", "colors": ["R"]}),
            json!({"name": "Stomp", "mana_cost": "{1}{R}", "type_line": "Instant — Adventure", "oracle_text": "Stomp deals 2 damage to any target.", "colors": ["R"]})), None, true, 0);
        assert_eq!(c.frame, "adventure");
        assert_eq!(c.half.name, "Stomp");
        assert_eq!(c.half.rules, "~ deals 2 damage to any target.");
        assert_eq!(c.half.color, "");
        let o = to_card(&card("adventure",
            json!({"name": "Dragon", "mana_cost": "{4}{G}{U}", "type_line": "Creature — Dragon", "oracle_text": "Flying"}),
            json!({"name": "Coil", "mana_cost": "{1}{U}", "type_line": "Instant — Omen", "oracle_text": "Draw.", "colors": ["U"]})), None, true, 0);
        assert_eq!(o.frame, "omen");
    }

    #[test]
    fn split_room_aftermath() {
        let f = to_card(&card("split",
            json!({"name": "Fire", "mana_cost": "{1}{R}", "type_line": "Instant", "oracle_text": "Fire deals 2 damage."}),
            json!({"name": "Ice", "mana_cost": "{1}{U}", "type_line": "Instant", "oracle_text": "Tap target permanent."})), None, true, 0);
        assert_eq!((f.frame.as_str(), f.color.as_str(), f.half.color.as_str()), ("split", "R", "U"));
        let r = to_card(&card("split",
            json!({"name": "Bottomless Pool", "mana_cost": "{U}", "type_line": "Enchantment — Room", "oracle_text": "x"}),
            json!({"name": "Locker Room", "mana_cost": "{4}{U}", "type_line": "Enchantment — Room", "oracle_text": "y"})), None, true, 0);
        assert_eq!(r.frame, "room");
        let a = to_card(&card("split",
            json!({"name": "Cut", "mana_cost": "{1}{R}", "type_line": "Sorcery", "oracle_text": "Cut deals 4 damage."}),
            json!({"name": "Ribbons", "mana_cost": "{X}{B}{B}", "type_line": "Sorcery", "oracle_text": "Aftermath (Cast this spell only from your graveyard.)"})), None, true, 0);
        assert_eq!((a.frame.as_str(), a.half.color.as_str()), ("aftermath", "B"));
    }

    #[test]
    fn class_case_battle() {
        let one = |layout: &str, t: &str| json!({"layout": layout, "name": "X", "set": "tst", "rarity": "rare", "lang": "en", "type_line": t, "oracle_text": "x", "mana_cost": "{G}", "colors": ["G"], "defense": "3"});
        assert_eq!(to_card(&one("class", "Enchantment — Class"), None, true, 0).frame, "class");
        assert_eq!(to_card(&one("case", "Enchantment — Case"), None, true, 0).frame, "case");
        let b = to_card(&one("normal", "Battle — Siege"), None, true, 0);
        assert_eq!((b.frame.as_str(), b.loyalty.as_str()), ("battle", "3"));
        assert_eq!(to_card(&one("normal", "Creature — Elf"), None, true, 0).frame, "normal");
    }
}

/// Split cards, Rooms and Aftermath come from Scryfall with one picture holding the art of both
/// halves. Cut it into the two arts (each turned upright) and save them next to the original.
/// Returns (first half, second half), or None when the picture doesn't look like two arts.
pub fn split_shared_art(path: &Path, frame: &str) -> Option<(PathBuf, PathBuf)> {
    use image::imageops;
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w < 8 || h < 8 {
        return None;
    }
    let stacked = h as f32 > w as f32 * 0.8;
    if frame == "aftermath" && !stacked {
        // only the upright half's art: nothing to split
        return None;
    }
    let (a, b) = cut_band(&img, stacked);
    let crop = |x: u32, y: u32, cw: u32, ch: u32| imageops::crop_imm(&img, x, y, cw.max(1), ch.max(1)).to_image();
    let (first, second) = if stacked {
        let top = crop(0, 0, w, a);
        let bottom = crop(0, b, w, h - b);
        match frame {
            // the upright half is on top, the sideways one below
            "aftermath" => (top, imageops::rotate90(&bottom)),
            // printed sideways: the bottom of the picture is the left (first) half
            _ => (imageops::rotate90(&bottom), imageops::rotate90(&top)),
        }
    } else {
        (crop(0, 0, a, h), crop(b, 0, w - b, h))
    };
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let dir = path.parent()?;
    let p1 = dir.join(format!("{stem} (1).png"));
    let p2 = dir.join(format!("{stem} (2).png"));
    first.save(&p1).ok()?;
    second.save(&p2).ok()?;
    Some((p1, p2))
}

/// Where to cut a two-art picture: the plain band (frame border) between the arts nearest the
/// middle, or the middle itself. Returns (end of the first part, start of the second).
fn cut_band(img: &image::RgbaImage, stacked: bool) -> (u32, u32) {
    let (w, h) = img.dimensions();
    let len = if stacked { h } else { w };
    let across = if stacked { w } else { h };
    let spread = |i: u32| -> f32 {
        let (mut s, mut s2, mut n) = (0f32, 0f32, 0f32);
        let step = (across / 200).max(1);
        let mut j = 0;
        while j < across {
            let p = if stacked { img.get_pixel(j, i) } else { img.get_pixel(i, j) };
            let l = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            s += l;
            s2 += l * l;
            n += 1.0;
            j += step;
        }
        let m = s / n;
        (s2 / n - m * m).max(0.0).sqrt()
    };
    let (lo, hi) = ((len as f32 * 0.3) as u32, (len as f32 * 0.7) as u32);
    let vals: Vec<f32> = (lo..hi).map(spread).collect();
    let mid = len / 2;
    let typical = {
        let mut v = vals.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    // a line counts as border when it's much flatter than the art around it
    let flat = |v: f32| v < 6.0 || (v < 20.0 && v < typical * 0.25);
    let best = (lo..hi).filter(|&i| flat(vals[(i - lo) as usize])).min_by_key(|&i| (i as i64 - mid as i64).abs());
    match best {
        Some(i) => {
            let (mut a, mut b) = (i, i);
            while a > lo && flat(vals[(a - 1 - lo) as usize]) {
                a -= 1;
            }
            while b + 1 < hi && flat(vals[(b + 1 - lo) as usize]) {
                b += 1;
            }
            (a, b + 1)
        }
        None => (mid, mid),
    }
}

#[cfg(test)]
mod split_art_tests {
    use super::*;

    fn noisy(w: u32, h: u32, band: Option<(bool, u32, u32)>, seed: u32) -> image::RgbaImage {
        let mut x = seed;
        image::RgbaImage::from_fn(w, h, |i, j| {
            x = x.wrapping_mul(1103515245).wrapping_add(12345);
            let v = (x >> 16) as u8;
            let inband = band.map(|(st, a, b)| { let k = if st { j } else { i }; k >= a && k < b }).unwrap_or(false);
            if inband { image::Rgba([10, 10, 10, 255]) } else if (if band.map(|b| b.0).unwrap_or(true) { j } else { i }) < (if band.map(|b| b.0).unwrap_or(true) { h } else { w }) / 2 { image::Rgba([v, v / 2, 40, 255]) } else { image::Rgba([40, v / 2, v, 255]) }
        })
    }

    #[test]
    fn splits_stacked_and_side_by_side() {
        let dir = std::env::temp_dir().join("pf_split_test");
        std::fs::create_dir_all(&dir).unwrap();
        // stacked (portrait), border 300..320: halves are turned upright
        let p = dir.join("room.png");
        noisy(400, 620, Some((true, 300, 320)), 1).save(&p).unwrap();
        let (a, b) = split_shared_art(&p, "room").unwrap();
        let (ia, ib) = (image::open(&a).unwrap(), image::open(&b).unwrap());
        assert_eq!((ia.width(), ia.height()), (300, 400)); // bottom part (300 tall) rotated
        assert_eq!((ib.width(), ib.height()), (300, 400));
        // first half is the bottom (blue-ish)
        let px = ia.to_rgba8().get_pixel(150, 200).0;
        assert_eq!(px[0], 40);
        // side by side
        let p = dir.join("split.png");
        noisy(800, 300, Some((false, 395, 405)), 2).save(&p).unwrap();
        let (a, b) = split_shared_art(&p, "split").unwrap();
        assert_eq!(image::open(&a).unwrap().width(), 395);
        assert_eq!(image::open(&b).unwrap().width(), 395);
        // aftermath with a landscape picture: nothing to split
        assert!(split_shared_art(&p, "aftermath").is_none());
    }
}
