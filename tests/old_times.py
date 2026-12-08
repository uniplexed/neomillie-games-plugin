# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Cards whose files and folders were last read in 1601, under both hosts (Windows, NTFS).

    python tests/old_times.py <work folder> [--seeds N] [--wasm plugin.wasm]
    python tests/old_times.py --stamp <root> [--write-too]     only set the times under root

The Pocket leaves the last-access time of what it writes at 0, which Windows reads as 1601, and pupdate's runtime
(wasi-common 37, host-old here) panics when it converts such a time for a plugin that asks for a file's metadata.
SetFileTime takes 0 as "leave it", so the times are set to FILETIME 1, one tick later: still 1601, and it takes the
same path through the runtime. For the first N fake cards (default 40) a sequence of runs is made on a card per host:
Hide, Hide, a change, Hide, Show, Hide. Before every run each entry of the card is stamped again (the access time
only on even seeds, the write time too on odd ones) and read back, and the run fails unless every entry reads as
before 1970; after it the card must be the model's and the host must not have panicked.
"""
import ctypes
import os
import pathlib
import random
import shutil
import sys
from ctypes import wintypes as w

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import fakecard  # noqa: E402
import fuzz  # noqa: E402
import harness  # noqa: E402

EPOCH_1970 = 116444736000000000


def stamp(root, write_too=False):
    """Sets the times of everything under root, and of root; returns (entries that now read before 1970, entries)."""
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileW.restype = w.HANDLE
    old = total = 0
    paths = [str(root)]
    for dirpath, dirs, files in os.walk(root):
        paths += [os.path.join(dirpath, n) for n in dirs + files]
    for p in paths:
        h = k.CreateFileW(p, 0x180, 7, None, 3, 0x02000000, None)   # read and write attributes; folders too
        one = w.FILETIME(1, 0)
        k.SetFileTime(h, None, ctypes.byref(one), ctypes.byref(one) if write_too else None)
        a = w.FILETIME()
        k.GetFileTime(h, None, ctypes.byref(a), None)
        k.CloseHandle(h)
        total += 1
        old += ((a.dwHighDateTime << 32) | a.dwLowDateTime) < EPOCH_1970
    return old, total


def sequence(work, seed, wasm):
    """The failures of one seed, as text, and the runs made."""
    cards = {h: pathlib.Path(work) / f"old{seed}" / h for h in harness.HOSTS}
    for c in cards.values():
        fakecard.build(c, seed)
    bad, runs = [], 0
    for step, show_all in enumerate((False, False, None, False, True, False)):
        if show_all is None:
            for c in cards.values():
                fakecard.change(c, random.Random(f"old-{seed}"), step)
            continue
        for c in cards.values():
            old, total = stamp(c, write_too=seed % 2 == 1)
            if old != total:
                bad.append(f"seed {seed} step {step}: only {old} of {total} entries read as before 1970")
        diff = fuzz.one_run(cards, show_all, {"wasm": wasm})
        runs += len(cards)
        if diff:
            bad.append(f"seed {seed} step {step}: {diff}")
            break
    shutil.rmtree(pathlib.Path(work) / f"old{seed}", ignore_errors=True)
    return bad, runs


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    a = sys.argv[1:]
    if a[:1] == ["--stamp"]:
        print("%d of %d entries before 1970" % stamp(a[1], "--write-too" in a))
        sys.exit(0)
    if os.name != "nt":
        sys.exit("old_times.py needs Windows: it sets the times through SetFileTime")
    wasm = pathlib.Path(a[a.index("--wasm") + 1]).resolve() if "--wasm" in a else harness.WASM
    seeds = int(a[a.index("--seeds") + 1]) if "--seeds" in a else 40
    harness.need(wasm, *harness.HOSTS.values())
    bad, runs = [], 0
    for seed in range(seeds):
        b, n = sequence(a[0], seed, wasm)
        bad, runs = bad + b, runs + n
    for b in bad[:20]:
        print(b)
    print(f"{seeds} cards dated 1601, {runs} runs under {' and '.join(harness.HOSTS)}, {len(bad)} failures")
    sys.exit(1 if bad or not runs else 0)
