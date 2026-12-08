# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""A model of what the plugin must do to a card, written from its description and kept apart from its code.

    python tests/model.py <card> [--all]      prints the tree the card must have after a run, and the last line

The card is read into memory as nested dicts (a folder is a dict, a file its bytes) and the rules are applied there, so
nothing here depends on how a file system or a host resolves a path. The rules:

 1. Without a folder Assets/ng/uniplexed.NeoMillie the run ends with an error and changes nothing.
 2. Names compare without case. A JSON is a file whose name ends in .json and does not start with a dot.
 3. 0.6.1's _alternatives folders, in the list and in the hidden folder: each JSON moves up, unless a file has its name
    there (then the one in _alternatives is deleted) or a folder has it (then it stays, a problem). An _alternatives
    folder left empty is removed.
 4. Memory cards in Saves/ng/uniplexed.NeoMillie/_alternatives: each file moves up unless anything has its name there;
    then it stays and a line says so. The folder is removed when left empty.
 5. A hidden JSON whose name a file has in the list is deleted; if a folder has it, it stays (a problem).
 6. A JSON is a game entry when it is at most 1 MiB of strict UTF-8 JSON holding instance.data_path (a string) and
    instance.data_slots (a list of objects with a string filename). Anything else is not an entry and never moves in
    a Hide pass.
 7. A game is complete when each of its file names is a file in the folder data_path names under Assets/ng/common,
    following the path one name at a time. A folder that is not there has no files. A data_path that starts with a
    slash, holds a backslash or a .. part, or that goes through a file, is a problem: the JSON stays where it is.
 8. Hide: complete hidden games go back to the list, incomplete listed games go to the hidden folder (created when
    needed). Show: every hidden JSON goes back to the list. A hidden folder left empty is removed.
 9. If the hidden folder's name belongs to a file, that is one problem and nothing is hidden or brought back.
10. The last line counts, for Hide, complete games in the list, incomplete games in the hidden folder, files that are
    not entries, and problems; for Show, the JSON files in each place, and problems.
"""
import hashlib
import json
import pathlib
import sys

CORE = "uniplexed.NeoMillie"
HIDDEN = "uniplexed-NeoMillie-hidden"
ALT = "_alternatives"


def load(root):
    root = pathlib.Path(root)
    return {p.name: load(p) if p.is_dir() else p.read_bytes() for p in root.iterdir()}


def snapshot(tree, prefix=""):
    """The same lines as fakecard.snapshot gives for a card on disk."""
    out = []
    for n, v in tree.items():
        if isinstance(v, dict):
            out += [f"{prefix}{n}/"] + snapshot(v, f"{prefix}{n}/")
        else:
            out.append(f"{prefix}{n}\t{len(v)}\t{hashlib.sha256(v).hexdigest()}")
    return sorted(out)


def find(folder, name):
    """The key of folder that is name without case, or None."""
    return next((k for k in folder if k.lower() == name.lower()), None)


def sub(folder, *names):
    """The folder reached through names, or None; a file on the way counts as absent."""
    for n in names:
        k = find(folder, n) if isinstance(folder, dict) else None
        if k is None:
            return None
        folder = folder[k]
    return folder if isinstance(folder, dict) else None


def is_file(folder, name):
    k = find(folder, name)
    return k is not None and isinstance(folder[k], bytes)


def is_folder(folder, name):
    k = find(folder, name)
    return k is not None and isinstance(folder[k], dict)


def jsons(folder):
    return [n for n, v in list(folder.items())
            if isinstance(v, bytes) and n.lower().endswith(".json") and not n.startswith(".")]


def refuse(_):
    raise ValueError


def finite(text):
    x = float(text)
    if x in (float("inf"), float("-inf")):
        raise ValueError
    return x


def game(data):
    """(data_path, file names) of an entry, or None."""
    try:
        if len(data) > 1 << 20:
            return None
        v = json.loads(data.decode("utf-8"), parse_constant=refuse, parse_float=finite)
        json.dumps(v, ensure_ascii=False).encode("utf-8")       # a lone surrogate is not text
        inst = v["instance"] if isinstance(v, dict) else None
        path, slots = inst["data_path"], inst["data_slots"]
        if not isinstance(path, str) or not isinstance(slots, list):
            return None
        files = [s["filename"] if isinstance(s, dict) else None for s in slots]
        return (path, files) if all(isinstance(f, str) for f in files) else None
    except (ValueError, KeyError, TypeError, RecursionError):
        return None


def verdict(card, data):
    """'complete', 'incomplete', 'not an entry' or 'problem'."""
    g = game(data)
    if g is None:
        return "not an entry"
    path, files = g
    parts = path.split("/")
    if path.startswith("/") or "\\" in path or ".." in parts:
        return "problem"
    folder = sub(card, "Assets", "ng", "common")
    for part in parts:
        if part in ("", "."):
            continue
        if folder is None:
            break
        if is_file(folder, part):
            return "problem"
        folder = sub(folder, part)
    have = folder or {}
    return "complete" if all(is_file(have, f) for f in files) else "incomplete"


def run(card, show_all):
    """Applies one run to card in place. Returns None for a card without the core, or the counts
    {'shown', 'hidden', 'other', 'problems', 'left cards'}."""
    lst = sub(card, "Assets", "ng", CORE)
    if lst is None:
        return None
    r = {"shown": 0, "hidden": 0, "other": 0, "problems": 0, "left cards": 0}
    hid_key = find(card, HIDDEN)
    hid = card[hid_key] if hid_key else None
    hidden_is_file = isinstance(hid, bytes)
    if hidden_is_file:
        r["problems"] += 1
        hid = None

    for top in (lst, hid):                                      # rule 3
        alt = sub(top, ALT) if top is not None else None
        if alt is None:
            continue
        for n in jsons(alt):
            if is_file(top, n):
                del alt[n]
            elif is_folder(top, n):
                r["problems"] += 1
            else:
                top[n] = alt.pop(n)
        if not alt:
            del top[find(top, ALT)]

    saves = sub(card, "Saves", "ng", CORE)                      # rule 4
    alt = sub(saves, ALT) if saves is not None else None
    if alt is not None:
        for n in [n for n, v in alt.items() if isinstance(v, bytes)]:
            if find(saves, n) is not None:
                r["left cards"] += 1
            else:
                saves[n] = alt.pop(n)
        if not alt:
            del saves[find(saves, ALT)]

    listed = jsons(lst)                                         # before anything comes back
    for n in jsons(hid) if hid is not None else []:
        if is_file(lst, n):                                     # rule 5
            del hid[n]
            continue
        if is_folder(lst, n):
            r["problems"] += 1
            continue
        what = "complete" if show_all else verdict(card, hid[n])
        if what == "complete":
            lst[n] = hid.pop(n)
            r["shown"] += 1
        elif what == "incomplete":
            r["hidden"] += 1
        elif what == "not an entry":
            r["other"] += 1
        else:
            r["problems"] += 1
    if not show_all:
        for n in listed:
            what = verdict(card, lst[n])
            if what == "complete":
                r["shown"] += 1
            elif what == "not an entry":
                r["other"] += 1
            elif what == "problem":
                r["problems"] += 1
            elif not hidden_is_file:
                if hid is None:
                    hid = card[HIDDEN] = {}
                if find(hid, n) is not None:                    # only a folder can be there: the move fails
                    r["problems"] += 1
                else:
                    hid[n] = lst.pop(n)
                    r["hidden"] += 1
    if hid is not None and not hid:
        del card[find(card, HIDDEN)]
        hid = None
    if show_all:
        r["shown"], r["hidden"] = len(jsons(lst)), len(jsons(hid)) if hid is not None else 0
    return r


def last_line(show_all, r):
    """The line the plugin ends with for these counts."""
    line = (f"{r['shown']} JSON files in the list, {r['hidden']} left in {HIDDEN}" if show_all else
            f"{r['shown']} games in the list, {r['hidden']} hidden in {HIDDEN}")
    if r["other"]:
        line += f", {r['other']} files that are not game entries left as they are"
    if r["problems"]:
        line += f", {r['problems']} problem" + ("s" if r["problems"] != 1 else "")
    return line


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    card = load(sys.argv[1])
    show_all = "--all" in sys.argv
    r = run(card, show_all)
    print("\n".join(snapshot(card)))
    print(last_line(show_all, r) if r else "Error: the core is not on the card")
