# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Differential fuzz: the model, the plugin (native, and in WASM under both hosts) and sd_games.py on random cards.

    python tests/fuzz.py <work folder> <first seed> <count> [--steps N] [-j N] [--impls native new old script] [-v]
                         [--trees-only]

Each seed builds the same card once per implementation (tests/fakecard.py) and takes N steps (default 6). A step may
change the cards the way a user would (files added or removed, a core zip unzipped, 0.6.1's layout) and then runs Hide
or Show. Before each run the model reads the card and says what it must become; after it, every implementation's card
must be that tree (paths, sizes, hashes) and its last line and count of memory cards left must be the model's. Prints
the seeds that differ, with the first difference, and a total; exits non-zero on any difference. --trees-only leaves
the lines out of the comparison, for an older version that worded them differently.
"""
import concurrent.futures
import pathlib
import random
import shutil
import sys
import time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import fakecard  # noqa: E402
import harness  # noqa: E402
import model  # noqa: E402


TREES_ONLY = False


def one_run(cards, show_all, kw=None):
    """Runs every implementation in cards ({impl: card}) and compares each with the model. Returns the first
    difference as text, or None."""
    first = next(iter(cards.values()))
    expect = model.load(first)
    counts = model.run(expect, show_all)
    want_tree = model.snapshot(expect)
    want = ("Error", 0) if counts is None else (model.last_line(show_all, counts), counts["left cards"])
    for impl, card in cards.items():
        code, lines, _ = harness.run(impl, card, show_all, **(kw or {}))
        got = harness.result(lines)
        if code not in (0, 1) or (code == 1) != (want[0] == "Error"):
            return f"{impl}: exit {code}: {lines[-3:]}"
        if got != want and not TREES_ONLY:
            return f"{impl}: said {got}, the model {want}"
        tree = fakecard.snapshot(card)
        if tree != want_tree:
            diff = sorted(set(tree) ^ set(want_tree))
            return f"{impl}: {len(diff)} lines of the tree differ from the model, first {diff[0][:120]!r}"
    return None


def one(args):
    global TREES_ONLY
    work, seed, steps, impls, keep, TREES_ONLY = args
    base = pathlib.Path(work) / f"s{seed}"
    cards = {i: base / i for i in impls}
    runs = 0
    try:
        for c in cards.values():
            fakecard.build(c, seed)
        rng = random.Random(seed * 7919 + 1)
        for step in range(steps):
            what = ""
            if step and rng.random() < 0.7:
                for c in cards.values():
                    what = fakecard.change(c, random.Random(f"{seed}-{step}"), step)
            show_all = rng.random() < 0.3
            bad = one_run(cards, show_all)
            runs += 1
            if bad:
                return seed, f"step {step} ({what or 'no change'}, then {'Show' if show_all else 'Hide'}): {bad}", runs
        return seed, None, runs
    finally:
        if not keep:
            shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    a = sys.argv[1:]

    def opt(flag, default, many=False):
        if flag not in a:
            return default
        i = a.index(flag)
        j = i + 1
        while many and j + 1 < len(a) and not a[j + 1].startswith("-"):
            j += 1
        v = a[i + 1:j + 1]
        del a[i:j + 1]
        return v if many else v[0]

    jobs, steps = int(opt("-j", 12)), int(opt("--steps", 6))
    impls = opt("--impls", list(harness.IMPLS), many=True)
    keep, trees_only = "-v" in a, "--trees-only" in a
    a = [x for x in a if x not in ("-v", "--trees-only")]
    work, first, count = a[0], int(a[1]), int(a[2])
    harness.need(harness.NATIVE, harness.WASM, harness.SCRIPT, *harness.HOSTS.values())
    pathlib.Path(work).mkdir(parents=True, exist_ok=True)
    t0, bad, runs = time.perf_counter(), [], 0
    with concurrent.futures.ProcessPoolExecutor(jobs) as ex:
        for seed, err, n in ex.map(one, [(work, s, steps, impls, keep, trees_only) for s in range(first, first + count)], chunksize=2):
            runs += n
            if err:
                bad.append(seed)
                print(f"seed {seed}: {err}", flush=True)
    print(f"{count} seeds, {runs} runs of each of {', '.join(impls)} compared with the model, {len(bad)} seeds differ, "
          f"{time.perf_counter() - t0:.0f} s")
    sys.exit(1 if bad or not runs else 0)
