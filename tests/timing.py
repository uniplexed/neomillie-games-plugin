# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""How the cost of a run grows with the number of games, in WASM under both hosts.

    python tests/timing.py <work folder> [--wasm plugin.wasm] [--sizes 250 300 1000 2000] [--bound-ms N]

For each size it builds a card with that many games (three in five with their five files, the rest without a folder,
and a memory card for one in three), runs Hide once and compares the card with the model, then runs Hide three more
times on the card, now in sync. It records the fastest time of the plugin's handle_response call (without the
module's compilation) and, on Windows, the file system operations the host process made beyond those of a run that
only answers Exit (GetProcessIoCounters, "other" operations: opens, closes, listings, metadata). The count does not
vary from run to run, and each operation is a call to the card, which is what makes a slow card reader slow. It fails
when

  - the operations per game at the largest size are more than 1.3 times those at the smallest: std's read_dir, which
    0.1.2 used, makes the hosts walk a folder again for each piece of it, so its cost grows with the square;
  - a game costs more than 80 operations (0.1.2: 90 to 104 at 250 games, 165 to 170 at 1,000);
  - the time per game at the largest size is more than 2.5 times that at the smallest;
  - the 300-game card takes longer than the bound (default 3,000 ms).
"""
import ctypes
import os
import pathlib
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import fakecard  # noqa: E402
import harness  # noqa: E402
import model  # noqa: E402


def build(card, games):
    shutil.rmtree(card, ignore_errors=True)
    for i in range(games):
        title, folder = f"Game number {i:04} (set {i % 3})", f"game{i:04}"
        files = ["srom", "prom", "crom0", "m1rom", "vroma0"]
        fakecard.write(card / fakecard.LIST / f"{title}.json", fakecard.entry(folder, files, "list"))
        if i % 5 < 3:
            for f in files:
                fakecard.write(card / fakecard.COMMON / folder / f, b"rom")
        if i % 3 == 0:
            fakecard.write(card / fakecard.SAVES / f"{title}.sav", b"card")


class IoCounters(ctypes.Structure):
    _fields_ = [(n, ctypes.c_ulonglong) for n in ("reads", "writes", "others", "read_bytes", "written", "other_bytes")]


def operations(host, wasm, card, value):
    """The "other" I/O operations of one host process that answers value, or None where they cannot be counted."""
    if os.name != "nt":
        return None
    p = subprocess.Popen([str(harness.HOSTS[host]), str(wasm), str(card), "--send", harness.answer(value)],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    p.wait()
    c = IoCounters()
    assert ctypes.windll.kernel32.GetProcessIoCounters(int(p._handle), ctypes.byref(c))
    return c.others


def measure(work, wasm, sizes, say=print):
    """{host: {size: (ms, operations per game or None)}}; raises AssertionError when a run fails or a card differs
    from the model."""
    times = {h: {} for h in harness.HOSTS}
    for host in harness.HOSTS:
        for n in sizes:
            card = pathlib.Path(work) / f"timing-{host}-{n}"
            build(card, n)
            expect = model.load(card)
            counts = model.run(expect, False)
            code, lines, _ = harness.run(host, card, wasm=wasm)
            assert code == 0, (host, n, lines[-3:])
            assert harness.result(lines)[0] == model.last_line(False, counts), (host, n, lines[-1])
            assert fakecard.snapshot(card) == model.snapshot(expect), f"{host} {n}: the card differs from the model"
            runs = [harness.run(host, card, wasm=wasm) for _ in range(3)]
            assert all(r[0] == 0 for r in runs), (host, n)
            ops = operations(host, wasm, card, harness.HIDE)
            ops = None if ops is None else (ops - operations(host, wasm, card, "Exit")) / n
            times[host][n] = (min(r[2] for r in runs), ops)
            progress = sum(" checked" in l for l in runs[0][1])
            say(f"{host:3} {n:5} games: {times[host][n][0]:6} ms, "
                + ("operations not counted" if ops is None else f"{ops:6.1f} operations per game")
                + f", {progress} progress lines", flush=True)
            shutil.rmtree(card, ignore_errors=True)
    return times


def verdict(times, sizes, bound):
    """The failures, as text."""
    bad = []
    lo, hi = min(sizes), max(sizes)
    for host, t in times.items():
        ratio = (t[hi][0] / hi) / (max(t[lo][0], 1) / lo)
        if lo != hi and ratio > 2.5:
            bad.append(f"{host}: {ratio:.1f} times more time per game at {hi} games than at {lo}")
        if 300 in t and t[300][0] > bound:
            bad.append(f"{host}: {t[300][0]} ms for 300 games, over the bound of {bound} ms")
        if t[lo][1] is not None:
            if t[hi][1] > 1.3 * t[lo][1]:
                bad.append(f"{host}: {t[hi][1]:.0f} operations per game at {hi} games, {t[lo][1]:.0f} at {lo}")
            if max(v[1] for v in t.values()) > 80:
                bad.append(f"{host}: more than 80 operations per game")
    return bad


if __name__ == "__main__":
    a = sys.argv[1:]
    wasm = pathlib.Path(a[a.index("--wasm") + 1]).resolve() if "--wasm" in a else harness.WASM
    sizes = [250, 300, 1000, 2000]
    if "--sizes" in a:
        sizes = []
        for x in a[a.index("--sizes") + 1:]:
            if not x.isdigit():
                break
            sizes.append(int(x))
    bound = int(a[a.index("--bound-ms") + 1]) if "--bound-ms" in a else 3000
    harness.need(wasm, *harness.HOSTS.values())
    times = measure(a[0], wasm, sizes)
    bad = verdict(times, sizes, bound)
    for b in bad:
        print(b)
    if not bad:
        print("the cost of a run grows in line with the number of games, and the 300-game card is in its bound")
    sys.exit(1 if bad else 0)
