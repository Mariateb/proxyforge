//! Get a decklist from a deck link: Archidekt, Moxfield, MTGGoldfish, TappedOut.
//! The result is decklist text the import understands, with the site's categories as
//! section titles (they become categories of the card list).

use serde_json::Value;
use std::sync::LazyLock;
use std::time::Duration;

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .try_proxy_from_env(true)
        .user_agent(concat!("ProxyForge/", env!("CARGO_PKG_VERSION"), " (deck import)"))
        .build()
});

#[derive(Debug, PartialEq)]
pub enum Site {
    Archidekt(String),
    Moxfield(String),
    Goldfish(String),
    TappedOut(String),
}

pub const SITES: &str = "Archidekt, Moxfield, MTGGoldfish or TappedOut";

pub fn is_link(s: &str) -> bool {
    let s = s.trim();
    (s.starts_with("http://") || s.starts_with("https://") || s.starts_with("www.") || site(s).is_some()) && !s.contains('\n')
}

/// Which site, and the deck's id on it.
pub fn site(url: &str) -> Option<Site> {
    let u = url.trim().trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    let (host, path) = u.split_once('/').unwrap_or((u, ""));
    let parts: Vec<&str> = path.split(['/', '?', '#']).filter(|p| !p.is_empty()).collect();
    let after = |key: &str| parts.iter().position(|p| *p == key).and_then(|i| parts.get(i + 1)).map(|s| s.to_string());
    match host {
        "archidekt.com" => after("decks").map(|id| Site::Archidekt(id.split('-').next().unwrap_or(&id).to_string())).filter(|s| matches!(s, Site::Archidekt(id) if !id.is_empty())),
        "moxfield.com" => after("decks").map(Site::Moxfield),
        "mtggoldfish.com" => after("deck").filter(|id| id != "download").or_else(|| after("download")).map(|id| Site::Goldfish(id.split('#').next().unwrap_or(&id).to_string())),
        "tappedout.net" => after("mtg-decks").map(Site::TappedOut),
        _ => None,
    }
}

fn get_json(url: &str) -> Result<Value, ureq::Error> {
    let r = AGENT.get(url).set("Accept", "application/json").call()?;
    r.into_json().map_err(ureq::Error::from)
}

fn get_text(url: &str) -> Result<String, ureq::Error> {
    AGENT.get(url).call()?.into_string().map_err(ureq::Error::from)
}

fn explain(site: &str, e: ureq::Error) -> String {
    let how = match site {
        "Moxfield" => "In Moxfield: More > Export > Copy plain text",
        "Archidekt" => "In Archidekt: Export > Copy to clipboard",
        "MTGGoldfish" => "On MTGGoldfish: Download > Text file",
        _ => "On the deck page, export the list as text",
    };
    let why = match e {
        ureq::Error::Status(404, _) => "the deck wasn't found (is it private?)".to_string(),
        ureq::Error::Status(403, _) | ureq::Error::Status(401, _) => format!("{site} didn't let ProxyForge read it"),
        ureq::Error::Status(code, _) => format!("{site} answered with error {code}"),
        ureq::Error::Transport(t) => format!("couldn't reach {site} ({t})"),
    };
    format!("Couldn't get the deck: {why}.\n{how}, then paste the list here.")
}

/// (deck name, decklist text)
pub fn fetch(url: &str) -> Result<(String, String), String> {
    match site(url) {
        Some(Site::Archidekt(id)) => get_json(&format!("https://archidekt.com/api/decks/{id}/")).map_err(|e| explain("Archidekt", e)).and_then(|v| archidekt(&v)),
        Some(Site::Moxfield(id)) => {
            let v = get_json(&format!("https://api2.moxfield.com/v3/decks/all/{id}")).or_else(|_| get_json(&format!("https://api2.moxfield.com/v2/decks/all/{id}"))).map_err(|e| explain("Moxfield", e))?;
            moxfield(&v)
        }
        Some(Site::Goldfish(id)) => {
            let t = get_text(&format!("https://www.mtggoldfish.com/deck/download/{id}")).map_err(|e| explain("MTGGoldfish", e))?;
            Ok((String::new(), goldfish(&t)))
        }
        Some(Site::TappedOut(slug)) => {
            let t = get_text(&format!("https://tappedout.net/mtg-decks/{slug}/?fmt=txt")).map_err(|e| explain("TappedOut", e))?;
            Ok((title_from_slug(&slug), t.replace("\r\n", "\n")))
        }
        None => Err(format!("ProxyForge can read deck links from {SITES}.\nFor other sites, export the deck as text and paste it here.")),
    }
}

fn title_from_slug(slug: &str) -> String {
    slug.split('-').filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

fn line(qty: i64, name: &str, set: &str, num: &str) -> String {
    if set.is_empty() || num.is_empty() {
        format!("{qty} {name}")
    } else {
        format!("{qty} {name} ({}) {num}", set.to_uppercase())
    }
}

/// Sections in order, written as a decklist.
fn write(sections: &[(String, Vec<String>)]) -> String {
    let mut t = String::new();
    for (title, lines) in sections.iter().filter(|s| !s.1.is_empty()) {
        if !t.is_empty() {
            t.push('\n');
        }
        t += &format!("{title}:\n");
        for l in lines {
            t += l;
            t.push('\n');
        }
    }
    t
}

fn add(sections: &mut Vec<(String, Vec<String>)>, title: &str, l: String) {
    match sections.iter_mut().find(|s| s.0 == title) {
        Some(s) => s.1.push(l),
        None => sections.push((title.to_string(), vec![l])),
    }
}

pub fn archidekt(v: &Value) -> Result<(String, String), String> {
    let cards = v["cards"].as_array().ok_or("Archidekt sent something unexpected (no cards).")?;
    // categories that aren't part of the deck (Maybeboard, Sideboard…) are left out
    let mut out_of_deck: Vec<String> = vec![];
    let mut order: Vec<String> = vec![];
    for c in v["categories"].as_array().map(|a| a.as_slice()).unwrap_or_default() {
        let n = c["name"].as_str().unwrap_or_default().to_string();
        if c["includedInDeck"].as_bool() == Some(false) {
            out_of_deck.push(n);
        } else {
            order.push(n);
        }
    }
    let mut sections: Vec<(String, Vec<String>)> = vec![("Commander".into(), vec![])];
    for n in &order {
        if !n.eq_ignore_ascii_case("commander") {
            sections.push((n.clone(), vec![]));
        }
    }
    for e in cards {
        let cats: Vec<String> = e["categories"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if cats.first().is_some_and(|c| out_of_deck.contains(c)) {
            continue;
        }
        let card = &e["card"];
        let name = card["oracleCard"]["name"].as_str().or(card["name"].as_str()).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let qty = e["quantity"].as_i64().unwrap_or(1);
        let set = card["edition"]["editioncode"].as_str().unwrap_or_default();
        let num = card["collectorNumber"].as_str().unwrap_or_default();
        let title = match cats.first() {
            Some(c) if c.eq_ignore_ascii_case("commander") => "Commander".to_string(),
            Some(c) => c.clone(),
            None => "Deck".into(),
        };
        add(&mut sections, &title, line(qty, name, set, num));
    }
    let name = v["name"].as_str().unwrap_or_default().to_string();
    let text = write(&sections);
    if text.trim().is_empty() {
        return Err("That deck is empty.".into());
    }
    Ok((name, text))
}

pub fn moxfield(v: &Value) -> Result<(String, String), String> {
    // v3: {"boards": {"mainboard": {"cards": {id: {quantity, card}}}}}; v2: {"mainboard": {name: {quantity, card}}}
    let board = |k: &str| -> Vec<(i64, Value)> {
        let b = if v["boards"].is_object() { &v["boards"][k]["cards"] } else { &v[k] };
        b.as_object().map(|m| m.values().map(|e| (e["quantity"].as_i64().unwrap_or(1), e["card"].clone())).collect()).unwrap_or_default()
    };
    // the author's tags give categories (first tag of each card)
    let tags: std::collections::HashMap<String, String> = v["authorTags"]
        .as_object()
        .map(|m| m.iter().filter_map(|(k, t)| t.as_array().and_then(|a| a.first()).and_then(|x| x.as_str()).map(|x| (k.clone(), x.to_string()))).collect())
        .unwrap_or_default();
    let mut sections: Vec<(String, Vec<String>)> = vec![];
    let mut put = |title: &str, list: Vec<(i64, Value)>, tagged: bool| {
        let mut list = list;
        list.sort_by(|a, b| a.1["name"].as_str().cmp(&b.1["name"].as_str()));
        for (q, c) in list {
            let name = c["name"].as_str().unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let t = if tagged { tags.get(name).cloned().unwrap_or_else(|| title.to_string()) } else { title.to_string() };
            add(&mut sections, &t, line(q, name, c["set"].as_str().unwrap_or_default(), c["cn"].as_str().unwrap_or_default()));
        }
    };
    put("Commander", board("commanders"), false);
    put("Companion", board("companions"), false);
    put("Deck", board("mainboard"), true);
    put("Sideboard", board("sideboard"), false);
    put("Tokens included", board("tokens"), false);
    let text = write(&sections);
    if text.trim().is_empty() {
        return Err("Moxfield sent an empty deck (is it private?).".into());
    }
    Ok((v["name"].as_str().unwrap_or_default().to_string(), text))
}

/// MTGGoldfish's text download: the deck, a blank line, then the sideboard.
pub fn goldfish(t: &str) -> String {
    let t = t.replace("\r\n", "\n");
    let t = t.trim();
    match t.split_once("\n\n") {
        Some((main, side)) if !side.trim().is_empty() => format!("{main}\n\nSideboard:\n{}\n", side.trim()),
        _ => format!("{t}\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sites() {
        assert_eq!(site("https://archidekt.com/decks/5308164/kibo_monkeys_paper"), Some(Site::Archidekt("5308164".into())));
        assert_eq!(site("archidekt.com/decks/5308164"), Some(Site::Archidekt("5308164".into())));
        assert_eq!(site("https://www.moxfield.com/decks/oEWXWHM5eEGMmopExLWRCA"), Some(Site::Moxfield("oEWXWHM5eEGMmopExLWRCA".into())));
        assert_eq!(site("https://www.mtggoldfish.com/deck/6123456#paper"), Some(Site::Goldfish("6123456".into())));
        assert_eq!(site("https://tappedout.net/mtg-decks/kibo-bananas/"), Some(Site::TappedOut("kibo-bananas".into())));
        assert_eq!(site("https://example.com/deck/1"), None);
        assert!(is_link("https://www.moxfield.com/decks/abc"));
        assert!(!is_link("1 Sol Ring"));
    }

    #[test]
    fn archidekt_json() {
        let v = json!({"name": "Kibo", "categories": [
            {"name": "Commander", "includedInDeck": true}, {"name": "Ramp", "includedInDeck": true}, {"name": "Maybeboard", "includedInDeck": false}],
          "cards": [
            {"quantity": 1, "categories": ["Ramp"], "card": {"oracleCard": {"name": "Sol Ring"}, "edition": {"editioncode": "c21"}, "collectorNumber": "263"}},
            {"quantity": 1, "categories": ["Commander"], "card": {"oracleCard": {"name": "Kibo, Uktabi Prince"}, "edition": {"editioncode": "j22"}, "collectorNumber": "40"}},
            {"quantity": 1, "categories": ["Maybeboard"], "card": {"oracleCard": {"name": "Craterhoof Behemoth"}}},
            {"quantity": 6, "categories": [], "card": {"oracleCard": {"name": "Forest"}}}
          ]});
        let (n, t) = archidekt(&v).unwrap();
        assert_eq!(n, "Kibo");
        assert_eq!(t, "Commander:\n1 Kibo, Uktabi Prince (J22) 40\n\nRamp:\n1 Sol Ring (C21) 263\n\nDeck:\n6 Forest\n");
        let e = crate::scryfall::parse_decklist(&t);
        assert!(e[0].commander);
        assert_eq!(e.iter().map(|x| x.category.as_str()).collect::<Vec<_>>(), ["Commander", "Ramp", ""]);
    }

    #[test]
    fn moxfield_json() {
        let v3 = json!({"name": "Monkeys", "authorTags": {"Sol Ring": ["Ramp"]}, "boards": {
            "commanders": {"cards": {"x": {"quantity": 1, "card": {"name": "Kibo, Uktabi Prince", "set": "j22", "cn": "40"}}}},
            "mainboard": {"cards": {"a": {"quantity": 1, "card": {"name": "Sol Ring", "set": "c21", "cn": "263"}}, "b": {"quantity": 2, "card": {"name": "Forest", "set": "j22", "cn": "90"}}}},
            "tokens": {"cards": {"t": {"quantity": 1, "card": {"name": "Treasure", "set": "tc21", "cn": "18"}}}}
        }});
        let (_, t) = moxfield(&v3).unwrap();
        assert_eq!(t, "Commander:\n1 Kibo, Uktabi Prince (J22) 40\n\nDeck:\n2 Forest (J22) 90\n\nRamp:\n1 Sol Ring (C21) 263\n\nTokens included:\n1 Treasure (TC21) 18\n");
        let v2 = json!({"name": "Old", "mainboard": {"Sol Ring": {"quantity": 1, "card": {"name": "Sol Ring"}}}});
        assert_eq!(moxfield(&v2).unwrap().1, "Deck:\n1 Sol Ring\n");
    }

    #[test]
    fn goldfish_text() {
        assert_eq!(goldfish("4 Bolt\r\n20 Mountain\r\n\r\n2 Smash\r\n"), "4 Bolt\n20 Mountain\n\nSideboard:\n2 Smash\n");
        assert_eq!(title_from_slug("kibo-bananas"), "Kibo Bananas");
    }
}

#[cfg(test)]
mod layout_tests {
    use crate::export::{expand, layout, sheet_count, sorted_for};
    use crate::model::{Card, ProjectSettings};

    #[test]
    fn category_sheets() {
        let mk = |n: &str, cat: &str, k: i64| Card { name: n.into(), category: cat.into(), copies: k, ..Default::default() };
        let cards = vec![mk("a", "", 1), mk("b", "Ramp", 2), mk("c", "Apes", 3), mk("d", "Ramp", 1)];
        let mut st = ProjectSettings { sort: "category".into(), categories: vec!["Apes".into(), "Ramp".into()], ..Default::default() };
        let s = sorted_for(&cards, &st);
        assert_eq!(s.iter().map(|c| c.name.as_str()).collect::<String>(), "cbda");
        let items = expand(&s);
        assert_eq!(layout(&items, 9, &st).len(), 1);
        st.cat_new_sheet = true;
        let pages = layout(&items, 9, &st);
        assert_eq!(pages.iter().map(|p| p.len()).collect::<Vec<_>>(), [3, 3, 1]);
        assert_eq!(layout(&items, 2, &st).iter().map(|p| p.len()).collect::<Vec<_>>(), [2, 1, 2, 1, 1]);
        st.sort = "name".into();
        assert_eq!(layout(&expand(&sorted_for(&cards, &st)), 9, &st).len(), 1);
        let _ = sheet_count(&cards, &st);
    }
}
