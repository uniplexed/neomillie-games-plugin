# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Named cases: one small card each, run by every implementation, with the outcome written out by hand.

    python tests/cases.py <work folder> [--impls native new old script] [--only text]

Each case builds its card once per implementation, runs Hide (or Show), and checks three things: the card and the
last line are the model's (as in the fuzz), every implementation printed the lines the case expects, and the card
holds what the case says, which checks the model against a person's reading of the rules. A difference the fuzz finds
becomes a case here, with its seed.

The fuzz found no difference between the four implementations of 0.1.3. Run on 0.1.2 (tests/README.md says how) it
differs on most seeds, and these are the causes, each held by a case:

  seeds 185, 197   data_path "..": 0.1.2 looked in Assets/ng and hid the game
                   -> a data path that is not a folder under common stays and is named
  seeds 189, 194   data_path names a file: the run ended with "Not a directory" and did nothing else
                   -> the same case
  seeds 181, 184   a data_path Windows cannot open (a *, a drive letter): the native run ended with os error 123
                   -> data paths are followed name by name
  seeds 184, 189   the script of that time crashed reading a folder named like a JSON, and seed 196 deleting one
                   -> a folder with a JSONs name in the list keeps the JSON
"""
import pathlib
import shutil
import sys
import unicodedata

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import fakecard  # noqa: E402
import fuzz  # noqa: E402
import harness  # noqa: E402
from fakecard import ALT, COMMON, HIDDEN, LIST, SAVES, entry, write  # noqa: E402

CASES = []


def case(show_all=False, last=None, says=(), has=(), lacks=()):
    """Registers a card builder. last: the last line, without the paths; says: texts some line must hold (a tuple of
    texts: all in one line); has, lacks: paths that must and must not be on the card afterwards."""
    def add(build):
        CASES.append((build.__name__.replace("_", " "), build, show_all, last, says, has, lacks))
        return build
    return add


def game(card, title, folder, files=("prom",), where=LIST, note="list"):
    write(card / where / f"{title}.json", entry(folder, list(files), note))


def rom(card, folder, *files):
    for f in files or ("prom",):
        write(card / COMMON / folder / f, b"rom")


@case(last="Error", lacks=[HIDDEN])
def a_card_without_the_core(card):
    rom(card, "a")
    write(card / "Assets/ng/another.core/Game.json", entry("a", ["prom"], "other core"))


@case(last="Error", has=[LIST])
def a_file_where_the_list_should_be(card):
    write(card / LIST, b"x")


@case(last=f"1 games in the list, 2 hidden in {HIDDEN}", has=[f"{LIST}/Here.json", f"{HIDDEN}/Gone.json",
                                                              f"{HIDDEN}/Half.json"])
def games_with_all_some_and_none_of_their_files(card):
    rom(card, "here", "prom", "srom")
    rom(card, "half", "prom")
    game(card, "Here", "here", ("prom", "srom"))
    game(card, "Half", "half", ("prom", "srom"))
    game(card, "Gone", "gone")


@case(last=f"3 games in the list, 0 hidden in {HIDDEN}", lacks=[HIDDEN])
def names_that_differ_only_in_case(card):
    rom(card, "MSlug", "PROM", "sRom")
    game(card, "A", "mslug", ("prom", "SROM"))
    game(card, "B", "MSLUG/", ("Prom",))
    write(card / LIST / "C.JSON", entry("mSLUG", ["prom"], "upper"))
    (card / HIDDEN).mkdir()                                     # an empty hidden folder is removed


@case(last=f"0 games in the list, 1 hidden in {HIDDEN}", has=[f"{HIDDEN}/Upper.JSON"])
def an_upper_case_JSON_is_a_JSON(card):
    write(card / LIST / "Upper.JSON", entry("gone", ["prom"], "upper"))


@case(last=f"1 games in the list, 1 hidden in {HIDDEN}",
      has=[f"{LIST}/._Gone.json", f"{LIST}/.hidden.json", f"{HIDDEN}/Gone.json", f"{HIDDEN}/._Was.json"])
def dot_files_stay_where_they_are(card):
    rom(card, "here")
    write(card / COMMON / "here" / "._srom", b"\0")             # a companion is not the file
    game(card, "Here", "here")
    game(card, "Gone", "here", ("prom", "srom"))
    write(card / LIST / "._Gone.json", b"\0\5\26\7")
    write(card / LIST / ".hidden.json", entry("gone", ["prom"], "dot"))
    write(card / HIDDEN / "._Was.json", b"\0\5\26\7")


@case(last=f"1 games in the list, 1 hidden in {HIDDEN}, 5 files that are not game entries left as they are",
      has=[f"{LIST}/Broken.json", f"{LIST}/Other.json", f"{LIST}/Big.json", f"{LIST}/No name.json",
           f"{HIDDEN}/Odd.json"])
def files_that_are_not_game_entries_never_move_in_a_Hide(card):
    rom(card, "here")
    game(card, "Here", "here")
    game(card, "Gone", "gone")
    write(card / LIST / "Broken.json", b"{ not json")
    write(card / LIST / "Other.json", b'{"core": {}}')
    good = entry("gone", ["prom"], "big")
    write(card / LIST / "Big.json", good + b" " * ((1 << 20) + 1 - len(good)))
    write(card / LIST / "No name.json", b'{"instance": {"data_path": "gone", "data_slots": [{"id": 1}]}}')
    write(card / HIDDEN / "Odd.json", b"[]")


@case(last=f"1 games in the list, 1 hidden in {HIDDEN}", has=[f"{LIST}/Exactly.json", f"{HIDDEN}/Exactly gone.json"])
def a_JSON_of_exactly_the_size_read_is_read(card):
    rom(card, "here")
    for title, folder in (("Exactly", "here"), ("Exactly gone", "gone")):
        good = entry(folder, ["prom"], "big")
        write(card / LIST / f"{title}.json", good + b" " * ((1 << 20) - len(good)))


@case(last=f"0 games in the list, 0 hidden in {HIDDEN}, 4 files that are not game entries left as they are",
      lacks=[HIDDEN])
def JSON_only_a_lenient_parser_takes_is_not_an_entry(card):
    for i, tail in enumerate((b'"x": NaN', b'"x": 1e999', b'"x": "\\ud800"')):
        write(card / LIST / f"Lenient {i}.json",
              b'{"instance": {"data_path": "gone", "data_slots": [{"filename": "prom"}], ' + tail + b"}}")
    write(card / LIST / "Mark.json", b"\xef\xbb\xbf" + entry("gone", ["prom"], "bom"))


@case(last=f"2 games in the list, 0 hidden in {HIDDEN}", lacks=[HIDDEN])
def a_game_without_slots_has_all_its_files(card):
    game(card, "No slots", "gone", ())
    rom(card, "afile")
    game(card, "No slots either", "", ())


@case(last=f"1 games in the list, 1 hidden in {HIDDEN}, 6 problems", says=[("File.json", "names a file"),
      ("Through.json", "names a file"), ("Up.json", "is not a folder in"), ("Absolute.json", "is not a folder in"),
      ("Backslash.json", "is not a folder in"), ("Up inside.json", "is not a folder in")],
      has=[f"{LIST}/File.json", f"{LIST}/Through.json", f"{LIST}/Up.json", f"{LIST}/Absolute.json",
           f"{LIST}/Backslash.json", f"{LIST}/Up inside.json", f"{LIST}/Here.json", f"{HIDDEN}/Gone.json"])
def a_data_path_that_is_not_a_folder_under_common_stays_and_is_named(card):
    rom(card, "here")
    rom(card, "here/sub")
    write(card / COMMON / "afile", b"x")
    game(card, "File", "afile")
    game(card, "Through", "afile/sub")
    game(card, "Up", "..")
    game(card, "Up inside", "here/../here")
    game(card, "Absolute", "/here")
    game(card, "Backslash", "here\\sub")
    game(card, "Here", "here")
    game(card, "Gone", "gone")


@case(last=f"3 games in the list, 4 hidden in {HIDDEN}",
      has=[f"{LIST}/Nested.json", f"{LIST}/Dots.json", f"{LIST}/In common.json", f"{HIDDEN}/Trailing dot.json",
           f"{HIDDEN}/Star.json", f"{HIDDEN}/Drive.json", f"{HIDDEN}/Empty.json"])
def data_paths_are_followed_name_by_name(card):
    rom(card, "here/sub")
    rom(card, "here")
    write(card / COMMON / "prom", b"rom")
    (card / COMMON / "empty").mkdir()
    game(card, "Nested", "here/sub")
    game(card, "Dots", "./here//sub/")
    game(card, "In common", "")
    game(card, "Trailing dot", "here.")                         # Windows would open "here" for this name
    game(card, "Star", "here*")
    game(card, "Drive", "C:/Windows")
    game(card, "Empty", "empty")


@case(last=f"0 games in the list, 2 hidden in {HIDDEN}", has=[f"{HIDDEN}/Folder for a file.json"])
def a_folder_with_a_files_name_is_not_the_file(card):
    (card / COMMON / "here" / "prom").mkdir(parents=True)
    game(card, "Folder for a file", "here")
    write(card / COMMON / "nfc" / "x", b"x")
    game(card, "Other form", unicodedata.normalize("NFD", "café"))
    rom(card, unicodedata.normalize("NFC", "café"))             # é as one character is another name on the card


@case(last=f"3 games in the list, 0 hidden in {HIDDEN}", lacks=[HIDDEN])
def non_ASCII_names(card):
    for folder, title in (("キング", "ザ・キング"), ("ＦＡＴＡＬ", "Ｆａｔａｌ　Ｆｕｒｙ"), ("ärger", "ÉCOLE")):
        rom(card, folder, "音.bin")
        game(card, title, folder.upper(), ("音.BIN",))


@case(last=f"1 games in the list, 0 hidden in {HIDDEN}, 1 problem", says=[("could not be listed",)],
      has=[HIDDEN, f"{LIST}/Gone.json"])
def a_file_where_the_hidden_folder_goes(card):
    rom(card, "here")
    game(card, "Here", "here")
    game(card, "Gone", "gone")
    write(card / HIDDEN, b"x")
    write(card / LIST / ALT, b"a file with the folder's name")
    write(card / SAVES / ALT, b"a file with the folder's name")


@case(last=f"0 games in the list, 2 hidden in {HIDDEN}, 1 problem", says=[("Problem: ", "Taken.json")],
      has=[f"{LIST}/Taken.json", f"{HIDDEN}/Free.json"])
def a_move_that_fails_is_named_and_the_rest_is_done(card):
    game(card, "Taken", "gone")
    game(card, "Free", "gone")
    (card / HIDDEN / "Taken.json").mkdir(parents=True)          # the rename onto a folder fails
    game(card, "Aaa", "gone", where=HIDDEN, note="hidden")


@case(last=f"1 games in the list, 1 hidden in {HIDDEN}, 2 problems",
      says=[("Problem: ", "Game.json", "a folder has its name"), ("Problem: ", "Alt.json", "a folder has its name")],
      has=[f"{HIDDEN}/Game.json", f"{LIST}/Game.json/", f"{LIST}/{ALT}/Alt.json", f"{LIST}/Here.json"])
def a_folder_with_a_JSONs_name_in_the_list_keeps_the_JSON(card):
    rom(card, "here")
    game(card, "Here", "here")
    game(card, "Game", "here", where=HIDDEN, note="hidden")     # 0.1.2 deleted it as a duplicate
    (card / LIST / "Game.json").mkdir()
    game(card, "Alt", "here", where=f"{LIST}/{ALT}", note="alt")
    (card / LIST / "Alt.json").mkdir()
    game(card, "Gone", "gone", where=HIDDEN, note="hidden")


@case(last=f"2 games in the list, 3 hidden in {HIDDEN}",
      has=[f"{LIST}/Both.json", f"{LIST}/Alt here.json", f"{HIDDEN}/Alt gone.json", f"{HIDDEN}/Hidden alt.json",
           f"{HIDDEN}/Everywhere.json"],
      lacks=[f"{LIST}/{ALT}", f"{HIDDEN}/{ALT}", f"{HIDDEN}/Both.json"])
def the_0_6_1_layout_moves_up(card):
    rom(card, "here")
    game(card, "Both", "here")
    game(card, "both", "here", where=HIDDEN, note="hidden")     # a new zip brought it back: the hidden copy goes
    game(card, "Alt here", "here", where=f"{LIST}/{ALT}", note="alt")
    game(card, "Alt gone", "gone", where=f"{LIST}/{ALT}", note="alt")
    game(card, "Hidden alt", "gone", where=f"{HIDDEN}/{ALT}", note="hidden alt")
    for where in (LIST, HIDDEN, f"{LIST}/{ALT}", f"{HIDDEN}/{ALT}"):
        game(card, "Everywhere", "gone", where=where, note=where)


@case(last=f"0 games in the list, 0 hidden in {HIDDEN}",
      says=[("Memory card left where it is, its name is taken: ", ALT, "Clash.sav"),
            ("Memory card left where it is, its name is taken: ", ALT, "Folder.sav")],
      has=[f"{SAVES}/Free.sav", f"{SAVES}/{ALT}/Clash.sav", f"{SAVES}/clash.SAV", f"{SAVES}/{ALT}/Folder.sav",
           f"{SAVES}/{ALT}/Kept/x.sav"], lacks=[f"{SAVES}/{ALT}/Free.sav"])
def memory_cards_of_0_6_1(card):
    (card / LIST).mkdir(parents=True)
    write(card / SAVES / ALT / "Free.sav", b"free")
    write(card / SAVES / ALT / "Clash.sav", b"alt")
    write(card / SAVES / "clash.SAV", b"top")
    write(card / SAVES / ALT / "Folder.sav", b"alt")
    (card / SAVES / "Folder.sav").mkdir()
    write(card / SAVES / ALT / "Kept" / "x.sav", b"in a folder")


@case(last=f"0 games in the list, 0 hidden in {HIDDEN}", has=[f"{SAVES}/Only.sav"], lacks=[f"{SAVES}/{ALT}"])
def memory_cards_move_up_and_the_folder_goes(card):
    (card / LIST).mkdir(parents=True)
    write(card / SAVES / ALT / "Only.sav", b"card")
    (card / LIST / ALT).mkdir()


@case(show_all=True, last=f"4 JSON files in the list, 0 left in {HIDDEN}", lacks=[HIDDEN],
      has=[f"{LIST}/Gone.json", f"{LIST}/Odd.json", f"{LIST}/Alt.json", f"{LIST}/Both.json"])
def Show_brings_every_hidden_JSON_back(card):
    game(card, "Gone", "gone", where=HIDDEN)
    write(card / HIDDEN / "Odd.json", b"[]")
    game(card, "Alt", "gone", where=f"{HIDDEN}/{ALT}")
    game(card, "Both", "gone", where=HIDDEN, note="hidden")
    game(card, "Both", "gone")


@case(show_all=True, last=f"0 JSON files in the list, 0 left in {HIDDEN}, 1 problem", has=[HIDDEN])
def Show_with_a_file_where_the_hidden_folder_goes(card):
    (card / LIST).mkdir(parents=True)
    write(card / HIDDEN, b"x")


@case(last=f"60 games in the list, 0 hidden in {HIDDEN}", says=[("25 of 60 checked",), ("50 of 60 checked",)])
def progress_is_printed_every_25_games(card):
    rom(card, "here")
    for i in range(60):
        game(card, f"Game {i:02}", "here")


@case(show_all=True, last=f"60 JSON files in the list, 0 left in {HIDDEN}", says=[("50 of 60 checked",)])
def progress_is_printed_in_a_Show(card):
    (card / LIST).mkdir(parents=True)
    for i in range(60):
        game(card, f"Game {i:02}", "here", where=HIDDEN)


@case(last=f"2 games in the list, 1 hidden in {HIDDEN}", has=[f"{LIST}/Big folder.json", f"{HIDDEN}/Missing one.json"])
def a_listing_larger_than_the_first_buffer(card):
    # 2,500 names of 60 characters are over 200 KiB of listing: the plugin's first buffer is 64 KiB
    folder = card / COMMON / "big"
    folder.mkdir(parents=True)
    for i in range(2500):
        (folder / f"{i:04}-{'x' * 55}").touch()
    for n in ("0000-first", "zzzz-last", "mmmm-middle"):
        (folder / n).touch()
    game(card, "Big folder", "big", ("0000-first", "zzzz-last", "mmmm-middle", f"2499-{'x' * 55}"))
    game(card, "Missing one", "big", ("0000-first", f"2500-{'x' * 55}"))
    rom(card, "here")
    game(card, "Here", "here")


def run_case(work, impls, name, build, show_all, last, says, has, lacks):
    """The failures of one case, as text."""
    cards = {i: pathlib.Path(work) / "case" / i for i in impls}
    bad = []
    for c in cards.values():
        shutil.rmtree(c, ignore_errors=True)
        c.mkdir(parents=True)
        build(c)
    lines = {i: harness.run(i, c, show_all)[1] for i, c in cards.items()}     # what each prints, on a card of its own
    for c in cards.values():
        shutil.rmtree(c)
        c.mkdir(parents=True)
        build(c)
    diff = fuzz.one_run(cards, show_all)
    if diff:
        bad.append(diff)
    for i, c in cards.items():
        got = harness.result(lines[i])[0]
        if last is not None and got != last:
            bad.append(f"{i}: last line {got!r}, expected {last!r}")
        for texts in says:
            if not any(all(t in l.replace("\\", "/") for t in texts) for l in lines[i]):
                bad.append(f"{i}: no line with {texts}")
        if not says and any(l.startswith(("Problem", "Memory card")) for l in lines[i]) and "problem" not in (last or ""):
            bad.append(f"{i}: a line nobody expected: {[l for l in lines[i] if l.startswith(('Problem', 'Memory'))][:2]}")
        for p in has:
            if not ((c / p).is_dir() if p.endswith("/") else (c / p).exists()):
                bad.append(f"{i}: {p} is not on the card")
        for p in lacks:
            if (c / p).exists():
                bad.append(f"{i}: {p} is on the card")
    shutil.rmtree(pathlib.Path(work) / "case", ignore_errors=True)
    return bad


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    a = sys.argv[1:]
    impls = a[a.index("--impls") + 1:] if "--impls" in a else list(harness.IMPLS)
    only = a[a.index("--only") + 1] if "--only" in a else ""
    if "--impls" in a:
        del a[a.index("--impls"):]
    harness.need(harness.NATIVE, harness.WASM, harness.SCRIPT, *harness.HOSTS.values())
    failed = 0
    for c in CASES:
        if only not in c[0]:
            continue
        bad = run_case(a[0], impls, *c)
        failed += bool(bad)
        print(f"{'FAIL' if bad else 'PASS'} {c[0]}" + "".join(f"\n       {b}" for b in bad[:6]), flush=True)
    print(f"{len(CASES)} cases on {', '.join(impls)}, {failed} failed")
    sys.exit(1 if failed else 0)
