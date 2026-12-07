# NeoMillie Games

A [Pocket plugin](https://github.com/openfpga-library/pocket-plugin) for the NeoMillie Neo Geo core on the Analogue
Pocket. The core lists every supported game, whether its files are on the SD card or not. This plugin hides the games
whose files are missing and can show all of them again.

## Use

Add `https://github.com/uniplexed/neomillie-games-plugin` as a plugin in pupdate or Pocket Sync and run it with the
Pocket's SD card selected. "Hide games that are not on the card" moves the JSON of each game whose folder in
`Assets/ng/common/` lacks a file to `uniplexed-NeoMillie-hidden/` at the card's root, and moves back the ones whose
files are now there. "Show every game" moves every hidden game back. Clone sets that version 0.6.1 of the core put in
an `_alternatives` subfolder, with their memory cards, move up to the single list. Files whose names start with a dot,
such as macOS's `._` files, and JSON files that are not game entries stay where they are.

Run it again after adding games or installing a new version of the core. It shares its hidden folder with
`uniplexed-NeoMillie-games.py` from the core's zip, so either one can undo the other.

Tested with pupdate 5.10.2 and Pocket Sync 7.2.1.

## Build

    rustup target add wasm32-wasip1
    cargo test
    cargo build --target wasm32-wasip1 --release

Publishing a GitHub release runs `.github/workflows/release.yml`, which attaches `plugin.wasm` and `plugin.json` to
it. The hosts use the release title as the plugin's version.

## Licence

GPL-3.0-or-later.
