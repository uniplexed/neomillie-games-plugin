# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""For the tests of "Compress games to .mlz": synthetic games, cards, runs of the plugin, and the oracle.

No ROM is used: every game is bytes made here. CARTCONV names the folder tools/cartconv of the NeoMillie repository,
whose converter is the oracle.
"""
import hashlib
import json
import os
import pathlib
import random
import re
import shutil
import struct
import subprocess
import sys
import zipfile

import harness

CARTCONV = pathlib.Path(os.environ.get("CARTCONV", harness.REPO.parent / "neomillie/build/wt-mlz/tools/cartconv"))
NATIVE = pathlib.Path(os.environ.get("PLUGIN_COMPRESS", harness.REPO / f"target/release/examples/compress{harness.EXE}"))
LIST = "Assets/ng/uniplexed.NeoMillie"
COMMON = "Assets/ng/common"
HIDDEN = "uniplexed-NeoMillie-hidden"
SAVES = "Saves/ng/uniplexed.NeoMillie"
CORE_JSON = "Cores/uniplexed.NeoMillie/core.json"
COMPRESS = "Compress games to .mlz"
FAILED = []


def check(ok, what):
    print(("ok    " if ok else "FAIL  ") + what, flush=True)
    if not ok:
        FAILED.append(what)
    return ok


def oracle():
    """(cartconv, cartconv.formats) of the NeoMillie repository."""
    sys.dont_write_bytecode = True
    if str(CARTCONV.parent) not in sys.path:
        sys.path.insert(0, str(CARTCONV.parent))
    import cartconv
    return cartconv, cartconv.formats


def noise(n, seed):
    return random.Random(seed).randbytes(n)


def text(n, seed):
    """Bytes that compress well."""
    return (b"neo geo %d " % seed * (n // 8 + 1))[:n]


def darksoft(seed=1, **more):
    """{file name: bytes} of a small set: regions that compress, regions that do not."""
    files = {"prom": text(6000, seed) + noise(300, seed), "srom": noise(700, seed + 1), "m1rom": text(1500, seed),
             "vroma0": text(9000, seed + 2) + noise(64, seed), "crom0": noise(5000, seed + 3)}
    files.update(more)
    return files


def with_ngh(ngh, size):
    p = bytearray(size)
    p[0x100:0x108] = b"EN-OEG\x00O"
    p[0x108:0x10A] = struct.pack("<H", ngh)
    return bytes(p)


def write(root, rel, data):
    p = pathlib.Path(root) / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(data if isinstance(data, bytes) else data.encode("utf-8"))
    return p


def put_core(card, version="0.6.2"):
    write(card, CORE_JSON, json.dumps({"core": {"metadata": {"shortname": "NeoMillie", "version": version}}}))
    (pathlib.Path(card) / LIST).mkdir(parents=True, exist_ok=True)


def put_json(card, title, folder, where=LIST):
    inst = {"instance": {"data_path": folder, "data_slots": [{"id": 0, "filename": "prom"}, {"id": 1, "filename": "crom0"}]}}
    write(card, f"{where}/{title}.json", json.dumps(inst, ensure_ascii=False))


def put_folder(card, set_name, files):
    for n, b in files.items():
        write(card, f"{COMMON}/{set_name}/{n}", b)


def put_zip(card, set_name, files, method=zipfile.ZIP_DEFLATED, inner=""):
    p = pathlib.Path(card) / COMMON / f"{set_name}.zip"
    p.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(p, "w", method) as z:
        for n, b in files.items():
            z.writestr(inner + n, b)


def snapshot(root):
    """{path below root: sha256} of every file, and {folder + "/": ""} of every folder."""
    root = pathlib.Path(root)
    return {p.relative_to(root).as_posix() + ("/" if p.is_dir() else ""):
            "" if p.is_dir() else hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(root.rglob("*"))}


def fresh(d, base=None):
    shutil.rmtree(d, ignore_errors=True)
    if base is None:
        pathlib.Path(d).mkdir(parents=True)
    else:
        shutil.copytree(base, d)
    return pathlib.Path(d)


ANSWER = {"keep": "Compress and keep the originals (x)", "replace": "Compress and replace the originals (x)"}
OPTIONS = ("stop_after", "card_bytes", "max_file", "fail_after", "corrupt", "rot")


def run_native(card, mode, **opts):
    """(exit code, output lines, number of changes the run made, or None when it was cut)."""
    cmd = [str(NATIVE), str(card), mode]
    for k, v in opts.items():
        assert k in OPTIONS, k
        if v is not None:
            cmd += ["--" + k.replace("_", "-"), str(v)]
    r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    lines = r.stdout.splitlines()
    if r.returncode not in (0, 99):
        lines += r.stderr.splitlines()
    return r.returncode, lines, next((int(l.split()[1]) for l in reversed(lines) if l.startswith("changes ")), None)


def answer(name, value):
    return json.dumps({"Answer": {"name": name, "value": value}})


def run_host(which, card, sends, **opts):
    """plugin.wasm in a test host: start, then each of sends. Same results as run_native: a stop (the plugin traps) is
    exit 99."""
    cmd = [str(harness.HOSTS[which]), str(harness.WASM), str(card), "--config", "test_changes=1"]
    for k, v in opts.items():
        assert k in OPTIONS, k
        if v is not None:
            cmd += ["--config", f"test_{k}={v}"]
    for s in sends:
        cmd += ["--send", s]
    r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    out = r.stdout + r.stderr
    lines = out.splitlines()
    if opts.get("stop_after") is not None and r.returncode == 2 and "unreachable" in out:
        return 99, lines, None
    said = [int(l.split()[1]) for l in lines if l.startswith("changes ")]
    return r.returncode, lines, said[-1] if said else None


def run_wasm(which):
    def run(card, mode, **opts):
        return run_host(which, card, [answer("menu", COMPRESS), answer("compress", ANSWER[mode])], **opts)
    return run


def totals(lines):
    """(compressed, skipped, problems) of the last totals line, or None."""
    for l in reversed(lines):
        m = re.match(r"(\d+) games? compressed, (\d+) skipped, (\d+) problems?;", l)
        if m:
            return tuple(int(x) for x in m.groups())
    return None


def regions(mlz):
    return struct.unpack_from("<6I", mlz, 4)


def compare(ours, ref):
    """Why the .mlz of the plugin is not what cartconv writes, or None: everything but the streams' own bytes."""
    _, F = oracle()
    if ours[:4] != ref[:4] or ours[4:28] != ref[4:28]:
        return f"magic or sizes: {regions(ours)} and {regions(ref)}"
    if ours[40:77] != ref[40:77]:
        return f"NGH or name: {ours[40:77]!r} and {ref[40:77]!r}"
    try:
        parts, settings = F.read_mlz(ours)
    except ValueError as e:
        return f"cartconv cannot read it: {e}"
    ref_parts, ref_settings = F.read_mlz(ref)
    if settings != ref_settings:
        return f"settings {settings} and {ref_settings}"
    if parts != ref_parts:
        return "regions differ: " + ", ".join(r for r in parts if parts[r] != ref_parts[r])
    stored, ref_stored = struct.unpack_from("<6I", ours, 520), struct.unpack_from("<6I", ref, 520)
    streamed = [a < n for a, n in zip(stored, regions(ours))]
    if streamed != [a < n for a, n in zip(ref_stored, regions(ref))]:
        return f"not the same regions compressed: {stored} and {ref_stored}"
    return None
