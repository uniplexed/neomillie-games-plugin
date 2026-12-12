# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Mutation checks for compressing: each one breaks a rule of src/compress.rs (or of the file it names) in a copy of the source, builds that into
its own target folder, and runs the tests that must notice. A mutant that survives is a hole in the tests. The first
four are the ones the specification names.

    python tests/mlz_mutants.py <work folder>
"""
import os
import pathlib
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent
EXE = ".exe" if os.name == "nt" else ""
CHECK = "    if let Err(why) = verify(card, &format!(\"{out}.part\"), &game, Some(&settings)) {"
# name: (old text, new text, the tests run against it: (script, args), ...)
CASES, ROOM = ("mlz_cases.py", []), ("mlz_room.py", [])
REPLACE_CUTS = ("mlz_cuts.py", ["--quick", "--only", "replace"])
MUTANTS = {
    "the original is deleted before the check": (CHECK,
        "    if mode == Originals::Replace {\n        for f in &job.originals {\n            let _ = card.remove_file(f);\n"
        "        }\n    }\n" + CHECK, ROOM, REPLACE_CUTS),
    "the JSON is hidden in Keep": (
        "    if mode == Originals::Keep {\n        return match card.rename(",
        "    if mode == Originals::Keep {\n        if let Some(j) = &job.json {\n            let _ = card.create_dir(HIDDEN);\n"
        "            let _ = card.rename(&join(LIST, j), &join(HIDDEN, j));\n        }\n        return match card.rename(", CASES),
    "the memory card's name changes (the set's name for the JSON's)": (
        "let from_json = json.as_deref().map(|j| stem_of(j).to_string()).filter(|n| !n.is_empty());",
        "let from_json: Option<String> = None;", CASES),
    "the settings are left out": ("    let settings = settings_of(game)?;", "    let settings = Settings::new();", CASES),
    "the memory card's name changes (accents are lost)": (
        ".map(|j| stem_of(j).to_string()).filter", ".map(|j| stem_of(j).replace(|c: char| !c.is_ascii(), \"_\")).filter", CASES),
    "the new file is not compared with the game": (CHECK,
        "    if let Err(why) = Ok::<(), String>(()) {", ROOM),
    "an .mlz that is there is not checked": (
        "match verify(card, &out, &game, Some(&must)) {", "match Ok::<(), String>(()) {", CASES),
    "an .mlz that is there is taken with any settings": (
        "match verify(card, &out, &game, Some(&must)) {", "match verify(card, &out, &game, game.have.as_ref()) {", CASES),
    "a .neo takes the game list's title": (
        "let own = (kind == Kind::Neo).then(|| set.clone()).or(from_json);", "let own = from_json;", CASES),
    "a zip entry's CRC-32 is checked only at its end": (
        "|| (self.seen == self.size && self.crc.sum() != self.want) || (n == 0 && !buf.is_empty() && self.seen != self.size)",
        "|| (n == 0 && !buf.is_empty() && (self.seen != self.size || self.crc.sum() != self.want))", CASES, "src/source.rs"),
    "a zip with other things in it is deleted": (".filter(|_| kind == Kind::Zip)?;", ".filter(|_| false)?;", CASES),
    "an incomplete game's source is deleted": (
        "if let Some((json, loads)) = names.first() {", "if let Some((json, loads)) = names.first().filter(|_| false) {", CASES),
    "the journal is written after the originals go": (
        "        if let Err(e) = card.write_small(&journal.file(), journal.to_text().as_bytes()) {",
        "        for f in &journal.originals {\n            let _ = card.remove_file(f);\n        }\n"
        "        if let Err(e) = card.write_small(&journal.file(), journal.to_text().as_bytes()) {", REPLACE_CUTS),
    "a file another JSON names is deleted": (
        "if let Some((other, _)) = names.get(1) {", "if let Some((other, _)) = names.get(1).filter(|_| false) {", CASES),
    ".part files with no journal are kept": (
        "&& card.remove_file(&join(LIST, &n)).is_ok() {", "&& false && card.remove_file(&join(LIST, &n)).is_ok() {",
        ("mlz_cuts.py", ["--only", "strays"])),
    "a journal is not finished by the next run": (
        "        match finish(card, &j) {\n            Ok(()) => report.line",
        "        match Ok::<(), Fail>(()) {\n            Ok(()) => report.line", REPLACE_CUTS),
}


def main():
    work = pathlib.Path(sys.argv[1]).resolve()
    work.mkdir(parents=True, exist_ok=True)
    src = work / "mut-src"
    survivors = []
    for name, (old, new, *tests) in {"none": (None, None, CASES, ROOM, REPLACE_CUTS), **MUTANTS}.items():
        # a mutant of another file than src/compress.rs names it last
        where = tests.pop() if isinstance(tests[-1], str) else "src/compress.rs"
        shutil.rmtree(src, ignore_errors=True)
        shutil.copytree(REPO, src, ignore=shutil.ignore_patterns("target", ".git", "__pycache__", "tests"))
        rel = src / where
        text = rel.read_text(encoding="utf-8")
        if old is not None:
            if old not in text:
                print(f"FAIL  {name}: the text to mutate is not in {where}")
                survivors.append(name)
                continue
            text = text.replace(old, new, 1)
        # always written: the copy keeps the old times, and cargo would take an earlier mutant's build for this one's
        rel.write_text(text, encoding="utf-8")
        env = dict(os.environ, CARGO_TARGET_DIR=str(work / "mut-target"), PYTHONDONTWRITEBYTECODE="1")
        b = subprocess.run(["cargo", "build", "--release", "--example", "compress"], cwd=src, env=env, capture_output=True, text=True)
        if b.returncode:
            print(f"FAIL  {name}: the mutant does not build\n{b.stderr[-1500:]}")
            survivors.append(name)
            continue
        env["PLUGIN_COMPRESS"] = str(work / f"mut-target/release/examples/compress{EXE}")
        killed = []
        for script, args in tests:
            r = subprocess.run([sys.executable, "-B", str(HERE / script), str(work / "mut-run"), *args], env=env,
                               capture_output=True, text=True, encoding="utf-8", errors="replace")
            failed = [l for l in r.stdout.splitlines() if l.startswith("FAIL")]
            if r.returncode:
                killed.append(f"{script} ({len(failed)} failures, first: {(failed[0][6:120] if failed else r.stderr[-200:])})")
        if old is None:
            if killed:
                sys.exit(f"the copy without a mutation fails: {killed}: the checks prove nothing")
            print("ok    the copy without a mutation passes", flush=True)
        elif killed:
            print(f"ok    {name}: killed by {'; '.join(killed)}", flush=True)
        else:
            print(f"FAIL  {name}: survived {', '.join(s for s, _ in tests)}", flush=True)
            survivors.append(name)
    print(f"mlz mutants: {len(MUTANTS)} mutants, all killed" if not survivors else f"mlz mutants: {len(survivors)} survived: {survivors}")
    sys.exit(1 if survivors else 0)


if __name__ == "__main__":
    main()
