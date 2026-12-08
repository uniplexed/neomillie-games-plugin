# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""The plugin's conversation with a host, under both hosts.

    python tests/menu.py <work folder> [--wasm plugin.wasm]

start must offer the three choices. Every answer but the exact Hide and Show choices of the "menu" question must come
back as Exit without a line printed and with the card as it was: Exit, an unknown value, a choice in another case,
another question's name, and Kill in the two forms serde writes. Hide and Show must change the card (the model says
how). {"Kill":{}} is sent too and only recorded: serde rejects it and no host is known to send it; the card must
still be as it was.

Last, six answers go to one instance of the plugin, as a host that keeps it loaded would send them: Hide, Show and
four more Hide. The card must end as the model says after the six, each answer must end with the model's line, and
the host process must hold as many handles after the last answer as after the fourth: a plugin that left the card's
folders open would hold more after each one.
"""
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
from harness import HIDE, SHOW, answer  # noqa: E402

START = '<< {"Choice":{"name":"menu","query":"NeoMillie game list","choices":["%s","%s","Exit"]}}' % (HIDE, SHOW)
MUST_EXIT = ['"Kill"', '{"Kill":null}', answer("Exit"), answer("Something"), answer(""), answer(HIDE.upper()),
             answer(HIDE + " "), answer(SHOW.lower()), answer(HIDE, "other"), answer(SHOW, ""), answer("Cancel")]
RECORD = ['{"Kill":{}}', '{"Answer":{"name":"menu"}}', "not json"]
SEED = 5        # a card on which both Hide and Show move files


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    a = sys.argv[1:]
    wasm = pathlib.Path(a[a.index("--wasm") + 1]).resolve() if "--wasm" in a else harness.WASM
    harness.need(wasm, *harness.HOSTS.values())
    card = pathlib.Path(a[0]) / "menucard"
    bad = checked = 0
    for host, exe in harness.HOSTS.items():
        fakecard.build(card, SEED)
        before = fakecard.snapshot(card)
        for m in MUST_EXIT + RECORD:
            r = subprocess.run([str(exe), str(wasm), str(card), "--send", m], capture_output=True, text=True,
                               encoding="utf-8", errors="replace")
            lines = [l for l in r.stdout.splitlines() if not l.startswith("## ")]
            same = fakecard.snapshot(card) == before
            ok = lines == [START, '<< "Exit"'] and same
            if m in MUST_EXIT:
                checked += 1
                bad += not ok
            elif not same:
                bad += 1
            tag = "ok" if ok else "BAD" if m in MUST_EXIT or not same else "note"
            print(f"{tag:4} {host} {m}: {lines[1:] if lines[:1] == [START] else lines}"[:200], flush=True)
        for show_all in (False, True):
            fakecard.build(card, SEED)
            diff = fuzz.one_run({host: card}, show_all, {"wasm": wasm})
            changed = fakecard.snapshot(card) != before
            checked += 1
            bad += bool(diff) or not changed
            print(f"{'BAD ' if diff or not changed else 'ok  '} {host} {'Show' if show_all else 'Hide'}: "
                  f"{diff or 'the card changed as the model says'}", flush=True)
        fakecard.build(card, SEED)
        expect, want, order = model.load(card), [], (False, True, False, False, False, False)
        for show_all in order:
            want.append(model.last_line(show_all, model.run(expect, show_all)))
        cmd = [str(exe), str(wasm), str(card), "--keep-going"]
        for show_all in order:
            cmd += ["--send", answer(SHOW if show_all else HIDE)]
        out = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout.splitlines()
        said = [harness.result([l])[0] for l in out if " in the list, " in l]
        handles = [int(l.split()[2]) for l in out if l.startswith("## handles ")]
        why = ("the lines differ from the model's" if said != want else
               "the card differs from the model" if fakecard.snapshot(card) != model.snapshot(expect) else
               f"handles grow: {handles}" if handles and handles[3] != handles[5] else
               "no handle counts" if os.name == "nt" and len(handles) != 6 else "")
        checked += 1
        bad += bool(why)
        print(f"{'BAD ' if why else 'ok  '} {host} six answers to one instance: "
              f"{why or 'as the model says, handles ' + str(handles)}", flush=True)
    shutil.rmtree(card, ignore_errors=True)
    print(f"{checked} answers checked, {bad} bad")
    sys.exit(1 if bad or not checked else 0)
