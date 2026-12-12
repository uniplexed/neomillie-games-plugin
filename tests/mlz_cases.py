# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

""""Compress games to .mlz" on small cards: every source kind against cartconv, Keep, Replace, and what is left alone.

    python tests/mlz_cases.py <work folder> [--wasm new|old]
"""
import json
import pathlib
import struct
import sys
import zipfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import mlzlib as ml
from mlzlib import COMMON, HIDDEN, LIST, SAVES, check, darksoft

# case name: (the new file's name, the source below the card's root, builder)
KOF = "King of Fighters '99, The - Millennium Battle"


def neo(F, card, name, parts, ngh=0, title="", settings=None):
    ml.write(card, f"{LIST}/{name}.neo", F.neo_bytes(parts, ngh, title, settings))


def sources(card):
    """One game of every kind. Returns {name of the new file: (source rel, the files that go in Replace)}."""
    _, F = ml.oracle()
    out = {}

    def folder(name, set_name, files, json_title=None):
        ml.put_folder(card, set_name, files)
        if json_title:
            ml.put_json(card, json_title, set_name)
        out[name] = (f"{COMMON}/{set_name}", [f"{COMMON}/{set_name}/{f}" for f in files])

    folder(KOF, "kof99", darksoft(1), KOF)                                  # settings from the game list
    folder("homebrew", "homebrew", darksoft(2))                             # no JSON, not in the list
    p9 = ml.with_ngh(0x251, 9437184)                                        # settings from the NGH table
    folder("Ninety", "unknownset", {"prom": p9[:0x800000], "prom1": p9[0x800000:], "srom": ml.noise(100, 1),
                                    "crom0": ml.text(4096, 1)}, "Ninety")
    folder("Pokémon Quest ñ", "accented", darksoft(4), "Pokémon Quest ñ")
    folder("Art of Fighting", "aof", darksoft(9, prom1=ml.noise(512, 9)))   # default name of a known set, no JSON
    # every region that could be a stream is noise, and V is empty
    folder("Noise", "noise", {"prom": ml.noise(4000, 5), "crom0": ml.noise(8000, 6)}, "Noise")
    for name, set_name, method, inner, title in (("Zipped Game", "zipped", zipfile.ZIP_DEFLATED, "zipped/", "Zipped Game"),
                                                 ("stored", "stored", zipfile.ZIP_STORED, "", None)):
        ml.put_zip(card, set_name, darksoft(7 if title else 8), method, inner)
        if title:
            ml.put_json(card, title, set_name)
        out[name] = (f"{COMMON}/{set_name}.zip", [f"{COMMON}/{set_name}.zip"])
    parts = F.from_files(darksoft(10))
    neo(F, card, "Own", parts, 0x1234, "its own title é", {0x400: 3})
    out["Own"] = (f"{LIST}/Own.neo", [f"{LIST}/Own.neo"])
    v2 = dict(parts, V2=ml.text(600, 3) + ml.noise(424, 3))
    neo(F, card, "Two voices", v2, 0x9999, "")
    out["Two voices"] = (f"{LIST}/Two voices.neo", [f"{LIST}/Two voices.neo"])
    ml.put_core(card)
    ml.write(card, f"{SAVES}/{KOF}.sav", b"a memory card")
    return out


def cartconv_files(card, into, games):
    """What cartconv writes for each game, by the new file's name."""
    cc, _ = ml.oracle()
    made = {}
    for name, (src, _) in games.items():
        r = cc.convert(pathlib.Path(card) / src, into, name, "mlz")
        made[name] = r.path.read_bytes()
    return made


def against_cartconv(work, run):
    base = ml.fresh(work / "sources")
    games = sources(base / "card")
    ref = cartconv_files(base / "card", base / "oracle", games)
    init = ml.snapshot(base / "card")

    keep = ml.fresh(work / "keep", base / "card")
    code, lines, _ = run(keep, "keep")
    check(code == 0 and ml.totals(lines) == (len(games), 0, 0), f"keep: {len(games)} games compressed ({ml.totals(lines)}, exit {code})")
    snap = ml.snapshot(keep)
    check({k: v for k, v in snap.items() if k in init} == init, "keep: every file that was there is as it was, the JSONs in the list")
    new = sorted(k for k in snap if k not in init)
    check(new == sorted(f"{LIST}/{n}.mlz" for n in games), f"keep: only the .mlz files are new ({new})")
    ours = {}
    for name in games:
        p = keep / LIST / f"{name}.mlz"
        if not check(p.is_file(), f"{name}: {name}.mlz is in the list"):
            continue
        ours[name] = p.read_bytes()
        why = ml.compare(ours[name], ref[name])
        check(why is None, f"{name}: as cartconv writes it{'' if why is None else ': ' + why}")
    check(any(l.startswith("  done: ") for l in lines) and any(l == f"{KOF}: 1 MB to compress" for l in lines),
          "keep: a line when a game starts and one when it is done")
    code, lines, ch = run(keep, "keep")
    check(code == 0 and ml.totals(lines) == (0, len(games), 0) and ch == 0 and ml.snapshot(keep) == snap,
          f"keep again: every game is already there, nothing changes ({ml.totals(lines)}, {ch} changes)")

    def replaced(card, label):
        s = ml.snapshot(card)
        gone = [f for _, files in games.values() for f in files]
        check(not [f for f in gone if f in s], f"{label}: the originals are gone")
        folders = {src for src, _ in games.values() if src.startswith(COMMON) and not src.endswith(".zip")}
        check(not [f for f in folders if f + "/" in s], f"{label}: their folders, now empty, are gone")
        for name, (src, _) in games.items():
            if f"{LIST}/{name}.json" in init:
                check(f"{LIST}/{name}.json" not in s and s.get(f"{HIDDEN}/{name}.json") == init[f"{LIST}/{name}.json"],
                      f"{label}: {name}.json moved to the hidden folder")
        check(all(s.get(f"{LIST}/{n}.mlz") and (card / LIST / f"{n}.mlz").read_bytes() == ours.get(n) for n in games),
              f"{label}: the .mlz files are in the list")
        check(s.get(f"{SAVES}/{KOF}.sav") == init[f"{SAVES}/{KOF}.sav"] and not [k for k in s if k.startswith(SAVES) and k not in init],
              f"{label}: the memory card is as it was, under the same name")
        check(not [k for k in s if k.endswith((".part", ".job"))], f"{label}: no .part or .job left")

    both = ml.fresh(work / "replace", base / "card")
    code, lines, _ = run(both, "replace")
    check(code == 0 and ml.totals(lines) == (len(games), 0, 0), f"replace: {len(games)} games compressed ({ml.totals(lines)})")
    replaced(both, "replace")
    before = ml.snapshot(both)
    code, lines, ch = run(both, "replace")
    check(code == 0 and ch == 0 and ml.snapshot(both) == before, "replace again: nothing left to do")

    code, lines, _ = run(keep, "replace")
    check(code == 0 and ml.totals(lines) == (len(games), 0, 0) and not any(l.endswith("to compress") and False for l in lines),
          f"keep, then replace: the .mlz files are checked and the originals go ({ml.totals(lines)})")
    replaced(keep, "keep then replace")


def left_alone(work, run):
    """What cannot or must not be done."""
    _, F = ml.oracle()
    card = ml.fresh(work / "left")
    ml.put_core(card)
    ml.put_folder(card, "nocrom", {"prom": b"p" * 100, "srom": b"s" * 100})
    ml.put_folder(card, "notagame", {"readme.txt": b"x"})
    ml.put_folder(card, "empty", {"prom": b"", "crom0": b""})
    ml.put_zip(card, "neogeo", {"sp-s2.sp1": b"bios" * 100, "000-lo.lo": b"bios" * 50})
    ml.put_zip(card, "nozip", {"prom": b"p" * 100})
    ml.write(card, f"{COMMON}/broken.zip", b"not a zip at all")
    ml.write(card, f"{COMMON}/uni-bios.rom", b"bios" * 100)
    ml.write(card, f"{LIST}/bad.neo", b"NEO\x01" + bytes(100))
    # a zip whose entry does not match its CRC: nothing of it may be trusted
    ml.put_zip(card, "rotten", {"prom": b"p" * 4000, "crom0": b"c" * 4000}, zipfile.ZIP_STORED)
    z = bytearray((card / COMMON / "rotten.zip").read_bytes())
    z[z.index(b"c" * 100) + 50] ^= 1
    (card / COMMON / "rotten.zip").write_bytes(z)
    # two sources for one name
    ml.put_folder(card, "first", darksoft(20))
    ml.put_folder(card, "second", darksoft(21))
    ml.put_json(card, "Twin", "first")
    ml.write(card, f"{LIST}/Twin.neo", F.neo_bytes(F.from_files(darksoft(22))))
    # two JSONs name one folder
    ml.put_folder(card, "shared", darksoft(23))
    ml.put_json(card, "Shared A", "shared")
    ml.put_json(card, "Shared B", "shared")
    # an .mlz that is there already and is another game's
    ml.put_folder(card, "stale", darksoft(24))
    ml.put_json(card, "Stale", "stale")
    ml.write(card, f"{LIST}/Stale.mlz", F.mlz_bytes(F.from_files(darksoft(25, crom0=darksoft(24)["crom0"])), 0, "Stale", {}))
    init = ml.snapshot(card)

    code, lines, _ = run(card, "replace")
    s = ml.snapshot(card)
    said = "\n".join(lines)
    check(code == 0 and ml.totals(lines) == (3, 0, 2), f"left alone: Shared A, Twin and second compressed, two problems ({ml.totals(lines)})")
    for need in ("nocrom (no crom0)", "empty (no game files)", "nozip.zip (no crom0)", "broken.zip (not a zip it can read",
                 "bad.neo (not a .neo)", "same name as", "Stale.mlz is there but is not this game", "CRC-32"):
        check(need in said, f"left alone: a line says {need!r}")
    check("neogeo" not in said and "uni-bios" not in said and "notagame" not in said, "left alone: BIOS files and other folders are not mentioned")
    untouched = [k for k in init if k.startswith(COMMON) and not k.startswith((f"{COMMON}/first", f"{COMMON}/second"))]
    check(all(s.get(k) == init[k] for k in untouched), "left alone: every file that was not compressed is as it was")
    check(f"{LIST}/Twin.neo" in s and f"{LIST}/Twin.mlz" in s and f"{COMMON}/first/prom" not in s, "left alone: the second source of a name stays")
    check(s.get(f"{LIST}/Stale.mlz") == init[f"{LIST}/Stale.mlz"] and f"{LIST}/Stale.json" in s, "left alone: the other .mlz and its JSON stay")
    check(f"{LIST}/Shared A.mlz" in s and f"{LIST}/Shared A.json" in s and f"{LIST}/Shared B.json" in s,
          "left alone: a folder two JSONs name keeps its files and both JSONs")
    check(f"{LIST}/rotten.mlz" not in s and not [k for k in s if k.endswith((".part", ".job"))], "left alone: nothing is left of the rotten zip")


def never_lost(work, run):
    """Replace deletes originals: each case here is one where it must not, or must not take the name."""
    _, F = ml.oracle()
    other = lambda files, title: F.mlz_bytes(F.from_files(files), 0, title, {})   # the game's regions, no settings

    # an .mlz that is there with the right regions and the wrong settings, beside each kind of source
    card = ml.fresh(work / "wrong-settings")
    ml.put_core(card)
    ml.put_folder(card, "kof99", darksoft(1))
    ml.put_json(card, KOF, "kof99")
    ml.write(card, f"{LIST}/{KOF}.mlz", other(darksoft(1), KOF))
    ml.put_zip(card, "mslug3", darksoft(2))
    ml.put_json(card, "Zipped", "mslug3")
    ml.write(card, f"{LIST}/Zipped.mlz", other(darksoft(2), "Zipped"))
    neo(F, card, "garou", F.from_files(darksoft(3)))                         # a .neo without the block
    ml.write(card, f"{LIST}/garou.mlz", other(darksoft(3), "garou"))
    init = ml.snapshot(card)
    code, lines, ch = run(card, "replace")
    check(code == 0 and ml.totals(lines) == (0, 0, 3), f"wrong settings: three problems ({ml.totals(lines)})")
    check(ml.snapshot(card) == init and ch == 0, "wrong settings: every source, JSON and .mlz is as it was")

    # a .neo keeps its file's name, known set or not: its memory card is named after it
    card = ml.fresh(work / "neo-name")
    ml.put_core(card)
    neo(F, card, "kof99", F.from_files(darksoft(4)))
    ml.write(card, f"{SAVES}/kof99.sav", b"a memory card")
    code, lines, _ = run(card, "replace")
    s = ml.snapshot(card)
    check(code == 0 and f"{LIST}/kof99.mlz" in s and f"{LIST}/{KOF}.mlz" not in s and f"{LIST}/kof99.neo" not in s,
          f"neo: kof99.neo becomes kof99.mlz ({sorted(k for k in s if k.endswith('.mlz'))})")

    # a zip entry that does not match its CRC-32, in a region copied raw (S)
    card = ml.fresh(work / "rotten-raw")
    ml.put_core(card)
    files = darksoft(5)
    ml.put_zip(card, "rotraw", files, zipfile.ZIP_STORED)
    z = bytearray((card / COMMON / "rotraw.zip").read_bytes())
    z[z.index(files["srom"]) + 50] ^= 1
    (card / COMMON / "rotraw.zip").write_bytes(z)
    init = ml.snapshot(card)
    code, lines, _ = run(card, "replace")
    check(code == 0 and ml.totals(lines) == (0, 0, 1) and any("CRC-32" in l for l in lines),
          f"rotten raw region: a problem that names the CRC-32 ({ml.totals(lines)})")
    check(ml.snapshot(card) == init, "rotten raw region: the zip stays and nothing is left")

    # a zip that holds more than the game, and a folder that lacks files its JSON loads
    card = ml.fresh(work / "kept")
    ml.put_core(card)
    ml.put_zip(card, "extra", dict(darksoft(6), **{"readme.txt": b"notes"}))
    ml.put_json(card, "Extra", "extra")
    ml.put_folder(card, "half", {"prom": ml.text(5000, 7), "crom0": ml.noise(3000, 7)})
    ml.write(card, f"{LIST}/Half.json", json.dumps({"instance": {"data_path": "half", "data_slots": [
        {"id": i, "filename": n} for i, n in enumerate(("prom", "srom", "m1rom", "vroma0", "crom0"))]}}))
    ml.put_zip(card, "halfzip", {"prom": ml.text(5000, 8), "crom0": ml.noise(3000, 8)})
    ml.write(card, f"{LIST}/Halfzip.json", (card / LIST / "Half.json").read_bytes().replace(b'"half"', b'"halfzip"'))
    init = ml.snapshot(card)
    for label, mode, expect in (("kept", "replace", (3, 0, 0)), ("kept again", "replace", (0, 3, 0))):
        code, lines, _ = run(card, mode)
        s = ml.snapshot(card)
        check(code == 0 and ml.totals(lines) == expect, f"{label}: {ml.totals(lines)}")
        check(all(s.get(k) == v for k, v in init.items()), f"{label}: the zips, the folder and the JSONs are as they were")
        check(all(f"{LIST}/{n}.mlz" in s for n in ("Extra", "Half", "Halfzip")), f"{label}: each has its .mlz")
        for need in ("readme.txt", "Half.json loads srom", "Halfzip.json loads srom", "the originals and the JSON stay"):
            check(any(need in l for l in lines), f"{label}: a line says {need!r}")


def settings_in_the_header(work, run):
    """The settings of a set in the game list, read from the file itself."""
    card = ml.fresh(work / "settings")
    ml.put_core(card)
    ml.put_folder(card, "kof99", darksoft(1))
    run(card, "keep")
    head = (card / LIST / f"{KOF}.mlz").read_bytes()
    check(struct.unpack_from("<6I", head, 544) == (0x400, 1, 0x408, 1, 0xFFFFFFFF, 0), "settings: kof99's two registers are in the block")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    if "--wasm" in sys.argv:
        run = ml.run_wasm(sys.argv[sys.argv.index("--wasm") + 1])
    else:
        run = ml.run_native
    against_cartconv(work, run)
    left_alone(work, run)
    settings_in_the_header(work, run)
    never_lost(work, run)
    print("mlz cases: all ok" if not ml.FAILED else f"mlz cases: {len(ml.FAILED)} FAILED")
    sys.exit(1 if ml.FAILED else 0)
