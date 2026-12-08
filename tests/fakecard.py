# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Fake SD cards for the plugin's tests, changes to them, and snapshots to compare two trees.

    python tests/fakecard.py build <root> <seed>      a random card from the seed (root is replaced)
    python tests/fakecard.py snapshot <root>          one line per file: path, size, SHA-256; one per folder
    python tests/fakecard.py selftest

build() aims at the cases where two implementations of the plugin's rules could part: games with all, some or none of
their files, names that differ only in case, .JSON, dot files, JSONs that are not game entries or that one JSON parser
takes and another does not, odd data_path values, non-ASCII names, the same JSON in several places, 0.6.1's
_alternatives folders, memory cards with and without a name clash, folders where a file is expected and the reverse,
and cards without a hidden folder or without the core. change() is one step a user could take between two runs.
"""
import hashlib
import json
import os
import pathlib
import random
import shutil
import sys
import unicodedata

CORE = "uniplexed.NeoMillie"
HIDDEN = "uniplexed-NeoMillie-hidden"
ALT = "_alternatives"
LIST = f"Assets/ng/{CORE}"
COMMON = "Assets/ng/common"
SAVES = f"Saves/ng/{CORE}"

# pieces of names: kana, half-width katakana, full-width, accents in NFC and NFD, the punctuation Windows allows
PIECES = ("mslug", "Metal Slug", "キング", "ｷﾝｸﾞ", "café", unicodedata.normalize("NFD", "café"), "ＦＡＴＡＬ", "Ärger",
          "kof 98", "x.json", "A", "a", "#&'()+,;=@[]", "Set 2", "ÉCOLE", "ß")
ROMS = ("prom", "srom", "m1rom", "crom0", "vroma0", "音.bin", "Prom1")


def name(rng, used):
    """A name not yet in used (compared without case, as on the card)."""
    while True:
        n = "".join(rng.choice(PIECES) for _ in range(rng.randint(1, 2))).strip(" .")
        if n and n.lower() not in used:
            used.add(n.lower())
            return n


def recase(rng, s):
    return rng.choice((s, s, s.upper(), s.lower(), s.swapcase()))


def entry(data_path, files, note):
    """An instance JSON as the core's zip writes it; note tells two copies of one entry apart."""
    slots = [{"id": i + 3, "filename": f} for i, f in enumerate(files)]
    inst = {"magic": "APF_VER_1", "variant_select": {"id": 777, "select": False}, "data_path": data_path,
            "data_slots": slots, "memory_writes": [], "note": note}
    return json.dumps({"instance": inst}, indent=4, ensure_ascii=False).encode("utf-8")


def odd_json(rng, good):
    """Bytes that are not a game entry, or that a lenient JSON parser would take for one."""
    text = good.decode("utf-8")
    return rng.choice((
        b"{ not json", b"", b'{"core": {}}', b"[]", b'"instance"', b'{"instance": []}', b'{"instance": null}',
        b'{"instance": {"data_slots": []}}',                                    # no data_path
        b'{"instance": {"data_path": 5, "data_slots": []}}',
        b'{"instance": {"data_path": "nowhere"}}',                              # no data_slots
        b'{"instance": {"data_path": "nowhere", "data_slots": {"filename": "prom"}}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": "prom"}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": [{"id": 3}]}}',   # a slot without a file name
        b'{"instance": {"data_path": "nowhere", "data_slots": [{"filename": 7}]}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": ["prom"]}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": [{"filename": "prom"}], "x": NaN}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": [{"filename": "prom"}], "x": -Infinity}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": [{"filename": "prom"}], "x": 1e999}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": [{"filename": "prom"}], "x": "\\ud800"}}',
        b'{"instance": {"data_path": "nowhere", "data_slots": [{"filename": "prom"}]}} trailing',
        b"\xef\xbb\xbf" + good,                                                 # a byte order mark
        good[:-1] + b"\xff}",                                                   # not UTF-8
        text.encode("utf-16"),
        good[:len(good) // 2],
        good + b" " * ((1 << 20) + 1 - len(good)),                              # one byte over what the plugin reads
    ))


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def build(root, seed):
    """A random card at root from seed."""
    rng = random.Random(seed)
    root = pathlib.Path(root)
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    kind = rng.random()
    if kind < 0.05:                                     # a card without the core
        how = rng.randrange(5)
        if how == 1:
            (root / "Assets").mkdir()
        elif how == 2:
            (root / "Assets/ng/common/mslug").mkdir(parents=True)
            write(root / HIDDEN / "Game.json", entry("mslug", ["prom"], "hidden"))
        elif how == 3:
            write(root / LIST, b"a file where the list should be")
        elif how == 4:
            write(root / "Assets/ng", b"a file")
        return
    lst, hid, common, saves = root / LIST, root / HIDDEN, root / COMMON, root / SAVES
    lst.mkdir(parents=True)
    if rng.random() < 0.9:
        common.mkdir(parents=True)
    used_titles, used_folders = set(), {"afile"}
    if common.is_dir() and rng.random() < 0.5:
        write(common / "afile", b"x")
    for g in range(rng.choice((0, 1, 3, 5, 8, 12, 30))):
        title = name(rng, used_titles)
        folder = name(rng, used_folders)
        files = rng.sample(ROMS, rng.choice((0, 1, 2, 2, 3, 5)))
        where = rng.choice(("plain",) * 8 + ("nested", "missing", "empty", "file", "through", "dotdot", "dotdot2",
                                             "absolute", "backslash", "none", "dot", "trailing dot", "star", "drive"))
        on_disk = common / folder
        data_path = {"plain": folder, "nested": f"{folder}/sub", "missing": folder, "empty": folder, "file": "afile",
                     "through": "afile/sub", "dotdot": "..", "dotdot2": f"{folder}/../{folder}",
                     "absolute": f"/{folder}", "backslash": f"{folder}\\sub", "none": "", "dot": f"./{folder}//",
                     "trailing dot": f"{folder}.", "star": f"{folder}*", "drive": "C:/Windows"}[where]
        if where in ("nested", "backslash"):
            on_disk = on_disk / "sub"
        if where == "none":
            on_disk = common
        if where in ("plain", "dot") and rng.random() < 0.3:
            data_path = recase(rng, data_path)
        if rng.random() < 0.2 and data_path:
            data_path += "/"
        if where not in ("missing", "file", "through") and common.is_dir():
            on_disk.mkdir(parents=True, exist_ok=True)
            have = rng.choice(("all", "all", "all", "some", "none")) if where != "empty" else "none"
            for i, f in enumerate(files):
                if have == "all" or (have == "some" and i % 2):
                    if rng.random() < 0.06:
                        (on_disk / f).mkdir(exist_ok=True)              # a folder where a file is expected
                    elif not (on_disk / f).exists():
                        write(on_disk / recase(rng, f), b"rom")
            if rng.random() < 0.2 and files and where != "empty":
                write(on_disk / ("._" + files[0]), b"\0\5\26\7")
            if rng.random() < 0.2 and where != "empty" and not (on_disk / "readme.txt").exists():
                write(on_disk / "readme.txt", b"x")
        in_json = [recase(rng, f) for f in files]
        ext = rng.choice((".json",) * 6 + (".JSON", ".Json"))
        places = rng.choice((("list",),) * 6 + (("hidden",),) * 3 + (
            ("list", "hidden"), ("list-alt",), ("hidden-alt",), ("list", "list-alt"), ("hidden", "hidden-alt"),
            ("list-alt", "hidden"), ("list", "hidden-alt"), ("list-alt", "hidden-alt"),
            ("list", "hidden", "list-alt", "hidden-alt")))
        for place in places:
            d = {"list": lst, "hidden": hid, "list-alt": lst / ALT, "hidden-alt": hid / ALT}[place]
            data = entry(data_path, in_json, place)
            if rng.random() < 0.12:
                data = odd_json(rng, data)
            n = recase(rng, title) + rng.choice((ext, ext, ext.upper()))
            r = rng.random()
            if r < 0.03:
                (d / n).mkdir(parents=True, exist_ok=True)              # a folder with a JSON's name
            else:
                write(d / n, data)
            if rng.random() < 0.1:
                write(d / ("._" + n), b"\0\5\26\7")                     # macOS companion
        if rng.random() < 0.4:                                          # memory cards
            sav = recase(rng, title) + ".sav"
            r = rng.random()
            if r < 0.4:
                write(saves / sav, b"top " + title.encode())
            elif r < 0.7:
                write(saves / ALT / sav, b"alt " + title.encode())
            elif r < 0.9:
                write(saves / title / "x.sav", b"in a folder") if r < 0.75 else write(saves / (title + ".sav"), b"top")
                write(saves / ALT / sav, b"alt " + title.encode()) if not (saves / ALT / sav).exists() else None
            else:
                (saves / ALT / sav).mkdir(parents=True, exist_ok=True)
            if rng.random() < 0.1:
                write(saves / ALT / ("._" + sav), b"\0\5\26\7")
    # odd things around the lists
    for d in (lst, hid, lst / ALT, hid / ALT):
        r = rng.random()
        if r < 0.08 and d.is_dir() and not (d / "readme.txt").exists():
            write(d / "readme.txt", b"x")
        elif r < 0.12 and d.is_dir():
            (d / "a folder").mkdir(exist_ok=True)
        elif r < 0.16 and d.is_dir() and not (d / ".DS_Store").exists():
            write(d / ".DS_Store", b"x")
    r = rng.random()
    if r < 0.1 and not hid.exists():
        hid.mkdir()                                     # an empty hidden folder
    elif r < 0.14 and not hid.exists():
        write(hid, b"a file where the hidden folder goes")
    for d in (lst, hid, saves):
        r = rng.random()
        if r < 0.05 and d.is_dir() and not (d / ALT).exists():
            write(d / ALT, b"a file named like the folder")
        elif r < 0.12 and d.is_dir() and not (d / ALT).exists():
            (d / ALT).mkdir()                           # empty
    if rng.random() < 0.03 and not saves.exists():
        write(saves, b"a file where the saves folder goes")


def entries_on(root):
    """(JSON path, data_path, file names) of every JSON on the card that reads as a plain game entry."""
    out = []
    for d in (root / LIST, root / HIDDEN, root / LIST / ALT, root / HIDDEN / ALT):
        if not d.is_dir():
            continue
        for p in sorted(d.iterdir(), key=lambda p: p.name):
            try:
                inst = json.loads(p.read_bytes().decode("utf-8"))["instance"]
                path, files = inst["data_path"], [s["filename"] for s in inst["data_slots"]]
            except (OSError, ValueError, KeyError, TypeError):
                continue
            if isinstance(path, str) and all(isinstance(f, str) for f in files):
                out.append((p, path, files))
    return out


def change(root, rng, step):
    """One thing a user does to the card between two runs; returns what it was."""
    root = pathlib.Path(root)
    lst, hid, common, saves = root / LIST, root / HIDDEN, root / COMMON, root / SAVES
    if not lst.is_dir():
        return "nothing: no core"
    games = entries_on(root)
    plain = [(p, path.strip("/"), files) for p, path, files in games
             if path.strip("/") and not set(path) & set("\\.*:") and not path.startswith("/")]
    op = rng.choice(("add", "add", "remove", "remove folder", "zip", "zip 0.6.1", "0.6.1 layout", "new game"))
    if op == "add" and plain:                           # copy a game's files to the card
        p, path, files = rng.choice(plain)
        folder = common / path
        try:
            folder.mkdir(parents=True, exist_ok=True)
        except OSError:
            return "nothing: the game's folder cannot be made"
        for f in files:
            if not (folder / f).exists():
                write(folder / f, b"rom")
        return f"add the files of {p.name}"
    if op == "remove" and plain:
        p, path, files = rng.choice(plain)
        for f in files[:1]:
            if (common / path / f).is_file():
                (common / path / f).unlink()
                return f"remove {f} of {p.name}"
        return "nothing: no file to remove"
    if op == "remove folder" and common.is_dir():
        folders = sorted(p for p in common.iterdir() if p.is_dir())
        if folders:
            f = rng.choice(folders)
            shutil.rmtree(f)
            return f"remove the folder {f.name}"
        return "nothing: no folder"
    if op in ("zip", "zip 0.6.1"):                      # a core zip unzipped over the card
        names = sorted({p.name for p, _, _ in games}, key=str.lower)
        done = 0
        for i, n in enumerate(names):
            if rng.random() < 0.8:
                p, path, files = next(g for g in games if g[0].name == n)
                d = lst / ALT if op == "zip 0.6.1" and i % 3 == 0 else lst
                if d.is_file() or (d / n).is_dir():
                    continue
                write(d / n, entry(path, files, f"zip at step {step}"))
                done += 1
        return f"{op}: {done} entries written"
    if op == "0.6.1 layout":                            # what 0.6.1 and its script left on a card
        moved = 0
        for top in (lst, hid):
            if not top.is_dir() or (top / ALT).is_file():
                continue
            for p in sorted(top.glob("*.json"), key=lambda p: p.name):
                if p.is_file() and rng.random() < 0.3 and not (top / ALT / p.name).exists():
                    (top / ALT).mkdir(exist_ok=True)
                    p.replace(top / ALT / p.name)
                    moved += 1
        if saves.is_dir() and not (saves / ALT).is_file():
            for p in sorted(saves.glob("*.sav"), key=lambda p: p.name):
                if p.is_file() and rng.random() < 0.5 and not (saves / ALT / p.name).exists():
                    (saves / ALT).mkdir(exist_ok=True)
                    if rng.random() < 0.5:
                        p.replace(saves / ALT / p.name)
                    else:
                        write(saves / ALT / p.name, b"a second card of the same name")
                    moved += 1
        return f"0.6.1 layout: {moved} files in {ALT}"
    title = f"New game {step}"                          # a game the user adds by hand
    folder = f"new{step}"
    if common.is_dir() and rng.random() < 0.6:
        write(common / folder / "prom", b"rom")
    write(lst / f"{title}.json", entry(folder, ["prom"], "by hand"))
    if rng.random() < 0.5:
        write(saves / ALT / f"{title}.sav", b"card") if not (saves.is_file() or (saves / ALT).is_file()) else None
    return f"new game {title}"


def snapshot(root):
    """Sorted lines: relative path, size and SHA-256 of each file; relative path and a slash for each folder."""
    root = pathlib.Path(root)
    out = []
    for dirpath, dirs, files in os.walk(root):
        for f in files:
            p = pathlib.Path(dirpath) / f
            data = p.read_bytes()
            out.append(f"{p.relative_to(root).as_posix()}\t{len(data)}\t{hashlib.sha256(data).hexdigest()}")
        for d in dirs:
            out.append(f"{(pathlib.Path(dirpath) / d).relative_to(root).as_posix()}/")
    return sorted(out)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    if sys.argv[1:2] == ["build"]:
        build(sys.argv[2], int(sys.argv[3]))
    elif sys.argv[1:2] == ["snapshot"]:
        print("\n".join(snapshot(sys.argv[2])))
    elif sys.argv[1:2] == ["selftest"]:
        import tempfile
        with tempfile.TemporaryDirectory() as t:
            a, b = pathlib.Path(t) / "a", pathlib.Path(t) / "b"
            for seed in range(60):
                build(a, seed), build(b, seed)
                assert snapshot(a) == snapshot(b), seed
                for step in range(3):
                    assert change(a, random.Random(f"{seed}-{step}"), step) == \
                        change(b, random.Random(f"{seed}-{step}"), step), seed
                    assert snapshot(a) == snapshot(b), (seed, step)
        print("fakecard selftest ok: 60 seeds build and change the same way twice")
    else:
        sys.exit(__doc__)
