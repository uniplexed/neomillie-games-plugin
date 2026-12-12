# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""A synthetic game of 100 MB, compressed by the native build and by plugin.wasm in both hosts: the seconds and the
peak memory of the process (Windows). Reported; it fails only when a game is not compressed or cartconv cannot read the
result. "mixed" compresses to about a half, "noise" not at all, which is the most memory a game can ask for.

    python tests/mlz_big.py <work folder>
"""
import ctypes
import json
import pathlib
import subprocess
import sys
import time
from ctypes import wintypes

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import harness
import mlzlib as ml
from mlzlib import LIST, check

MB = 1 << 20
SIZES = {"prom": 5 * MB, "srom": MB // 8, "m1rom": MB // 4, "vroma0": 20 * MB, "crom0": 75 * MB - MB // 8 - MB // 4}


class Counters(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in (
        "peak_ws", "ws", "peak_paged", "paged", "peak_nonpaged", "nonpaged", "pagefile", "peak_pagefile")]


def measured(cmd):
    """(output, seconds, peak working set in MB, peak committed memory in MB) of a process."""
    t0 = time.perf_counter()
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    out, _ = p.communicate()
    took = time.perf_counter() - t0
    c = Counters(cb=ctypes.sizeof(Counters))
    get = ctypes.WinDLL("psapi").GetProcessMemoryInfo
    get.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
    assert get(int(p._handle), ctypes.byref(c), c.cb), "GetProcessMemoryInfo"
    return out.splitlines(), took, c.peak_ws // MB, c.peak_pagefile // MB


def data(name, n, kind, seed):
    if kind == "noise" or name == "vroma0":
        return ml.noise(n, seed)
    block = 4096
    return b"".join(ml.noise(block, seed + i) if i % 2 else ml.text(block, i % 97) for i in range(n // block))


if __name__ == "__main__":
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    _, F = ml.oracle()
    rows = []
    for kind in ("mixed", "noise"):
        base = ml.fresh(work / f"big-{kind}")
        ml.put_core(base)
        files = {n: data(n, size, kind, len(n)) for n, size in SIZES.items()}
        ml.put_folder(base, "big", files)
        ml.put_json(base, "Big", "big")
        total = sum(map(len, files.values()))
        for who in ("native", "new", "old"):
            card = ml.fresh(work / "run", base)
            if who == "native":
                cmd = [str(ml.NATIVE), str(card), "keep"]
            else:
                cmd = [str(harness.HOSTS[who]), str(harness.WASM), str(card), "--send", ml.answer("menu", ml.COMPRESS),
                       "--send", ml.answer("compress", ml.ANSWER["keep"])]
            lines, took, peak, commit = measured(cmd)
            out = card / LIST / "Big.mlz"
            if not check(ml.totals(lines) == (1, 0, 0) and out.is_file(), f"{kind} {who}: compressed ({lines[-3:]})"):
                continue
            blob = out.read_bytes()
            parts, _ = F.read_mlz(blob)
            check(parts == F.from_files(files), f"{kind} {who}: cartconv reads it back as the game")
            ms = [int(l.split()[2]) for l in lines if l.startswith("## handle_response ")]
            rows.append((kind, who, total // MB, len(blob) // MB, ms[-1] / 1000 if ms else took, peak, commit))
        if kind == "mixed":
            # what the host takes without compressing anything
            for who in ("new", "old"):
                card = ml.fresh(work / "run", base)
                _, took, peak, commit = measured([str(harness.HOSTS[who]), str(harness.WASM), str(card), "--send", ml.answer("menu", "Exit")])
                rows.append(("idle", who, 0, 0, took, peak, commit))
    print("game   build   in MB  out MB  seconds  peak working set MB  peak committed MB")
    for r in rows:
        print("{:6} {:7} {:5}  {:6}  {:7.1f}  {:19}  {:17}".format(*r))
    print("mlz big: all ok" if not ml.FAILED else f"mlz big: {len(ml.FAILED)} FAILED")
    sys.exit(1 if ml.FAILED else 0)
