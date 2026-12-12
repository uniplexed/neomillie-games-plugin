# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""The conversation about compressing, under both hosts.

    python tests/mlz_menu.py <work folder>

start offers "Compress games to .mlz" only when the core on the card says 0.6.2 or later; an older core gets a line that
says to update, and a card without a core.json neither. Any answer the plugin does not know changes nothing, and
"Compress games" itself only finishes what an earlier run left, says what it found and asks.
"""
import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import harness
import mlzlib as ml
from mlzlib import LIST, check, darksoft

THREE = ["Hide games that are not on the card", "Show every game", "Exit"]
FOUR = THREE[:2] + [ml.COMPRESS, "Exit"]


def said(lines):
    """(the plugin's messages, what it printed)."""
    msgs = [json.loads(l[3:]) for l in lines if l.startswith("<< ")]
    return msgs, [l for l in lines if not l.startswith(("<< ", "## ", "changes "))]


def card_of(work, version, games=True):
    card = ml.fresh(work / "card")
    ml.put_core(card, version or "0.6.2")
    if version is None:
        (card / ml.CORE_JSON).unlink()
    if games:
        ml.put_folder(card, "alpha", darksoft(1))
        ml.put_json(card, "Alpha", "alpha")
        ml.put_folder(card, "nocrom", {"prom": b"p" * 100})
    return card


def main(work, host):
    def send(card, *sends):
        code, lines, ch = ml.run_host(host, card, list(sends))
        msgs, printed = said(lines)
        return code, msgs, printed

    for version, choices in (("0.6.2", FOUR), ("0.6.10", FOUR), ("0.7.0", FOUR), ("1.0.0", FOUR),
                             ("0.6.1", THREE), ("0.5.9", THREE), (None, THREE)):
        card = card_of(work, version)
        init = ml.snapshot(card)
        code, msgs, printed = send(card, ml.answer("menu", "Exit"))
        check(code == 0 and msgs[0]["Choice"]["choices"] == choices and ml.snapshot(card) == init,
              f"{host} core {version}: {len(choices)} choices ({msgs[0]['Choice']['choices']})")
        old = [l for l in printed if "update NeoMillie to 0.6.2" in l]
        check(len(old) == (1 if version in ("0.6.1", "0.5.9") else 0), f"{host} core {version}: the line about updating ({old})")
        if choices == THREE:
            code, msgs, printed = send(card, ml.answer("menu", ml.COMPRESS))
            check(code == 0 and msgs[-1] == "Exit" and ml.snapshot(card) == init and any("nothing was changed" in l for l in printed),
                  f"{host} core {version}: the answer is checked again, nothing changes")
            code, msgs, printed = send(card, ml.answer("compress", ml.ANSWER["replace"]))
            check(code == 0 and ml.snapshot(card) == init and any("nothing was changed" in l for l in printed),
                  f"{host} core {version}: the second answer too")

    card = card_of(work, "0.6.2")
    init = ml.snapshot(card)
    code, msgs, printed = send(card, ml.answer("menu", ml.COMPRESS), ml.answer("compress", "Exit"))
    check(code == 0 and ml.snapshot(card) == init and msgs[-1] == "Exit", f"{host} Compress then Exit changes nothing")
    q = msgs[1]["Choice"]
    check(q["name"] == "compress" and q["choices"] == ["Compress and keep the originals (needs about 257 MB free)",
                                                      "Compress and replace the originals (one game at a time, frees about 1 MB)", "Exit"],
          f"{host} the question about the originals: {q['choices']}")
    for need in ("1 game can be compressed: 1 MB now, about 1 MB after.", "1 cannot: nocrom (no crom0)",
                 "The compressed games go to the game list as .mlz files. They keep their memory cards."):
        check(need in printed, f"{host} a line says {need!r}")
    for other in ("", "Something", "compress and keep the originals", "Keep the originals"):
        code, msgs, _ = send(card, ml.answer("menu", ml.COMPRESS), ml.answer("compress", other))
        check(code == 0 and ml.snapshot(card) == init and msgs[-1] == "Exit", f"{host} the answer {other!r} changes nothing")
    for other in ('"Kill"', ml.answer("menu", ml.COMPRESS.lower()), ml.answer("other", ml.COMPRESS), ml.answer("other", ml.ANSWER["keep"])):
        code, msgs, _ = send(card, other)
        check(code == 0 and ml.snapshot(card) == init and msgs[-1] == "Exit", f"{host} {other} changes nothing")

    # what a stopped Replace left is finished by the next run, before anything is chosen
    for version in ("0.6.2", None):
        card = card_of(work, version)
        ml.run_native(card, "replace", stop_after=5)
        left = [k for k in ml.snapshot(card) if k.endswith((".job", ".part"))]
        code, msgs, printed = send(card, ml.answer("menu", "Exit"))
        s = ml.snapshot(card)
        check(left and code == 0 and "Finished Alpha that an earlier run left part-way" in printed and f"{LIST}/Alpha.mlz" in s
              and f"{ml.COMMON}/alpha/prom" not in s and not [k for k in s if k.endswith((".job", ".part"))],
              f"{host} core {version}: a stopped run is finished at the start ({left})")

    card = card_of(work, "0.6.2", games=False)
    code, msgs, printed = send(card, ml.answer("menu", ml.COMPRESS))
    check(code == 0 and msgs[-1] == "Exit" and "Nothing to compress." in printed, f"{host} with no games it says so")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    harness.need(harness.WASM, *harness.HOSTS.values())
    for host in harness.HOSTS:
        main(work, host)
    print("mlz menu: all ok" if not ml.FAILED else f"mlz menu: {len(ml.FAILED)} FAILED")
    sys.exit(1 if ml.FAILED else 0)
