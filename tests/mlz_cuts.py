# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""The cut sweep: compressing is stopped after the nth change to the card, for every n, as if the host were closed or
the card pulled. After each stop every game must have its originals whole or a verified .mlz (under its name, or as
.part with its journal); a second run must end where an uncut run ends; a third must change nothing. The second run is
stopped at each of its changes too (with --quick: at every third). Also a Keep cut and then Replace, and the reverse.

    python tests/mlz_cuts.py <work folder> [--quick] [--wasm new|old]
"""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import mlzlib as ml
from mlzlib import COMMON, HIDDEN, LIST, SAVES, check, darksoft


def make_card(card):
    """A folder, a zip and a .neo. Returns {name: (files that go in Replace, its JSON or None)}."""
    _, F = ml.oracle()
    ml.put_core(card)
    ml.put_folder(card, "alpha", darksoft(1))
    ml.put_json(card, "Alpha", "alpha")
    ml.put_zip(card, "beta", darksoft(2))
    ml.put_json(card, "Beta é", "beta")
    ml.write(card, f"{LIST}/Gamma.neo", F.neo_bytes(F.from_files(darksoft(3)), 0, "Gamma", {0x400: 1}))
    ml.write(card, f"{SAVES}/Alpha.sav", b"card")
    return {"Alpha": ([f"{COMMON}/alpha/{f}" for f in darksoft(1)], "Alpha.json"),
            "Beta é": ([f"{COMMON}/beta.zip"], "Beta é.json"),
            "Gamma": ([f"{LIST}/Gamma.neo"], None)}


def valid(snap, init, ref, games):
    """Why the card is not safe, or None."""
    for name, (files, js) in games.items():
        out = f"{LIST}/{name}.mlz"
        whole = all(snap.get(f) == init[f] for f in files)
        made = snap.get(out) == ref[out] or (snap.get(out + ".part") == ref[out] and f"{LIST}/{name}.job" in snap)
        if not (whole or made):
            return f"{name}: neither the originals whole nor a verified new file"
        if out in snap and snap[out] != ref[out]:
            return f"{name}: a .mlz that is not the verified one"
        if js and init[f"{LIST}/{js}"] not in (snap.get(f"{LIST}/{js}"), snap.get(f"{HIDDEN}/{js}")):
            return f"{name}: its JSON is nowhere"
    if snap.get(f"{SAVES}/Alpha.sav") != init[f"{SAVES}/Alpha.sav"]:
        return "the memory card changed"
    return None


def sweep(label, work, run, mode, quick, then=None):
    """then: the mode of the runs after the stop, mode itself when None."""
    then = then or mode
    base = ml.fresh(work / f"{label}-base")
    games = make_card(base)
    init = ml.snapshot(base)

    ref = ml.fresh(work / f"{label}-ref", base)
    code, lines, total = run(ref, mode)
    first = ml.snapshot(ref)
    check(code == 0 and ml.totals(lines) == (3, 0, 0) and total, f"{label}: the uncut run ({ml.totals(lines)}, {total} changes)")
    if then != mode:
        run(ref, then)
    want = ml.snapshot(ref)
    check(not [k for k in want if k.endswith((".part", ".job"))], f"{label}: the uncut run leaves no .part or .job")
    code, _, ch = run(ref, then)
    check(code == 0 and ch == 0 and ml.snapshot(ref) == want, f"{label}: a run on the finished card changes nothing")
    # what the .mlz files must be, and what the card must be after a stop
    outs = {f"{LIST}/{n}.mlz": first[f"{LIST}/{n}.mlz"] for n in games}
    bad = nested = 0
    cut, mid = work / f"{label}-cut", work / f"{label}-mid"
    for n in range(1, total + 1):
        d = ml.fresh(cut, base)
        code, lines, _ = run(d, mode, stop_after=n)
        if code != 99:
            bad += not check(False, f"{label}: stop after {n} did not stop (exit {code}) {lines[-3:]}")
            continue
        why = valid(ml.snapshot(d), init, outs, games)
        if why:
            bad += not check(False, f"{label}: stop after {n}: {why}")
            continue
        ml.fresh(mid, d)
        code, lines, c2 = run(d, then)
        got = ml.snapshot(d)
        if code != 0 or got != want:
            differ = sorted(set(got.items()) ^ set(want.items()))[:4]
            bad += not check(False, f"{label}: stop after {n}, then a run: not the uncut result (exit {code}) {differ}")
            continue
        code, _, c3 = run(d, then)
        if code != 0 or c3 != 0 or ml.snapshot(d) != want:
            bad += not check(False, f"{label}: stop after {n}, two runs, a third made {c3} changes")
            continue
        for m in range(1, c2 + 1):
            if quick and m % 3:
                continue
            e = ml.fresh(work / f"{label}-cut2", mid)
            code, _, _ = run(e, then, stop_after=m)
            if code != 99:
                bad += not check(False, f"{label}: stop after {n}, then after {m} of the next run did not stop (exit {code})")
                continue
            why = valid(ml.snapshot(e), init, outs, games)
            code, _, _ = run(e, then)
            code3, _, c4 = run(e, then)
            if why or code or code3 or c4 or ml.snapshot(e) != want:
                bad += not check(False, f"{label}: stop after {n} and {m}: {why or 'the runs after do not end at the uncut result'}")
            nested += 1
    check(bad == 0, f"{label}: {total} stops, each followed by a run that ends at the uncut result and a third that changes "
          f"nothing; {nested} stops of that second run")
    return total, nested


def strays(work, run):
    """The run cut while it writes, and the games then taken off the card by their owner: nothing will write those
    files again, so the next run has to remove what it left."""
    base = ml.fresh(work / "strays-base")
    games = make_card(base)
    total = run(ml.fresh(work / "strays-ref", base), "keep")[2]
    bad = 0
    for n in range(1, total + 1):
        d = ml.fresh(work / "strays-cut", base)
        code, _, _ = run(d, "keep", stop_after=n)
        for files, _ in games.values():
            for f in files:
                (d / f).unlink()
        code2, _, _ = run(d, "keep")
        left = [k for k in ml.snapshot(d) if k.endswith((".part", ".job"))]
        if code != 99 or code2 != 0 or left:
            bad += not check(False, f"strays: stop after {n}, the games removed, a run: left {left} (exits {code}, {code2})")
    check(bad == 0, f"strays: {total} stops, the games then removed; the next run leaves no .part or .job")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    quick = "--quick" in sys.argv
    wasm = sys.argv[sys.argv.index("--wasm") + 1] if "--wasm" in sys.argv else None
    run = ml.run_wasm(wasm) if wasm else ml.run_native
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    plans = [("keep", "keep", None), ("replace", "replace", None), ("keep-then-replace", "keep", "replace")]
    counts = {}
    for label, mode, then in plans:
        if only is None or only == label:
            counts[label] = sweep(label, work, run, mode, quick, then)
    if only is None or only == "strays":
        strays(work, run)
    print("counts: " + "; ".join(f"{k}: {v[0]} stops, {v[1]} nested" for k, v in counts.items()))
    print("mlz cuts: all ok" if not ml.FAILED else f"mlz cuts: {len(ml.FAILED)} FAILED")
    sys.exit(1 if ml.FAILED else 0)
