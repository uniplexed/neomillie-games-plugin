# NeoMillie Games

A [Pocket plugin](https://github.com/openfpga-library/pocket-plugin) for the NeoMillie Neo Geo core on the Analogue
Pocket. The core lists every supported game, whether its files are on the SD card or not. This plugin hides the games
whose files are missing and can show all of them again.

## Use

Add `https://github.com/uniplexed/neomillie-games-plugin` as a plugin in pupdate or Pocket Sync and run it with the
Pocket's SD card selected. "Hide games that are not on the card" moves the JSON of each game whose folder in
`Assets/ng/common/` lacks a file to `uniplexed-NeoMillie-hidden/` at the card's root, and moves back the ones whose
files are now there. "Show every game" moves every hidden game back. Any other answer leaves the card as it is.

Run it again after adding games or installing a new version of the core. It shares its hidden folder with
`uniplexed-NeoMillie-games.py` from the core's zip, so either one can undo the other.

Clone sets that version 0.6.1 of the core put in an `_alternatives` subfolder move up to the single list, and so do
their memory cards in `Saves/ng/uniplexed.NeoMillie/_alternatives/`. A memory card is never overwritten or renamed:
if another card already has its name in the folder above, it stays in `_alternatives` and a line names it, on every
run until you move or delete one of the two.

What the plugin leaves where it is:

- Files whose names start with a dot, such as macOS's `._` files.
- JSON files that are not game entries (not JSON, without an `instance`, over 1 MiB). A Hide pass counts them apart:
  "N files that are not game entries left as they are".
- A game whose `data_path` is not a folder under `Assets/ng/common/`: it names a file, starts with `/`, or holds `..`
  or a backslash. A line names the JSON and the reason.
- A JSON that cannot be read or moved. A line names it and the run goes on with the rest.

A line is printed for every 25 games checked. The last line gives the totals, and how many problems there were if
there were any. The run only stops early when `Assets/ng/uniplexed.NeoMillie/` is not on the card.

## Changes

0.1.3

- A run on a large list no longer slows down with the square of its size. Under both hosts 0.1.2 made 90 to 104 file
  system calls per game on a card of 250 games and 165 to 170 on one of 1,000; 0.1.3 makes 42 to 53 at any size
  (measured on a local disk, see `tests/timing.py`; a card over USB was not measured).
- A line for every 25 games checked, so the host's window shows that the plugin is working.
- One odd file no longer stops the run: it is named, with the reason, and the rest is done.
- Only the two choices of the menu change the card. 0.1.2 ran "Hide" for any answer it did not know.
- A 0.6.1 memory card that cannot move up because its name is taken is named, as described above.
- The last line no longer counts files that are not game entries as games.
- A folder with the name of a game's file no longer counts as the file, and a folder with a hidden JSON's name in the
  list no longer makes the plugin delete that JSON.
- A slot without a file name makes the JSON "not a game entry" instead of hiding it.

Tested with the runtimes of Pocket Sync 7.2.1 (extism 1.41.0) and pupdate 5.10.2 (extism 1.13.0) in the test hosts of
`tests/`, and with pupdate 5.10.2 itself on a copy of a real card's folders, all on Windows and an NTFS disk. Not
tested: Pocket Sync itself, a card over USB, a FAT32 or exFAT volume, macOS and Linux. `tests/README.md` has the
details.

## Build

    rustup target add wasm32-wasip1
    cargo test
    cargo build --target wasm32-wasip1 --release

The tests, and how to run all of them with one command, are in `tests/README.md`.

To release, run the "Release" workflow (`.github/workflows/release.yml`) with the version in `Cargo.toml`. It tests
and builds first and then creates the release with `plugin.wasm` and `plugin.json` attached, so a build that fails
publishes nothing. The hosts use the release title as the plugin's version.

## Licence

GPL-3.0-or-later.
