# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Where the things under test are, and one way to run each of them on a card.

The implementations: "native" (examples/sync.rs), "new" and "old" (plugin.wasm in tests/host-new and tests/host-old)
and "script" (tools/sd_games.py of the NeoMillie repository, found through the environment variable SD_GAMES or in
../neomillie/build/wt-json/tools/). A missing one is an error, never a skip.
"""
import os
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent
EXE = ".exe" if os.name == "nt" else ""
# PLUGIN_NATIVE and PLUGIN_WASM put another build under test, such as 0.1.2's, to see what the tests say of it
NATIVE = pathlib.Path(os.environ.get("PLUGIN_NATIVE", REPO / f"target/release/examples/sync{EXE}"))
WASM = pathlib.Path(os.environ.get("PLUGIN_WASM", REPO / "target/wasm32-wasip1/release/plugin.wasm"))
_HOSTS = pathlib.Path(os.environ.get("PLUGIN_TEST_HOSTS", HERE))    # mutants.py runs copies of the tests with these
HOSTS = {"new": _HOSTS / f"host-new/target/release/host-new{EXE}",
         "old": _HOSTS / f"host-old/target/release/host-old{EXE}"}
SCRIPT = pathlib.Path(os.environ.get("SD_GAMES", REPO.parent / "neomillie/build/wt-json/tools/sd_games.py"))
IMPLS = ("native", "new", "old", "script")
HIDE, SHOW = "Hide games that are not on the card", "Show every game"


def answer(value, name="menu"):
    return '{"Answer":{"name":"%s","value":"%s"}}' % (name, value)


def need(*paths):
    missing = [str(p) for p in paths if not pathlib.Path(p).exists()]
    if missing:
        sys.exit("missing, build it first (see tests/README.md): " + ", ".join(missing))


def run(impl, card, show_all=False, wasm=WASM, native=NATIVE, script=SCRIPT, env=None):
    """Runs one implementation on card. Returns (exit code, output lines, time of the plugin's call in ms or None)."""
    if impl == "native":
        cmd = [str(native), str(card)] + (["--all"] if show_all else [])
    elif impl == "script":
        cmd = [sys.executable, "-I", str(script), str(card)] + (["--all"] if show_all else [])
    else:
        cmd = [str(HOSTS[impl]), str(wasm), str(card), "--send", answer(SHOW if show_all else HIDE)]
    r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
    lines = (r.stdout + r.stderr).splitlines()
    ms = next((int(m.group(1)) for l in lines if (m := re.match(r"## handle_response (\d+) ms", l))), None)
    code = r.returncode
    if impl in HOSTS and (any(l.startswith("!!") or "panicked" in l for l in lines) or '<< "Exit"' not in lines):
        code = code or 3
    if impl in HOSTS and any(l.startswith("Error:") for l in lines):
        code = code or 1                    # the plugin answers Exit after an error; the other two exit with 1
    return code, [l for l in lines if not l.startswith(("<< ", "## "))], ms


def result(lines):
    """What a run said, without the paths: the last line, or 'Error' for a card without the core, and how many
    memory cards it left."""
    if any(l.startswith("Error:") or " not found" in l for l in lines):
        return "Error", 0
    last = next((l for l in reversed(lines) if " in the list, " in l), "no last line")
    last = re.sub(r"( (?:hidden|left) in ).*?(uniplexed-NeoMillie-hidden)", r"\1\2", last)
    return last, sum(l.startswith("Memory card left") for l in lines)
