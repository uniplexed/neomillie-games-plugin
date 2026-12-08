# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Mutation check: each deliberate fault put in src/lib.rs must make a test fail.

    python tests/mutants.py <work folder> [--only text]

Each mutant is applied alone to a copy of the repository (the original is never touched) and built. The checks run in
this order and the first that fails kills it: cargo test, the named cases, the menu, the fuzz (40 seeds; native and
both hosts), the import check, then old_times.py and timing.py. A mutant tagged with one check goes to that check
first. A mutant no check kills is printed as SURVIVED: a test is missing. First of all the copy is run through every
check with no mutation: if one fails there, the checks prove nothing and the run stops.
"""
import concurrent.futures
import os
import pathlib
import queue
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent
sys.path.insert(0, str(HERE))
import harness  # noqa: E402
CARGO = shutil.which("cargo") or str(pathlib.Path.home() / ".cargo/bin/cargo")

# name: (text in lib.rs, its replacement[, the check to run first])
MUTANTS = {
    # defect 1: listings
    "listing: the buffer never grows": ("Ok(n) if n < buf.len() => break Ok(n),", "Ok(n) => break Ok(n),", "cases"),
    "listing: std's read_dir on wasm": (
        "        let path = text(dir);\n        let (base, rel) = from_open(&path)?;\n        let follow",
        "        if !keep || keep {\n            let mut v = vec![];\n            for e in std::fs::read_dir(dir)? {\n"
        "                let e = e?;\n                v.push((e.file_name().to_string_lossy().into_owned(), "
        "e.file_type()?.is_dir()));\n            }\n            return Ok(v);\n        }\n"
        "        let path = text(dir);\n        let (base, rel) = from_open(&path)?;\n        let follow", "timing"),
    "listing: common is listed again for every game": (
        "            None => list_kept(&self.common).map_err(|e| format!(\"{COMMON} could not be listed: {e}\"))?,\n        };",
        "            None => list_kept(&self.common).map_err(|e| format!(\"{COMMON} could not be listed: {e}\"))?,\n        };\n"
        "        let _ = list(&self.common);", "timing"),
    "listing: . and .. kept": ('if name != "." && name != ".." {', "if true {", "cases"),
    # defect 2: progress
    "progress: never printed": ("if self.checked % 25 == 0 {", "if self.checked % 25 == 26 {"),
    "progress: not in a Show": ("        let back = if show_all {\n            run.progress();\n",
                                "        let back = if show_all {\n"),
    # defect 3: one odd entry must not stop or misjudge the pass
    "path: a file reads as a missing folder": (
        'Some((_, false)) => return Err(format!("its data_path, {data_path:?}, names a file, not a folder")),',
        "Some((_, false)) => return Ok(None),"),
    "path: .. is followed": (" || data_path.split('/').any(|c| c == \"..\")", ""),
    "path: an absolute one is followed": ("if data_path.starts_with('/') || ", "if "),
    "path: a backslash is followed": ("data_path.contains('\\\\') || ", ""),
    "path: case-sensitive": ("match dir.as_ref().unwrap_or(common).get(&c.to_lowercase()) {",
                             "match dir.as_ref().unwrap_or(common).get(c) {"),
    "problem: not counted": ("        self.problems += 1;\n", ""),
    "problem: a failed move goes unseen": ('                self.problem(path, &format!("{what}: {e}"));\n', ""),
    "hide: tried without a hidden folder": ("Game::Incomplete if !can_hide => {}", "Game::Incomplete if false => {}"),
    # defect 4: the menu
    "menu: any other answer hides": ('("menu", HIDE) => Some(false),',
                                     '("menu", v) if v != SHOW_ALL && v != EXIT => Some(false),'),
    "menu: the question's name is not read": ('("menu", SHOW_ALL) => Some(true),', "(_, SHOW_ALL) => Some(true),"),
    # defect 5: memory cards
    "card: a taken name goes unsaid": (
        '(run.out)(&format!("Memory card left where it is, its name is taken: {}", from.display()));', ""),
    "card: moved over the one with its name": ("} else if top.contains_key(&key) {", "} else if false {"),
    "card: folders move too": ("                    if is_dir {\n", "                    if false {\n"),
    "card: the name compares with case": ("                for (key, (n, is_dir)) in alt.clone() {\n",
                                          "                for (_, (n, is_dir)) in alt.clone() {\n"
                                          "                    let key = n.clone();\n"),
    # defect 6: honest counts
    "count: files that are not entries count as games": ("                Game::NotAnEntry => s.other += 1,",
                                                         "                Game::NotAnEntry => s.shown += 1,"),
    "count: a Show counts like a Hide": ("    if show_all {\n        s.shown = jsons(&list_now).len();", "    if false {\n        s.shown = jsons(&list_now).len();"),
    # the decisions the plugin already had
    "names: file names compare with case": ("matches!(have.get(&f.to_lowercase()), Some((_, false)))",
                                            "matches!(have.get(*f), Some((_, false)))"),
    "names: a folder counts as the file": ("matches!(have.get(&f.to_lowercase()), Some((_, false)))",
                                           "have.contains_key(&f.to_lowercase())"),
    "names: dot files are JSONs": ("!n.starts_with('.') && n.to_lowercase().ends_with(\".json\")",
                                   "n.to_lowercase().ends_with(\".json\")"),
    "names: .JSON is not a JSON": ("!n.starts_with('.') && n.to_lowercase().ends_with(\".json\")",
                                   "!n.starts_with('.') && n.ends_with(\".json\")"),
    "files: any instead of all": ("if files.iter().all(|f| ", "if files.iter().any(|f| "),
    "entry: a slot without a name hides the game": (
        'slots.iter().map(|s| s["filename"].as_str()).collect::<Option<Vec<_>>>()',
        'slots.iter().map(|s| Some(s["filename"].as_str().unwrap_or("?"))).collect::<Option<Vec<_>>>()'),
    "entry: a JSON over the limit is judged by its start": ("if buf.len() > MAX_JSON {", "if false {"),
    "duplicate: the hidden copy is moved over the listed one": ("        match list_now.get(&key) {",
                                                                "        match None::<&(String, bool)> {"),
    "duplicate: a folder in the list counts as the JSON": (
        "            Some((_, false)) => {\n                run.progress();\n                if run.remove(&from) {",
        "            Some(_) => {\n                run.progress();\n                if run.remove(&from) {"),
    "flatten: the list's _alternatives stays": ("    run.flatten(&shown, &mut list_now);\n", ""),
    "flatten: the hidden _alternatives stays": ("        run.flatten(&hidden, h);\n", "        let _ = h;\n"),
    "flatten: the copy in _alternatives wins": ("Some((_, false)) => self.remove(&from),",
                                                "Some((_, false)) => self.rename(&from, &base.join(&n)),"),
    "flatten: a folder in the list counts as the JSON": (
        "                Some((_, true)) => {\n                    self.problem(&from, \"a folder has its name in the list, so it stays\");\n                    false\n                }\n",
        "                Some((_, true)) => self.remove(&from),\n"),
    "flatten: dot files move too": ("        for n in jsons(&alt) {", "        for n in alt.values().filter(|e| !e.1).map(|e| e.0.clone()).collect::<Vec<_>>() {"),
    "tidy: an empty hidden folder stays": ("        run.remove_if_empty(&hidden, h, &mut Dir::new());\n", "        let _ = h;\n"),
    "tidy: a folder is removed with files in it": ("        if !entries.is_empty() {\n            return;\n        }\n", ""),
    "core: a card without the core is no error": (
        "    let Some(mut list_now) = list_kept(&shown).ok().flatten() else {",
        "    let Some(mut list_now) = list_kept(&shown).ok().flatten().or(Some(Dir::new())) else {"),
    "wasm: the kept folders stay open after a run": ("    card::close_kept(); //", "    //", "menu"),
    "show: only complete games come back": ("        let back = if show_all {\n", "        let back = if false {\n"),
    "restore: every hidden game comes back": ("                Game::Complete => true,\n                Game::Incomplete => {\n                    s.hidden += 1;\n                    false",
                                              "                Game::Complete => true,\n                Game::Incomplete => {\n                    s.hidden += 1;\n                    true"),
    # the rule that keeps pupdate alive
    "stat: fs::metadata of each JSON": ("        let buf = match card::read(json) {",
                                        "        let _ = std::fs::metadata(json);\n        let buf = match card::read(json) {",
                                        "old_times"),
    "stat: Path::exists": ("    let (shown, hidden) = (ng.join(core), sd.join(HIDDEN));",
                           "    let (shown, hidden) = (ng.join(core), sd.join(HIDDEN));\n    let _ = shown.exists();",
                           "old_times"),
    "stat: fs::read of each JSON": ("        let buf = match card::read(json) {",
                                    "        let _ = std::fs::read(json);\n        let buf = match card::read(json) {",
                                    "old_times"),
}


def sh(cmd, cwd=None, env=None):
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
    return r.returncode, r.stdout + r.stderr


def apply(work, name):
    """A copy of the repository in work with one mutant applied (None: no mutant)."""
    copy = pathlib.Path(work) / "repo"
    if not copy.exists():
        shutil.copytree(REPO, copy, ignore=shutil.ignore_patterns("target", ".git", "__pycache__"))
    for d in ("src", "tests", "examples"):
        shutil.copytree(REPO / d, copy / d, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target", "__pycache__"))
    lib = copy / "src/lib.rs"
    s = lib.read_text(encoding="utf-8")
    code = s[:s.index("#[cfg(test)]")]
    if name is not None:
        old, new = MUTANTS[name][:2]
        assert code.count(old) == 1, f"{name}: the text to mutate is found {code.count(old)} times, not once"
        lib.write_text(code.replace(old, new) + s[len(code):], encoding="utf-8", newline="\n")
    return copy


def kill(name, copy, work):
    """The check that fails for this mutant, or None."""
    tests = copy / "tests"
    env = dict(os.environ, PLUGIN_TEST_HOSTS=str(HERE), SD_GAMES=str(harness.SCRIPT))
    py = [sys.executable, "-I"]
    for target in (["--example", "sync"], ["--target", "wasm32-wasip1"]):
        code, out = sh([CARGO, "build", "--release", *target], cwd=copy)
        if code:
            return "DOES NOT BUILD: " + out[-300:]
    checks = {
        "cargo test": ([CARGO, "test", "--release"], copy),
        "cases": (py + [str(tests / "cases.py"), f"{work}/cases", "--impls", "native", "new", "old"], None),
        "menu": (py + [str(tests / "menu.py"), f"{work}/menu"], None),
        "fuzz": (py + [str(tests / "fuzz.py"), f"{work}/fz", "0", "40", "--impls", "native", "new", "old"], None),
        "imports": (py + [str(tests / "wasm_imports.py"), str(copy / "target/wasm32-wasip1/release/plugin.wasm")], None),
        "old_times": (py + [str(tests / "old_times.py"), f"{work}/old", "--seeds", "6"], None),
        "timing": (py + [str(tests / "timing.py"), f"{work}/timing", "--sizes", "250", "1000"], None),
    }
    first = MUTANTS[name][2:] if name else ()
    for label in list(first) + [c for c in checks if c not in first]:
        cmd, cwd = checks[label]
        code, out = sh(cmd, cwd=cwd, env=env)
        if code:
            return label
    return None


def one(args):
    work, name = args
    return name, kill(name, apply(work, name), work)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    work = pathlib.Path(sys.argv[1])
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    jobs = int(sys.argv[sys.argv.index("-j") + 1]) if "-j" in sys.argv else 4
    by = kill(None, apply(work / "w0", None), work / "w0")
    if by:
        sys.exit(f"the copy without a mutation fails {by}: the checks prove nothing")
    print("the copy without a mutation passes every check", flush=True)
    names = [n for n in MUTANTS if not only or only in n]
    survivors, broken = [], []
    # each worker has a copy of its own; a mutant goes to the worker that is free
    with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
        free = queue.SimpleQueue()
        for i in range(jobs):
            free.put(work / f"w{i}")

        def run(name):
            w = free.get()
            try:
                return one((w, name))
            finally:
                free.put(w)

        for name, by in ex.map(run, names):
            print(f"{'killed' if by else 'SURVIVED':8} {name}" + (f"  <- {by}" if by else ""), flush=True)
            if not by:
                survivors.append(name)
            elif by.startswith("DOES NOT BUILD"):
                broken.append(name)
    print(f"{len(names)} mutants, {len(names) - len(survivors) - len(broken)} killed, {len(survivors)} survived: "
          f"{survivors}" + (f", {len(broken)} do not build: {broken}" if broken else ""))
    sys.exit(1 if survivors or broken else 0)
