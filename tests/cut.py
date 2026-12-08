# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Stops a run after each of its changes to the card, then runs again to the end.

    python tests/cut.py <work folder> [--seeds N] [--impls native script]

The cards are one built here, with every kind of duplicate and 0.6.1's _alternatives folders, and the first N fake
cards (default 60). For Hide and for Show, a whole run is counted (each rename,
removal, folder made or removed is one change) and then, for every k up to that count, a fresh copy of the card is run
until its k-th change, where the process ends as if the host had been closed. After each cut:

  - every JSON name that was on the card is still in the list or the hidden folder (or their _alternatives), and each
    copy holds the bytes one of the copies of that name held before;
  - the memory cards are the same files with the same bytes, wherever they are;
  - a second run, not cut, leaves the tree a run never cut leaves.

It drives the native build (examples/sync.rs, NEOMILLIE_STOP_AFTER) and sd_games.py (its os.rename, os.remove,
os.mkdir and os.rmdir wrapped). The plugin in WASM is not cut this way: its file system calls are the hosts'.
"""
import concurrent.futures
import importlib.util
import os
import pathlib
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import fakecard  # noqa: E402
import harness  # noqa: E402
from fakecard import ALT, COMMON, HIDDEN, LIST, SAVES, entry, write  # noqa: E402


def drive_script(script, card, show_all, stop_after):
    """Runs sd_games.py in this process and leaves with code 99 right after its stop_after-th change."""
    sys.dont_write_bytecode = True      # leave no __pycache__ beside the script
    spec = importlib.util.spec_from_file_location("sd_games", script)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    done = [0]

    def counted(real):
        def call(*args):
            real(*args)
            done[0] += 1
            if done[0] >= stop_after:
                sys.stdout.flush()
                os._exit(99)
        return call

    for f in ("rename", "remove", "mkdir", "rmdir"):
        setattr(mod.os, f, counted(getattr(os, f)))
    code = mod.main([str(card)] + (["--all"] if show_all else []))
    print(f"changes {done[0]}")
    sys.exit(code)


def rich(card):
    """A card with every kind of duplicate, each copy with bytes of its own."""
    shutil.rmtree(card, ignore_errors=True)
    lst, hid, sav = card / LIST, card / HIDDEN, card / SAVES
    write(card / COMMON / "have" / "prom", b"rom")
    for i, places in enumerate((("list",), ("hidden",), ("list", "hidden"), ("list-alt",), ("hidden-alt",),
                                ("list", "list-alt"), ("hidden", "hidden-alt"), ("list-alt", "hidden"),
                                ("list", "hidden-alt"), ("list-alt", "hidden-alt"),
                                ("list", "hidden", "list-alt", "hidden-alt"))):
        for have in ("have", "lack"):
            for place in places:
                d = {"list": lst, "hidden": hid, "list-alt": lst / ALT, "hidden-alt": hid / ALT}[place]
                write(d / f"Game {i} {have}.json", entry(have, ["prom"], place))
    write(lst / "Broken.json", b"{ not json")
    write(hid / ALT / "Odd.json", b"[]")
    write(lst / ALT / "._Game 3 have.json", b"\0")
    write(sav / "Game 0 have.sav", b"top 0")
    write(sav / ALT / "Game 0 have.sav", b"alt 0")
    write(sav / ALT / "Game 3 have.sav", b"alt 3")
    write(sav / ALT / "Game 4 lack.sav", b"alt 4")


def jsons(card):
    """{lower name: set of bytes} over the four places a JSON can be."""
    out = {}
    for d in (card / LIST, card / HIDDEN, card / LIST / ALT, card / HIDDEN / ALT):
        if d.is_dir():
            for p in d.iterdir():
                if p.is_file() and p.name.lower().endswith(".json") and not p.name.startswith("."):
                    out.setdefault(p.name.lower(), set()).add(p.read_bytes())
    return out


def saves(card):
    return sorted((p.name.lower(), p.read_bytes()) for p in (card / SAVES).rglob("*") if p.is_file()) \
        if (card / SAVES).is_dir() else []


def run(impl, card, show_all, stop_after=None):
    if impl == "script":
        cmd = [sys.executable, "-I", str(pathlib.Path(__file__).resolve()), "--drive", str(harness.SCRIPT), str(card),
               "show" if show_all else "hide", str(stop_after or 10**9)]
        env = None
    else:
        cmd = [str(harness.NATIVE), str(card)] + (["--all"] if show_all else [])
        env = dict(os.environ, NEOMILLIE_STOP_AFTER=str(stop_after)) if stop_after else None
    r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
    changes = next((int(l.split()[1]) for l in r.stdout.splitlines() if l.startswith("changes ")), None)
    return r.returncode, changes, r.stdout[-300:] + r.stderr[-300:]


def sweep(impl, source, work, show_all, label):
    """(cut points tried, failures as text) for one card and one answer."""
    card = work / "cut"
    shutil.rmtree(card, ignore_errors=True)
    shutil.copytree(source, card)
    before_json, before_saves = jsons(card), saves(card)
    code, total, out = run(impl, card, show_all)
    if code == 1 and "Error:" in out:       # a card without the core: nothing to cut, and nothing may change
        same = fakecard.snapshot(card) == fakecard.snapshot(source)
        return 0, [] if same else [f"{label}: a run that ended with an error changed the card"]
    if code != 0 or total is None:
        return 0, [f"{label}: the whole run failed: {out}"]
    final = fakecard.snapshot(card)
    bad = []
    for k in range(1, total + 1):
        shutil.rmtree(card)
        shutil.copytree(source, card)
        code, _, out = run(impl, card, show_all, k)
        if code != 99:
            bad.append(f"{label} cut {k}/{total}: exit {code}, not cut: {out}")
            continue
        now = jsons(card)
        for n, bodies in before_json.items():
            if n not in now:
                bad.append(f"{label} cut {k}/{total}: {n} is gone")
            elif not now[n] <= bodies:
                bad.append(f"{label} cut {k}/{total}: {n} holds bytes it never had")
        if set(now) - set(before_json):
            bad.append(f"{label} cut {k}/{total}: new JSON names {sorted(set(now) - set(before_json))[:3]}")
        if saves(card) != before_saves:
            bad.append(f"{label} cut {k}/{total}: the memory cards changed")
        code, _, out = run(impl, card, show_all)
        if code != 0 or fakecard.snapshot(card) != final:
            bad.append(f"{label} cut {k}/{total}: the run after the cut does not give the tree of a run never cut")
    return total, bad


def one_card(args):
    """(cuts, failures) for one card: Hide and Show, each implementation."""
    work, seed, impls = args
    work = work / ("rich" if seed is None else f"s{seed}")
    work.mkdir(parents=True, exist_ok=True)
    source = work / "source"
    label = "the card with every duplicate" if seed is None else f"seed {seed}"
    rich(source) if seed is None else fakecard.build(source, seed)
    cuts, bad = 0, []
    for show_all in (False, True):
        for impl in impls:
            n, b = sweep(impl, source, work, show_all, f"{impl}, {label}, {'Show' if show_all else 'Hide'}")
            cuts, bad = cuts + n, bad + b
    shutil.rmtree(work, ignore_errors=True)
    return cuts, bad


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    a = sys.argv[1:]
    if a[:1] == ["--drive"]:
        drive_script(a[1], pathlib.Path(a[2]), a[3] == "show", int(a[4]))
    work = pathlib.Path(a[0])
    seeds = int(a[a.index("--seeds") + 1]) if "--seeds" in a else 60
    impls = a[a.index("--impls") + 1:] if "--impls" in a else ["native", "script"]
    harness.need(harness.NATIVE, harness.SCRIPT)
    work.mkdir(parents=True, exist_ok=True)
    cuts, bad, cards = 0, [], 0
    with concurrent.futures.ProcessPoolExecutor(8) as ex:
        for n, b in ex.map(one_card, [(work, s, impls) for s in [None] + list(range(seeds))]):
            cuts, bad, cards = cuts + n, bad + b, cards + (n > 0)
    for b in bad[:20]:
        print(b)
    print(f"{seeds + 1} cards, {cards} of them changed by a run, {cuts} cuts of {' and '.join(impls)} (Hide and Show), "
          f"{len(bad)} broke a rule")
    sys.exit(1 if bad or not cuts else 0)
