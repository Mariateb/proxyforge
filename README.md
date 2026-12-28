# ProxyForge

A proxy card editor for Magic: The Gathering. Give real cards your own names and art,
then print them on sheets ready to cut.

**[Download the latest version](https://github.com/Mariateb/proxyforge/releases/latest)** (Windows, one .exe, nothing to install)

## What it does

- Start cards from Scryfall: search a card, import a whole decklist (tokens included), or pick any
  official precon deck (Commander, Jumpstart, Secret Lair…).
- Your own name on the card, with the real card's name in a small banner if you want it.
- Drop an image on the window for the art; drag and scroll to place it, or crop precisely.
- Frame looks: normal, planeswalker (3 and 4 abilities), saga, dungeon, monarch, class, case, adventure, omen, battle, split, room, aftermath, with options
  that combine freely: token, borderless, legendary crown, land texture, back-face colors,
  transform icons, big mana symbol. Any color, two-color frames and custom hex colors.
- Double-faced cards: put any card on the back of another; two-faced Scryfall cards are linked
  automatically, and tokens can be made two-sided in one click.
- Print-ready PDF with cards at exactly 63 × 88 mm and a live preview: bleed (stretched, mirrored or black), gaps, cut marks, card order,
  sheet background color, back faces and card backs for double-sided printing, printer calibration.
- Real card pictures (Scryfall or your own MPCFill files) next to custom proxies, and a print picker.
- Several decks per project, deck stats with Commander checks, decklist export, rename from a list, duplicate warnings.
- Card presets, showcase frames, text colors, art adjustments, a set symbol maker.
- Pack a project with all its pictures into one .zip to share it.
- Card list categories you can rename and fold, filled in from a decklist's section titles;
  print some categories only, or each one on its own sheets.
- Import from a deck link (Archidekt, Moxfield, MTGGoldfish, TappedOut) and add common tokens
  (Treasure, Food, Banana…) ready-made, even offline.
- Quick to use: command palette (Ctrl+K), copy/paste cards and styles, drag to reorder, sortable list,
  big preview with magnifier and real-size view, spell check, automatic backups, missing-art finder.
- Updates itself: when a new version is out, click **Update now**.
- Help built in (F1).

## First start

Windows may say "Windows protected your PC" because the program isn't digitally signed:
click **More info**, then **Run anyway**.

Print the PDF at **100 % / actual size**, never "fit to page".

Settings, autosaves and `crash.log` are in `C:\Users\<you>\.proxyforge`.

## Building

Rust 1.91+. `cargo build --release` builds for the current system.
`build_win.sh` cross-builds the Windows .exe from Linux with MinGW
(it needs a `x86_64-pc-windows-gnu` toolchain and `x86_64-w64-mingw32-windres` for the icon).

## Releases and the updater

The app checks `releases/latest` of this repository. To publish an update:

1. Raise `version` in `Cargo.toml` (the .exe version info follows it).
2. Write what changed in `release-notes.md` (shown in the app under "What's new").
3. Commit and push to `main`.

GitHub Actions (`.github/workflows/release.yml`) sees a version with no release yet, builds
`ProxyForge.exe`, tags `v<version>` and publishes the release. Pushes that don't change the
version publish nothing.

## Credits

- Card frames, symbols and fonts: [Magic Set Editor Full Magic Pack](https://github.com/MagicSetEditorPacks/Full-Magic-Pack)
  (see `assets/CREDITS.txt`).
- Card data: [Scryfall](https://scryfall.com).

ProxyForge is unofficial fan content, not approved or endorsed by Wizards of the Coast.
Magic: The Gathering, its card frames, symbols and names are property of Wizards of the Coast.
Proxies are for casual play only, not for sale.
