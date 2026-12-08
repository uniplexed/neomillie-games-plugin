# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""A copy of a real card's folders: Hide, Show, Hide by every implementation, and by pupdate itself.

    python tests/realcard.py <work folder> <card copy> [--pupdate pupdate.exe <folder with plugins/ and settings>]

<card copy> is a folder with the Assets, Saves and hidden folders of a real card (the JSONs whole, the other files
may be empty). It is copied once per implementation, never changed. Before each run every entry's access time is set
to 1601 (tests/old_times.py), as the Pocket leaves it, and after it the card must be the model's.

With --pupdate, the same three runs are made by a copy of pupdate.exe kept for tests, driven through its console
(tests/drive_console.py), on a copy of the card that holds the given plugins folder and pupdate_settings.json with
this build's plugin.wasm put in. The screen must show this version's progress lines and the model's last line, the
card must be the model's, and plugin.wasm must still be this build's afterwards. pupdate is never given another path.
"""
import hashlib
import os
import pathlib
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import fakecard  # noqa: E402
import fuzz  # noqa: E402
import harness  # noqa: E402
import model  # noqa: E402
import old_times  # noqa: E402

PLUGIN = "plugins/uniplexed.neomillie-games-plugin"
PARTS = ("Assets/", "Saves/", fakecard.HIDDEN)


def copy(source, card):
    """Only the card's own folders: a copy that pupdate has used also holds its plugins and settings."""
    shutil.rmtree(card, ignore_errors=True)
    for part in ("Assets", "Saves", fakecard.HIDDEN):
        if (source / part).is_dir():
            shutil.copytree(source / part, card / part)


def card_only(lines):
    return [l for l in lines if l.startswith(PARTS)]


def by_pupdate(work, source, exe, template):
    """The failures of the three runs by pupdate, as text."""
    card = work / "pupdate"
    copy(source, card)
    shutil.copytree(template / PLUGIN, card / PLUGIN)
    shutil.copyfile(template / "pupdate_settings.json", card / "pupdate_settings.json")
    shutil.copyfile(harness.WASM, card / PLUGIN / "plugin.wasm")
    shutil.copyfile(harness.REPO / "plugin.json", card / PLUGIN / "plugin.json")
    ours = hashlib.sha256(harness.WASM.read_bytes()).hexdigest()
    bad = []
    for step, (show_all, keys) in enumerate(((False, ["ENTER"]), (True, ["DOWN", "ENTER"]), (False, ["ENTER"]))):
        label = f"pupdate, run {step + 1} ({'Show' if show_all else 'Hide'})"
        expect = model.load(card)
        counts = model.run(expect, show_all)
        old, total = old_times.stamp(card)
        if old != total:
            bad.append(f"{label}: only {old} of {total} entries read as before 1970")
        screen = work / f"pupdate-screen-{step + 1}.txt"
        subprocess.run([sys.executable, "-I", str(HERE / "drive_console.py"), str(exe), str(card), str(screen),
                        *keys], timeout=900)
        text = screen.read_text(encoding="utf-8")
        lines = [l.strip() for l in text.splitlines()]
        want = model.last_line(show_all, counts)
        said = harness.result(lines)[0]
        print(f"{label}: {said}", flush=True)
        if "--- exit 0 ---" not in text or "panicked" in text:
            bad.append(f"{label}: pupdate did not end well, see {screen}")
        if said != want:
            bad.append(f"{label}: the screen says {said!r}, the model {want!r}")
        if not any(l.endswith(" checked") for l in lines):
            bad.append(f"{label}: no progress line on the screen, so this is not this version of the plugin")
        if hashlib.sha256((card / PLUGIN / "plugin.wasm").read_bytes()).hexdigest() != ours:
            bad.append(f"{label}: pupdate replaced plugin.wasm")
        if card_only(fakecard.snapshot(card)) != card_only(model.snapshot(expect)):
            bad.append(f"{label}: the card differs from the model")
    return bad


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    a = sys.argv[1:]
    work, source = pathlib.Path(a[0]) / "real", pathlib.Path(a[1])
    harness.need(harness.NATIVE, harness.WASM, harness.SCRIPT, *harness.HOSTS.values(), source / fakecard.LIST)
    if os.name != "nt":
        sys.exit("realcard.py needs Windows: it sets the times through SetFileTime")
    shutil.rmtree(work, ignore_errors=True)
    cards = {i: work / i for i in harness.IMPLS}
    for c in cards.values():
        copy(source, c)
    bad = []
    for step, show_all in enumerate((False, True, False)):
        for c in cards.values():
            old, total = old_times.stamp(c)
            if old != total:
                bad.append(f"run {step + 1}: only {old} of {total} entries read as before 1970")
        expect = model.load(cards["native"])
        counts = model.run(expect, show_all)
        diff = fuzz.one_run(cards, show_all)
        print(f"run {step + 1} ({'Show' if show_all else 'Hide'}) by {', '.join(cards)}: "
              f"{diff or model.last_line(show_all, counts)}", flush=True)
        if diff:
            bad.append(f"run {step + 1}: {diff}")
            break
    if "--pupdate" in a:
        i = a.index("--pupdate")
        exe, template = pathlib.Path(a[i + 1]), pathlib.Path(a[i + 2])
        harness.need(exe, template / PLUGIN, template / "pupdate_settings.json")
        bad += by_pupdate(work, source, exe, template)
    for b in bad:
        print(b)
    print(f"the copy of the real card: {len(bad)} failures" + ("" if "--pupdate" in a else " (pupdate itself not run)"))
    sys.exit(1 if bad else 0)
