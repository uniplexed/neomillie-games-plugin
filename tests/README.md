# Tests

One command builds everything and runs every test:

    python tests/run_all.py <work folder> --real-card <card copy> --pupdate <pupdate.exe> <plugins template>

It exits non-zero if any step fails or is left out, and its output is the evidence of a run. It needs Windows on an
NTFS disk (the 1601 dates and the operation counts use Win32 calls), Python 3.11, Rust with the `wasm32-wasip1` target,
`tools/sd_games.py` of the NeoMillie repository, found at `../neomillie/build/wt-json/tools/sd_games.py` or through the
environment variable `SD_GAMES`, and its `tools/cartconv`, found at `../neomillie/build/wt-mlz/tools/cartconv` or
through `CARTCONV`. The work folder is scratch space. The steps write only there and in the
repository's `target` folders; the pupdate step also starts the pupdate.exe it is given, on a folder inside the work
folder.

Three things come from outside the repository and are given on the command line:

- `<card copy>`: a folder with the `Assets`, `Saves` and hidden folders of a real card, the JSONs whole (other files
  may be empty). Without it, pass `--without-real-card`; the run then ends as not green.
- `<pupdate.exe>`: a copy of pupdate kept for tests. It is only ever started with `-p` on a folder the test made,
  because it moves its `plugins` folder there. Give it only folders made for the tests.
- `<plugins template>`: a folder holding `plugins/uniplexed.neomillie-games-plugin/` and `pupdate_settings.json` as
  pupdate leaves them after installing the plugin once. The test puts this build's `plugin.wasm` in a copy of it.

## What is tested against what

Five implementations of the same rules are compared on the same cards:

| Name | What it is |
|---|---|
| model | `tests/model.py`: the rules written from the plugin's description, applied to a card held in memory |
| native | `examples/sync.rs`: the plugin's code built for the PC |
| new | `plugin.wasm` in `tests/host-new` (extism 1.41.0, wasmtime-wasi 49: Pocket Sync 7.2.1's runtime) |
| old | `plugin.wasm` in `tests/host-old` (extism 1.13.0, wasi-common 37: pupdate 5.10.2's runtime) |
| script | `tools/sd_games.py`, shipped in the core's zip as `uniplexed-NeoMillie-games.py` |

After a run each card must be the tree the model gives (paths, sizes, SHA-256), and each implementation's last line
and its count of memory cards left in place must be the model's. On wasm the plugin reads and changes the card through
WASI calls of its own (`mod card` in `src/lib.rs`), which only the wasm build has, so every test that can runs
under both hosts as well.

## The steps

| Step | What it covers |
|---|---|
| `cargo test` | Unit tests: one for each of the six defects fixed in 0.1.3, and the cases 0.1.2 had |
| `wasm_imports.py` | `plugin.wasm` imports only WASI calls that return no file times, so it cannot ask for them on any host |
| `sd_games.py --selftest` | The script's own tests |
| `fakecard.py selftest` | The card generator gives the same card and the same changes for the same seed |
| `cases.py` | 25 small cards with the outcome written by hand, on the four implementations: each rule, each odd input, and a folder whose listing is larger than the plugin's first buffer |
| `menu.py` | `start`'s choices; eleven answers that must return Exit, print nothing and leave the card alone; Hide and Show; six answers to one instance of the plugin, after which the host must hold no more handles than before; under both hosts |
| `fuzz.py` | Random cards and random sequences of user changes and runs, on the four implementations against the model |
| `cut.py` | The run stopped after each change it makes to the card (native and script), then run again |
| `old_times.py` | Cards whose every entry was last read in 1601, under both hosts, with the times set again before each run |
| `timing.py` | Cards of 250, 300, 1,000 and 2,000 games under both hosts: the result against the model, the time, and the file system operations per game |
| `realcard.py` | A copy of a real card: Hide, Show, Hide on the four implementations, and the same by pupdate.exe |
| `mutants.py` | 45 faults put in `src/lib.rs` one at a time; each must make one of the steps above fail, after a copy without a fault has passed them all |

`fakecard.py` builds cards with: games with all, some or none of their files; file names and JSON names that differ
only in case; `.JSON`; macOS `._` files and other dot files in every folder; broken JSON, JSON that is not an
instance, and JSON only a lenient parser takes (NaN, `1e999`, a lone surrogate, a byte order mark, UTF-16, a file over
1 MiB); an instance without slots; `data_path` naming a file, going through a file, nested, `..`, absolute, with a
backslash, empty, with a trailing dot, with `*`, with a drive letter, naming an empty or a missing folder; kana,
half-width and full-width characters, accents composed and decomposed; the same JSON in the list and the hidden folder
and in the `_alternatives` of each; memory cards in `Saves/.../_alternatives` with and without a name clash; folders
where a file is expected and files where a folder is expected; no hidden folder, an empty one, a file in its place; a
card without the core. Its changes between runs: a game's files copied, one removed, a folder removed, a 0.6.2 or a
0.6.1 core zip unzipped over the card, 0.6.1's layout, a game added by hand.

## Running one step

    python tests/cases.py <work> [--only text] [--impls native new old script]
    python tests/fuzz.py <work> <first seed> <count> [--steps N] [-j N] [--impls ...] [-v]
    python tests/cut.py <work> [--seeds N]
    python tests/old_times.py <work> [--seeds N]
    python tests/timing.py <work> [--wasm plugin.wasm] [--sizes 250 2000]
    python tests/mutants.py <work> [--only text]

`fuzz.py -v` keeps the cards of each seed. A seed that differs is settled (which side is wrong, by the rules at the
top of `model.py`) and written as a case in `cases.py`.

To see what the tests say of another build, point `PLUGIN_NATIVE` and `PLUGIN_WASM` (and `SD_GAMES`) at it. With
`--trees-only` the fuzz compares the cards and not the lines, which 0.1.2 worded differently: of seeds 0 to 199, the
0.1.2 plugin differs from the model on 125 and the script of that time on 108.

## Compressing to .mlz

The oracle is `tools/cartconv`. The games are bytes made by the tests.

| Step | What it covers |
|---|---|
| `gen_games.py` | `src/games.rs` is the game list of `cartconv` (`--write` regenerates it) |
| `mlz_cases.py` | Darksoft folders, zips (deflate and stored), `.neo` with and without settings, `prom1`, V2, an accented name, each against what `cartconv` writes: header, settings block, decoded regions and which regions are compressed; Keep, Replace, Keep then Replace; duplicate names, a broken and a corrupt zip, an `.mlz` of another game, a folder two JSONs name; what Replace must not delete or rename: an `.mlz` with other settings, a `.neo` of a known set, a corrupt raw zip entry, a zip with other files, an incomplete game. Native and both hosts |
| `mlz_room.py` | A full card, a write that fails halfway, a byte stored wrong before and after the read back, a file the file system cannot take; the next game goes on. Native and both hosts |
| `mlz_cuts.py` | The run stopped after each change to the card, for Keep, Replace and Keep then Replace, then run again twice; the second run is stopped too. Natively at every change, in the hosts with `--quick` (every third of the second run). And the games removed after a stop |
| `mlz_menu.py` | What `start` offers for each core version, the two questions, answers that must change nothing; both hosts |
| `mlz_big.py` | A 100 MB game, one that compresses and one of noise, natively and in both hosts: seconds and peak memory |
| `mlz_mutants.py` | Faults put in `src/compress.rs` and `src/source.rs` one at a time; each must make one of the steps above fail |

The native build for these is `examples/compress.rs`. The test settings (stop after the nth change, card size, largest
file, failing and corrupting writes) reach the module as configuration of the test hosts; the real hosts give none.

## What is not covered

- A FAT32 or exFAT volume. Making one on this PC needs administrator rights (diskpart), so every card here is on NTFS.
  NTFS compares names without case as exFAT does, but with its own table.
- A card over USB, and the Pocket's own USB SD access. `timing.py` counts the host's file system operations instead,
  which is what costs time there, and measures time on a local disk.
- Pocket Sync itself: its runtime is the one in `host-new`, but the application was not driven.
- macOS and Linux hosts.
- An `.mlz` written by the plugin, run on a Pocket.
- Zip64 zips, which the plugin refuses, and names in a zip that are not UTF-8.
- A host that limits the plugin's memory.
- Access time 0 exactly. Windows takes 0 as "leave it" when setting a time, so the tests set FILETIME 1, which is
  still 1601 and takes the same path through pupdate's runtime (the `stat:` mutants show it panics there).
- A run cut in WASM. `cut.py` cuts the native build and the script after each of their changes; in WASM the same code
  makes the same changes in the same order, through the hosts' calls.
- A JSON nested deeper than 128 levels, which the plugin's parser refuses and Python's takes.
- A JSON that cannot be opened. `cargo test` has it for the native build on Windows; under the hosts a locked file is
  left out of the listing by the runtime itself.
