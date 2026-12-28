//! The "Help me" window: short guides by topic.

use crate::app::App;
use crate::updater;
use eframe::egui;

pub const TOPICS: &[(&str, &str)] = &[
    (
        "Getting started",
        "ProxyForge makes proxy cards: your own names and art on real Magic cards, printed on sheets ready to cut.

1. Start a card
   • Search Scryfall (Ctrl+F) to start from a real card: its cost, type and text are filled in for you.
   • Or Import > Decklist from Scryfall to make a whole deck at once (paste a list like \"1 Sol Ring\").
   • Or ➕ New card for an empty card.

2. Make it yours
   • Type your proxy name in Name. The real card's name can be shown in a small banner under it (\"print it\").
   • Drop an image on the window to use it as the art. Drag and scroll on the preview to place it.

3. Print
   • Export (Ctrl+P) makes a print-ready PDF. Print it at 100 % / \"actual size\", never \"fit to page\".

Your work is saved in a .pfproj file. Art files stay where they are, so keep them next to the project if you move it to another computer.",
    ),
    (
        "Finding & importing cards",
        "Search Scryfall (Ctrl+F)
   Type any part of a card's name. Pick a card to add it, with its text and type.

Decklist from Scryfall
   Paste a list, one card per line: \"1 Sol Ring\", \"4x Lightning Bolt\", \"1 Sol Ring (C21) 263\".
   Add your proxy name after \"=\": \"1 Sol Ring = Hakkero\".
   Section titles like \"Commander:\" or \"Lands\" and lines starting with // are skipped.
   You can also drop a .txt or .dec file on the window.

Deck links
   In the decklist window, paste a link from Archidekt, Moxfield, MTGGoldfish or TappedOut and click
   Get the list. The deck's categories (Archidekt) or tags (Moxfield) become categories of the card list.
   Private decks can't be read: export them as text on the site and paste the list instead.

Common tokens (Import > Common tokens…)
   Treasure, Food, Clue, Blood, Map, Banana, Soldiers, Zombies, Thopters and more, ready-made.
   With internet they get the official token art; tokens with no official card (like Banana) are made
   from the built-in version. In a decklist's \"Tokens:\" section, the built-in ones are used whenever
   Scryfall has no match.

Precon decks (Import > Precon deck…)
   Every preconstructed deck: Commander decks, theme decks, intro and planeswalker decks,
   Challenger decks, Jumpstart, Secret Lair and more. Search by name, set code or year,
   pick a deck and choose proxies or real pictures. The exact printings of the deck are used,
   its commander is marked, the tokens that came with it are included, and the cards go in a
   deck of the project named after the precon (change the name if you like).

Tokens in a decklist
   Under a \"Tokens:\" line, write a token's name, with Scryfall search filters in brackets to pick the right one:
   4 Ogre [c:r pow=3 tou=3]    3 Wall [pow=0 tou=4 o:defender]

Other imports (Import menu)
   • Art from a folder: matches image file names to card names.
   • Cards from another project, or from a CSV/TSV spreadsheet.

Real card pictures
   Cards you don't need to customize (basic lands, staples) can use the official card picture,
   printed as it is: choose \"Real card picture\" in Search Scryfall or Import decklist.
   Your own ready-made images (MPCFill, print-shop files) work too: Art tab > A whole card,
   and tick \"has a print bleed edge\" if the file has one.

Choosing a printing
   Art tab > Printings… (or right-click a card) shows every printing of the real card.
   Pick one to use its art (or its whole picture).

The list on the left can be searched, and filtered by progress and by card type.",
    ),
    (
        "Editing a card",
        "Card section
   Name, real card name, mana cost, type line, power/toughness or loyalty.

Text
   The rules text uses simple markup (Help > Text markup & shortcuts):
   {T} tap, {2}{U} mana, ~ for the card's own name, <i>italic</i>, (reminder text).
   An empty line adds a small gap between paragraphs.
   Flavor text has its own box and is always italic.

Text too small?
   ProxyForge shrinks text that doesn't fit. Card > Check all cards for text that is too small
   lists the cards where it got hard to read; shorten the text or the flavor text there.

Many cards at once
   Select several cards (Ctrl+click, Shift+click) and use ✏ Edit many… (Ctrl+E) to change
   artist, set code, frame color and more on all of them.

Undo / redo: Ctrl+Z / Ctrl+Y.",
    ),
    (
        "Art",
        "• Drop an image file on the window, or choose one in the Art tab.
• On the preview: drag to move the art, scroll to zoom, double-click to crop precisely.
• Card > Crop art… and Reset crop are also in the right-click menu of the preview.
• Import > Art from a folder sets art for many cards at once, by file name.

Use large images when you can (at least 700 pixels wide) so prints stay sharp.
Dungeons have no art.",
    ),
    (
        "Frames, colors & special cards",
        "Pick a look (Normal, Planeswalker, Saga, Dungeon), or one under Other looks (Monarch, Class, Case, Adventure, Omen, Battle, Split, Room, Aftermath), then mix any options on top:
   • Token: token frame with a rounded art window and a centered name.
   • Borderless: the art fills the whole card, on every look. The See-through text box slider then lets the art show through the rules box.
   • Legendary crown, Land texture, Big mana symbol.
   • Back-face colors: darker frame with white text, like the back of transforming cards.
   • Transform icon: sun, moon, modal triangles and more, at the start of the title.
   • Frame art: showcase frames (Praetor, Snow, Classic shifted, Paradox) for Normal and Saga.
Options that don't fit a look are greyed out.

Presets
   Frame > Presets saves a card's look, options, colors and text sizes under a name.
   Pick a preset to apply it to the selected cards. Presets work in every project.

Text and art
   Details > Text colors: your own color for the name and the rules text.
   Details > Quick sizes: smaller or larger text in one click.
   Art > Adjust the art: brightness, contrast and saturation (the image file isn't changed).

Colors
   Pick a color for each of the two color slots. Two different colors make a two-color frame.
   \"Custom color…\" accepts any color (picker or hex like #7A3FA0).

Sagas
   One chapter per line:
   I — Create a 2/2 red Goblin token.
   II, III — Draw a card.
   The reminder line is added automatically if you leave it out.

Dungeons
   One room per line, with where it leads:
   Yawning Portal — You gain 1 life. (Leads to: Dungeon Level)
   Without \"Leads to\", an empty line starts the next floor.

Classes
   Level 1 text first, then a line like \"{1}{G}: Level 2\" before each next level's text.

Cases
   The case's ability, then \"To solve — condition\" and \"Solved — ability\".

Adventure and Omen
   The creature or permanent goes in the normal fields; the spell goes in the Adventure spell (or Omen spell) section below the text.

Battles
   The defense goes in the Defense field. The card is printed sideways. Put the card it turns into on its Back side.

Split, Room and Aftermath
   The left (or top) half uses the normal fields, the other half the Second half section, with its own color and, if you like, its own art. Aftermath halves are printed one upright, one sideways.

Planeswalkers: one ability per row, leave the cost empty for a static ability.
Four abilities switch to the tall frame.",
    ),
    (
        "Printing & cutting",
        "Export (Ctrl+P) > Print-ready PDF. Cards are exactly 63 × 88 mm.

Print at 100 % / \"actual size\". \"Fit to page\" makes the cards too small.

Which cards
   • All cards, the selected ones, the ones changed since the last print, or some Categories
     (tick them in the Categories list at the top of the Export window).
   • Card order > By category follows the card list's categories; tick \"Each category on a new sheet\"
     to keep categories apart after cutting.

Settings
   • Bleed: extends each card's edge a little, so a slightly off cut still looks clean.
     Stretch, Mirror (best on borderless art) or Black.
   • Card order: as in the list, or by type, color, mana value, name, real name or rarity
     (the commander goes first and tokens last).
   • Gap between cards: space to cut between cards.
   • Cut marks: lines from the page edge to each card edge, plus a small cross where four cards meet.
   • Sheet background: the color around the cards and in their rounded corners.
     Black (with white marks) hides small cutting errors best.
   • The preview on the right updates as you change settings; click it to enlarge.
   • Print \"Changed since last print\" to reprint only cards that are new or edited since your last PDF.
   • The Sheet column in the card list shows which sheet each card lands on.

Cards print the wrong size?
   Use Printer calibration in the Export window: print the test page, measure it with a ruler,
   type what you measured, and every card is corrected.",
    ),
    (
        "Card backs & double-faced cards",
        "Double-faced cards
   In the Card tab, under Back side, pick which card goes on the back, or click New back face.
   The back face only prints behind its front (↻ in the list marks a card with a back,
   ↪ marks a back face). Under the preview, \"Show the back\" flips between the two.
   Cards imported from Scryfall with two faces are linked like this automatically.

Two-sided tokens
   Card > Make tokens two-sided… puts tokens back to back: different tokens together to save
   paper, or the same token on both sides.

Common card back
   In the Export window, under Backs, tick the common back and choose an image.
   It goes behind every card that has no back face of its own.

Each sheet is followed by its back page, mirrored so each back lands behind its card.
Print double-sided and flip on the LONG edge.
Export > Backs > Duplex test sheet prints two numbered pages to check your printer first.

If backs come out shifted, check your printer's duplex settings and print one test sheet first.",
    ),
    (
        "Decks, stats & sharing",
        "Decks
   One project can hold several decks. The tabs above the card list show one deck at a time;
   ➕ Deck adds one, right-click a tab to rename or delete it. Right-click cards > Move to deck.
   New cards go into the deck you're looking at, and printing uses that deck.

Copies
   Change the number in the × column of the card list directly (drag or type).

Duplicates
   ⚠ in the list marks two cards with the same proxy name, or the same real card twice.
   The \"Duplicates\" filter lists them.

Rename from a list (Card menu)
   Paste lines like \"Yuuma, Avaricious Beast God = The Locust God\" to name many cards at once.

Set symbol maker (Card menu, or Details > Make a set symbol)
   A simple set symbol: shape, letters and rarity color, for one card, the selection or a deck.

Deck stats (View menu)
   Mana curve, colors, card types and how far along your proxies are.

Commander checks (in Deck stats)
   Right-click your commander > Set as commander (👑). Deck stats then checks: 100 cards,
   one copy of each card, color identity, and how many Game Changers (for the brackets).

Export decklist (File menu)
   Real names for Moxfield or Archidekt, or with your proxy names to import back into ProxyForge.

Pack project into a .zip (File menu)
   The project and every picture in one file. On another computer: File > Open packed project.",
    ),
    (
        "Little helpers",
        "Card list
   • Click a column title to sort by it (click again to reverse, a third time to go back).
   • Drag a row to move the card. Change copies right in the list.
   • 🕘 lists the cards you looked at last.

Categories
   • Right-click cards > Move to category > New category… to group them (or Ctrl+K > New category).
   • Click a category's title to fold or unfold it; double-click it (or right-click > Rename…) to rename it.
   • Drag cards onto a category to move them there. Right-click a title to move it up or down, fold or
     unfold all, or remove it (its cards stay, without a category).
   • Imported decklists are grouped by their section titles (\"Ramp:\", \"Monkeys and Apes:\"…).
     Export > Decklist writes the categories back as section titles.
   • With several cards selected, the right side shows what you can change on all of them at once.

While typing
   • Under the mana cost: the symbols as they will print, and the mana value.
   • Under the rules text: unknown symbols like {qq} and words that look misspelled.
   • Swap next to the name exchanges your name and the real card's name.

Big preview (F11)
   • Hover the card to magnify it. \"Actual size\" shows it at print size (measure once with a ruler to set it).
   • Compare puts another card next to it.

Files
   • Each save keeps the last 5 versions in a \"ProxyForge backups\" folder next to the project
     (File > Open backups folder).
   • File > Find missing art looks for moved images in a folder you choose.
   • File > Clean up unused art moves images no card uses into art/unused.

Printing
   • The Export window remembers the folder you saved to last, and names the file after the project.
   • \"Test with this card\" prints one copy of the selected card to check size and colors.
   • \"Last printed\" shows the print history of the project.

View > Interface size makes everything bigger or smaller.",
    ),
    (
        "Keyboard shortcuts",
        "Ctrl+N   new card
Ctrl+D   duplicate card
Ctrl+F   search Scryfall
Ctrl+E   edit many cards
Ctrl+M   mark card done
Ctrl+S   save
Ctrl+O   open project
Ctrl+P   export for printing
Ctrl+Z / Ctrl+Y   undo / redo

↑ / ↓          previous / next card
Alt+↑ / Alt+↓  move the card up / down in the list
Delete         delete the selected cards (a message offers Undo)

Ctrl+K         command palette: type what you want to do, or a card name
Ctrl+A         select every card in the list
Ctrl+C / Ctrl+V   copy / paste cards (also between two ProxyForge windows)
Ctrl+Shift+C / Ctrl+Shift+V   copy / paste a card's look onto other cards
+ / -          one more / one less copy of the selected cards
F11            big preview (Esc closes it)

Drop an image on the window: art for the selected card.
Drop a .pfproj: open it. Drop a .txt/.dec decklist: import it.",
    ),
    (
        "Updates",
        "ProxyForge checks for a new version when it starts (you can turn this off in the Help menu).

When one is available, a bar appears at the top: click Update now. ProxyForge saves your project,
downloads the new version, replaces itself and restarts. Nothing to install.

You can also use Help > Check for updates, or download releases from the GitHub page.",
    ),
    (
        "Troubleshooting",
        "\"Windows protected your PC\"
   ProxyForge isn't digitally signed. Click \"More info\" then \"Run anyway\".

Scryfall search doesn't work
   Check your internet connection. Scryfall may also be briefly down; try again later.

The program closed unexpectedly
   A crash.log file is saved in your settings folder (button below). Send it with your report.
   Unsaved work is recovered from the autosave the next time you start.

Cards print too small or shifted
   Print at 100 %, then use Printer calibration (see Printing & cutting).

Update fails
   If ProxyForge is in a protected folder (like Program Files), move it to Documents or the Desktop,
   or download the new version from the GitHub page.",
    ),
];

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.help_open {
        return;
    }
    let mut open = true;
    egui::Window::new("Help")
        .open(&mut open)
        .collapsible(false)
        .default_size([760.0, 520.0])
        .min_width(560.0)
        .default_pos(ctx.content_rect().center() - egui::vec2(380.0, 260.0))
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(190.0);
                    for (i, (title, _)) in TOPICS.iter().enumerate() {
                        if ui.selectable_label(app.help_topic == i, *title).clicked() {
                            app.help_topic = i;
                        }
                    }
                    ui.add_space(12.0);
                    ui.separator();
                    if ui.button("🐞 Report a problem…").on_hover_text("Opens the GitHub issues page").clicked() {
                        updater::open_url(updater::ISSUES_URL);
                    }
                    if ui.button("📁 Settings & crash log folder").clicked() {
                        updater::open_folder(&crate::model::config_dir());
                    }
                    if ui.button("🌐 ProxyForge on GitHub").clicked() {
                        updater::open_url(updater::REPO_URL);
                    }
                    ui.add_space(6.0);
                    ui.weak(format!("Version {}", env!("CARGO_PKG_VERSION")));
                });
                ui.separator();
                let (title, body) = TOPICS[app.help_topic.min(TOPICS.len() - 1)];
                ui.vertical(|ui| {
                    ui.heading(title);
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().id_salt(("help", app.help_topic)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.label(egui::RichText::new(body).size(14.0));
                    });
                });
            });
        });
    if !open {
        app.help_open = false;
    }
}
