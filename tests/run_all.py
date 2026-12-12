# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Builds everything and runs every test of the plugin. Exits non-zero if any fails or was left out.

    python tests/run_all.py <work folder> --real-card <card copy> --pupdate <pupdate.exe> <plugins template>
                            [--seeds N] [--without-real-card] [--without-pupdate] [--without-mutants]

The work folder is scratch space on an NTFS disk; nothing is read or written outside it and the repository's target
folders. The real-card and pupdate steps need files that are not in the repository (see tests/README.md): leaving one
out must be said with its --without option, and the run then ends as failed, with the step listed as NOT RUN, so that
a green run always means that everything ran.
"""
import os
import pathlib
import shutil
import subprocess
import sys
import time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import harness  # noqa: E402

CARGO = shutil.which("cargo") or str(pathlib.Path.home() / ".cargo/bin/cargo")
PY = [sys.executable, "-I"]


def step(name, cmd, cwd=None):
    print(f"\n=== {name}\n    {' '.join(str(c) for c in cmd)}", flush=True)
    t0 = time.perf_counter()
    code = subprocess.run([str(c) for c in cmd], cwd=cwd).returncode
    took = time.perf_counter() - t0
    print(f"--- {'ok' if code == 0 else 'FAILED'} in {took:.0f} s: {name}", flush=True)
    return name, "ok" if code == 0 else "FAILED", took


if __name__ == "__main__":
    a = sys.argv[1:]
    if not a or a[0].startswith("-"):
        sys.exit(__doc__)
    work = pathlib.Path(a[0]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    seeds = a[a.index("--seeds") + 1] if "--seeds" in a else "400"
    repo, t = harness.REPO, HERE
    results = [
        step("build: native entry points", [CARGO, "build", "--release", "--example", "sync", "--example", "compress"], repo),
        step("build: plugin.wasm", [CARGO, "build", "--release", "--target", "wasm32-wasip1"], repo),
        step("build: host-new (extism 1.41.0)", [CARGO, "build", "--release", "--locked"], t / "host-new"),
        step("build: host-old (extism 1.13.0, wasi-common 37)", [CARGO, "build", "--release", "--locked"], t / "host-old"),
    ]
    if not harness.SCRIPT.exists():
        results.append(("sd_games.py", f"FAILED: not found at {harness.SCRIPT}; set SD_GAMES", 0))
    if all(r[1] == "ok" for r in results):
        results += [
            step("cargo test", [CARGO, "test", "--release"], repo),
            step("the module imports no call that returns file times", PY + [t / "wasm_imports.py", harness.WASM]),
            step("sd_games.py --selftest", PY + [harness.SCRIPT, "--selftest"]),
            step("fakecard selftest", PY + [t / "fakecard.py", "selftest"]),
            step("named cases", PY + [t / "cases.py", work / "cases"]),
            step("menu", PY + [t / "menu.py", work / "menu"]),
            step(f"fuzz, {seeds} seeds", PY + [t / "fuzz.py", work / "fuzz", "0", seeds]),
            step("cuts after every change", PY + [t / "cut.py", work / "cut"]),
            step("cards dated 1601", PY + [t / "old_times.py", work / "old"]),
            step("cost against the number of games", PY + [t / "timing.py", work / "timing"]),
            step("src/games.rs is cartconv's game list", PY + [t / "gen_games.py"]),
            step("compress: cases against cartconv (native)", PY + [t / "mlz_cases.py", work / "mlz-cases"]),
            step("compress: no room and failed writes (native)", PY + [t / "mlz_room.py", work / "mlz-room"]),
            step("compress: cuts after every change (native)", PY + [t / "mlz_cuts.py", work / "mlz-cuts"]),
            step("compress: menus (both hosts)", PY + [t / "mlz_menu.py", work / "mlz-menu"]),
        ]
        for w in ("new", "old"):
            results += [
                step(f"compress: cases through plugin.wasm (host-{w})", PY + [t / "mlz_cases.py", work / f"mlz-cases-{w}", "--wasm", w]),
                step(f"compress: no room and failed writes (host-{w})", PY + [t / "mlz_room.py", work / f"mlz-room-{w}", "--wasm", w]),
                step(f"compress: cuts (host-{w})", PY + [t / "mlz_cuts.py", work / f"mlz-cuts-{w}", "--quick", "--wasm", w]),
            ]
        results.append(step("compress: a 100 MB game, seconds and memory", PY + [t / "mlz_big.py", work / "mlz-big"]))
        real = ["--real-card" in a and a[a.index("--real-card") + 1]]
        if "--pupdate" in a:
            real += ["--pupdate", a[a.index("--pupdate") + 1], a[a.index("--pupdate") + 2]]
        if real[0]:
            results.append(step("a copy of a real card" + (", and pupdate itself" if len(real) > 1 else ""),
                                PY + [t / "realcard.py", work, *real]))
        if not real[0]:
            results.append(("a copy of a real card", "NOT RUN", 0))
        if len(real) == 1:
            results.append(("pupdate itself", "NOT RUN", 0))
        if "--without-mutants" in a:
            results.append(("mutants", "NOT RUN", 0))
        else:
            results.append(step("mutants", PY + [t / "mutants.py", work / "mutants"]))
            results.append(step("mutants of compressing", PY + [t / "mlz_mutants.py", work / "mlz-mutants"]))
    print("\n=== summary")
    for name, state, took in results:
        print(f"{state:8} {took:6.0f} s  {name}")
    print("NOT COVERED by any step: a FAT32 or exFAT volume (making one needs administrator rights), a card over USB, "
          "Pocket Sync itself (its runtime is host-new's), macOS and Linux hosts.")
    ok = all(r[1] == "ok" for r in results)
    print("ALL RAN AND PASSED" if ok else "NOT GREEN: something failed or was not run")
    sys.exit(0 if ok else 1)
