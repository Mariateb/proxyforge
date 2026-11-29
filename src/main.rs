#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod dialogs;
mod editor;
mod export;
mod gfx;
mod help;
mod model;
mod decklinks;
mod precons;
mod tokens;
mod qol;
mod render;
mod scryfall;
mod symbols;
mod text;
mod tools;
mod updater;
mod util;

use model::{Ability, Card};

/// On a crash, save the details to a log and tell the user where it is.
fn install_crash_handler() {
    std::panic::set_hook(Box::new(|info| {
        let dir = model::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let log = dir.join("crash.log");
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let text = format!("ProxyForge {} crashed (unix time {secs})\n{info}\n", env!("CARGO_PKG_VERSION"));
        let _ = std::fs::write(&log, &text);
        eprintln!("{text}");
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("ProxyForge crashed")
            .set_description(format!("Sorry, ProxyForge ran into a problem and has to close.\n\nYour last autosave (up to a minute old) will be offered when you reopen it.\n\nDetails were saved to:\n{}", log.display()))
            .show();
    }));
}

fn main() {
    install_crash_handler();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|a| a == "--crash-test").unwrap_or(false) {
        panic!("crash test requested from the command line");
    }
    if args.len() == 4 && args[1] == "--render-proj" {
        // ProxyForge --render-proj project.pfproj outdir   (one PNG per card, no window)
        let p = model::Project::load(std::path::Path::new(&args[2])).expect("project");
        let opts = render::Opts::new(2.0, None);
        for (i, c) in p.cards.iter().enumerate() {
            let r = render::render(c, &opts);
            let rgba = gfx::to_rgba(&r.img);
            image::save_buffer(std::path::Path::new(&args[3]).join(format!("card{i}.png")), &rgba, r.img.width(), r.img.height(), image::ExtendedColorType::Rgba8).unwrap();
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--render-test" {
        render_test(&args);
        return;
    }
    if args.len() == 4 && args[1] == "--duplex-test" {
        let p = model::Project::load(std::path::Path::new(&args[2])).expect("project");
        export::export_duplex_test(&p, std::path::Path::new(&args[3])).expect("pdf");
        return;
    }
    if args.len() == 4 && args[1] == "--export-pdf" {
        // ProxyForge --export-pdf project.pfproj out.pdf   (no window)
        let code = match model::Project::load(std::path::Path::new(&args[2])).and_then(|p| export::export_pdf(&p, &p.cards, std::path::Path::new(&args[3]), None)) {
            Ok(n) => {
                println!("Exported {n} card image(s) to {}", args[3]);
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
        std::process::exit(code);
    }
    let path = args.get(1).filter(|a| !a.starts_with("--")).map(std::path::PathBuf::from);
    let icon = image::load_from_memory(assets::bytes("icon.png").unwrap_or_default()).ok().map(|i| {
        let i = i.resize(64, 64, image::imageops::FilterType::Lanczos3).to_rgba8();
        std::sync::Arc::new(eframe::egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() })
    });
    let mut vp = eframe::egui::ViewportBuilder::default().with_title("ProxyForge").with_inner_size([1440.0, 920.0]).with_min_inner_size([1000.0, 640.0]).with_app_id("proxyforge");
    if let Some(i) = icon {
        vp = vp.with_icon(i);
    }
    let opts = eframe::NativeOptions { viewport: vp, vsync: false, ..Default::default() };
    if let Err(e) = eframe::run_native("ProxyForge", opts, Box::new(move |cc| Ok(Box::new(app::App::new(cc, path))))) {
        eprintln!("{e}");
    }
}

fn render_test(args: &[String]) {
    {
        let art = args.get(3).cloned().unwrap_or_default();
        let out = std::path::PathBuf::from(&args[2]);
        let mut cards = vec![];
        cards.push(Card { name: "Patchouli, Unmoving Great Library".into(), original_name: "Niv-Mizzet, Ghost Counsel".into(), mana_cost: "{2}{W}{W}{B}{B}".into(), type_line: "Legendary Creature — Spirit Dragon".into(), color: "M".into(), legendary: true, rules_text: "Flying\nWhenever you gain life, you may pay that much life. If you do, draw that many cards.\n{T}: Each opponent loses 1 life and you gain 1 life.".into(), flavor_text: "\"The books here are worth all the donations your shrine has received over the past five years.\"\n—Patchouli Knowledge".into(), power: "4".into(), toughness: "4".into(), art_path: art.clone(), artist: "Brian Valeza".into(), set_code: "FRC".into(), collector_number: "10".into(), rarity: "R".into(), ..Default::default() });
        cards.push(Card { name: "Remilia, Eternally Young Scarlet Moon".into(), original_name: "Archon of Cruelty".into(), mana_cost: "{6}{B}{B}".into(), type_line: "Creature — Archon".into(), borderless: true, color: "B".into(), rules_text: "Flying\nWhenever ~ enters or attacks, target opponent sacrifices a creature or planeswalker, discards a card, and loses 3 life. You draw a card and gain 3 life.".into(), flavor_text: "\"Looks like it's going to be a fun night.\"\n—Remilia Scarlet".into(), power: "6".into(), toughness: "6".into(), art_path: art.clone(), artist: "ZUN".into(), rarity: "M".into(), ..Default::default() });
        cards.push(Card { name: "Captain Murasa's Dipper".into(), original_name: "Shark".into(), type_line: "Token Creature — Shark".into(), token: true, color: "U".into(), rules_text: "Flying".into(), power: "X".into(), toughness: "X".into(), art_path: art.clone(), rarity: "T".into(), ..Default::default() });
        cards.push(Card { name: "Yukari, Youkai of Boundaries".into(), original_name: "Jace, Multiverse Architect".into(), mana_cost: "{1}{W}{U}{B}{R}".into(), type_line: "Legendary Planeswalker — Jace".into(), frame: "planeswalker".into(), borderless: true, color: "M".into(), loyalty: "4".into(), art_path: art.clone(), artist: "Volkan Baǵa".into(), rarity: "M".into(), abilities: vec![Ability { cost: "".into(), text: "At the beginning of combat on each opponent's turn, they may pay {2}. If they don't, creatures they control can't attack Jaces you control this turn.".into() }, Ability { cost: "+1".into(), text: "Draw two cards, then put a card from your hand on the bottom of your library.".into() }, Ability { cost: "-3".into(), text: "Exile another target planeswalker or creature you control. Reveal cards from the top of your library until you reveal a creature or planeswalker card. Put that card onto the battlefield and the rest on the bottom of your library in a random order.".into() }, Ability { cost: "".into(), text: "~ can be your commander.".into() }], ..Default::default() });
        cards.push(Card { name: "Sakuya".into(), original_name: "Venser".into(), type_line: "Legendary Planeswalker — Sakuya".into(), frame: "planeswalker".into(), color: "U".into(), color2: "R".into(), loyalty: "3".into(), art_path: art.clone(), abilities: vec![Ability { cost: "+1".into(), text: "Draw a card.".into() }, Ability { cost: "-2".into(), text: "Return target creature to its owner's hand.".into() }, Ability { cost: "-7".into(), text: "You get an emblem with \"Whenever you cast a spell, exile target permanent.\"".into() }], ..Default::default() });
        cards.push(Card { name: "Misty Lake Shore".into(), original_name: "Island".into(), type_line: "Basic Land — Island".into(), color: "U".into(), land: true, big_symbol: true, rules_text: "({T}: Add {U}.)".into(), flavor_text: "\"I have way too much power!\"\n—Eternity Larva".into(), art_path: art.clone(), rarity: "C".into(), ..Default::default() });
        cards.push(Card { name: "Incident Resolver".into(), original_name: "The Monarch".into(), type_line: "Designation".into(), frame: "designation".into(), rules_text: "At the beginning of your end step, draw a card.\nWhenever a creature deals combat damage to you, its controller becomes the monarch.".into(), art_path: art.clone(), rarity: "T".into(), ..Default::default() });
        cards.push(Card { name: "Evil Spirits \"Yukari's Spiriting Away\"".into(), original_name: "Path to Exile".into(), mana_cost: "{W}".into(), type_line: "Instant".into(), color: "W".into(), color2: "U".into(), rules_text: "Exile target creature. Its controller may search their library for a basic land card, put that card onto the battlefield tapped, then shuffle. Pay {10} or {2}{W/U}.".into(), flavor_text: "\"Don't worry, you won't be harmed. You'll just be... elsewhere.\"\n—Yukari Yakumo".into(), ..Default::default() });
        let t0 = std::time::Instant::now();
        let opts = render::Opts::new(2.0, None);
        for (i, c) in cards.iter().enumerate() {
            let t = std::time::Instant::now();
            let r = render::render(c, &opts);
            let ms = t.elapsed().as_millis();
            let rgba = gfx::to_rgba(&r.img);
            image::save_buffer(out.join(format!("rs{i}.png")), &rgba, r.img.width(), r.img.height(), image::ExtendedColorType::Rgba8).unwrap();
            println!("card {i}: {ms} ms, ratio {:.2}", r.text_ratio);
        }
        println!("total {} ms", t0.elapsed().as_millis());
        // second pass: warm caches (like typing in the editor)
        let t = std::time::Instant::now();
        for c in &cards {
            let _ = render::render(c, &render::Opts { scale: 1.3, ..opts.clone() });
        }
        println!("warm preview pass (8 cards @1.3): {} ms", t.elapsed().as_millis());
    }
}
