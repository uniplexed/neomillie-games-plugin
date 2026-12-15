# NeoMillie Games

A [Pocket plugin](https://github.com/openfpga-library/pocket-plugin) for the NeoMillie Neo Geo core on the Analogue
Pocket. The core lists every supported game, whether its files are on the SD card or not. This plugin hides the games
whose files are missing and can show all of them again. It can also compress the games to `.mlz` files, which take less
room on the card.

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

## Compress games to .mlz

The choice is offered when the core on the card is 0.6.2 or later. An older core gets a line that says to update.

It looks for games in three places: the folders of `Assets/ng/common/` that hold `prom` and `crom0` (the Darksoft
layout), the Darksoft `.zip` files there, and the `.neo` files in `Assets/ng/uniplexed.NeoMillie/`. It says how many it
found, what they take now and about what they will take, and which ones cannot be compressed and why. The "after" figure
is a fixed estimate of 5/12 of the size; the line each game ends with has the real one. Then it asks:

- **Keep the originals** writes the `.mlz` files and leaves everything else. The game list then shows a game twice.
- **Replace the originals** works one game at a time. A game's files are deleted only after its `.mlz` has been written,
  read back, decoded and compared with them. Its JSON moves to the hidden folder, so the game is listed once.

Each file is `Assets/ng/uniplexed.NeoMillie/<name>.mlz`, where the name is that of the game's JSON, so its memory card in
`Saves/ng/uniplexed.NeoMillie/` stays the same one. A set without a JSON is named as NeoMillie's converter names it.
A `.neo` keeps its own file name.
The shared BIOS files stay as they are.

What stays as it is, with a line that says so:

- A game whose name another one already has: the first is compressed.
- An `.mlz` that is there already. With Replace it is compared with the game's files first, and they stay if it is not
  the same game.
- The files and the JSON of a folder that two JSONs name. The `.mlz` is still written.
- With Replace, the files and the JSON of a game that lacks a file its JSON loads, and a zip that holds anything besides
  the game's files. The `.mlz` is still written.
- A game that does not fit on the card. No other file is deleted to make room. Writing a game asks for its full size plus
  256 MB, more than the file ends up taking.

A run that is stopped part-way leaves every game with its original files or a checked `.mlz`. The next time the plugin
starts, whatever you then choose, it finishes the game or removes the unfinished file.

"Show every game" after Replace brings back the JSONs of compressed games, whose files are gone; "Hide" hides them
again.

## MAME zips

The plugin cannot convert MAME zips. Converting one takes lithogen, a separate program, and pupdate and Pocket Sync run
a plugin in a sandbox that cannot start another program. Use [NeoMillie
Converter](https://github.com/uniplexed/neomillie/releases) for MAME zips: it runs lithogen and writes `.mlz`, `.neo` or
Darksoft files. The plugin does compress zips of Darksoft sets.

## Changes

0.2.1

- A `.neo` that keeps its ADPCM-B sound (V2) in a region of its own keeps that layout when it is compressed, so its
  sound plays right. 0.2.0 put that region at the Darksoft layout's offset.
- The protection table has the rows the core uses for `.neo` files made by other tools.

0.2.0

- "Compress games to .mlz", described above.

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

Compressing has been tested with synthetic games, and with three real games on a Pocket's exFAT card over its USB
access, where the `.mlz` files came out with the same contents as the ones from NeoMillie Converter. It was run in test
hosts with the runtimes of Pocket Sync 7.2.1 (extism 1.41.0) and pupdate 5.10.2 (extism 1.13.0). Not tested: the Pocket
Sync and pupdate applications themselves with this version, a FAT32 volume, macOS and Linux. `tests/README.md` has the
details.

## Build

    rustup target add wasm32-wasip1
    cargo test
    cargo build --target wasm32-wasip1 --release

The tests, and how to run all of them with one command, are in `tests/README.md`.

To release, run the "Release" workflow (`.github/workflows/release.yml`) with the version in `Cargo.toml`. It tests
and builds first and then creates the release with `plugin.wasm` and `plugin.json` attached, so a build that fails
stops before any release exists. The hosts use the release title as the plugin's version.

## Licence

GPL-3.0-or-later. `THIRD_PARTY_NOTICES.md` lists what comes from elsewhere.
