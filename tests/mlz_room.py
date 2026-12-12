# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""A card with no room, a write that fails halfway, a byte stored wrong, a file the file system cannot take: Keep and
Replace skip or report the game, go on with the next, and leave the card as it was for that game.

    python tests/mlz_room.py <work folder> [--wasm new|old]
"""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import mlzlib as ml
from mlzlib import COMMON, LIST, check, darksoft

RESERVE = 256 << 20


def card_with(work, sets):
    """A card with a Darksoft folder and a JSON for each of {name: files}."""
    card = ml.fresh(work)
    ml.put_core(card)
    for name, files in sets.items():
        ml.put_folder(card, name.lower(), files)
        ml.put_json(card, name, name.lower())
    return card


def claim(files):
    """What the new file claims besides the reserve: the header and every region raw, padded."""
    p = len(files["prom"]) + len(files.get("prom1", b""))
    return 4096 + sum(n + (-n % 512) for n in (p, len(files["srom"]), len(files["m1rom"]), len(files["vroma0"]), len(files["crom0"])))


def used(card):
    return sum(p.stat().st_size for p in card.rglob("*") if p.is_file())


def main(work, run):
    one = {"Solo": darksoft(1)}
    for mode in ("keep", "replace"):
        card = card_with(work / f"full-{mode}", one)
        init = ml.snapshot(card)
        limit = used(card) + claim(one["Solo"]) + RESERVE - 1
        code, lines, _ = run(card, mode, card_bytes=limit)
        check(code == 0 and ml.totals(lines) == (0, 1, 0) and any("skipped: not enough free space" in l for l in lines),
              f"full card, {mode}: the game is skipped ({ml.totals(lines)})")
        check(mode != "replace" or any("nothing was deleted" in l for l in lines), f"full card, {mode}: the line says so")
        check(ml.snapshot(card) == init, f"full card, {mode}: the card is as it was, no .part left")
        code, lines, _ = run(card, mode, card_bytes=limit + 1)
        check(code == 0 and ml.totals(lines) == (1, 0, 0), f"full card, {mode}: one byte more and it is compressed")

        # one game does not fit, the next does: the run goes on
        two = {"A big one": darksoft(2, crom0=ml.noise(400000, 2)), "B small one": darksoft(3)}
        card = card_with(work / f"goes-on-{mode}", two)
        init = ml.snapshot(card)
        code, lines, _ = run(card, mode, card_bytes=used(card) + claim(two["A big one"]) + RESERVE - 1)
        s = ml.snapshot(card)
        check(code == 0 and ml.totals(lines) == (1, 1, 0) and f"{LIST}/B small one.mlz" in s and f"{LIST}/A big one.mlz" not in s
              and all(s.get(k) == v for k, v in init.items() if k.startswith(f"{COMMON}/a big one") or k.endswith("A big one.json")),
              f"no room for the first, {mode}: it is skipped whole, the second is compressed ({ml.totals(lines)})")

        for label, opts, totals, said in (
                ("a write fails halfway", {"fail_after": 9000}, (0, 1, 0), "skipped: not enough free space"),
                ("a byte stored wrong", {"corrupt": 4200}, (0, 0, 1), "read back differently"),
                ("a header byte stored wrong", {"corrupt": 5}, (0, 0, 1), "read back differently"),
                # flipped after the read back: only comparing with the game's files can see these
                ("a stream that rots", {"rot": 4200}, (0, 0, 1), "does not read back as the game"),
                ("a raw region that rots", {"rot": 4096 + 2000}, (0, 0, 1), "does not read back as the game"),
                ("a setting that rots", {"rot": 548}, (0, 0, 1), "does not read back as the game"),
                ("a file over what the file system takes", {"max_file": 100 << 20}, (0, 1, 0), "does not fit")):
            sets = {"Solo": darksoft(1)} if "setting" not in label else {"Kof99": darksoft(1)}
            card = card_with(work / f"fault-{mode}", sets)
            init = ml.snapshot(card)
            code, lines, _ = run(card, mode, **opts)
            got = ml.totals(lines)
            check(code == 0 and got == totals and any(said in l for l in lines), f"{label}, {mode}: {got}, a line says {said!r}")
            check(ml.snapshot(card) == init, f"{label}, {mode}: the card is as it was")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    main(work, ml.run_wasm(sys.argv[sys.argv.index("--wasm") + 1]) if "--wasm" in sys.argv else ml.run_native)
    print("mlz room: all ok" if not ml.FAILED else f"mlz room: {len(ml.FAILED)} FAILED")
    sys.exit(1 if ml.FAILED else 0)
