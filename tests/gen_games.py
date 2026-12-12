# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""src/games.rs is the game list of NeoMillie's tools/cartconv/games.py as a Rust table.

    python tests/gen_games.py --write    # regenerate src/games.rs
    python tests/gen_games.py            # fail unless src/games.rs is what games.py gives (the test)

CARTCONV names the folder tools/cartconv of the NeoMillie repository.
"""
import importlib.util
import os
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
OUT = HERE.parent / "src/games.rs"
CARTCONV = pathlib.Path(os.environ.get("CARTCONV", HERE.parent.parent / "neomillie/build/wt-mlz/tools/cartconv"))


def rust_str(s):
    return '"' + "".join(c if c.isascii() and c.isprintable() and c not in '"\\' else f"\\u{{{ord(c):x}}}" for c in s) + '"'


def render():
    spec = importlib.util.spec_from_file_location("cartconv_games", CARTCONV / "games.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    lines = [
        "// SPDX-License-Identifier: GPL-3.0-or-later",
        "//",
        "// This program is free software: you can redistribute it and/or modify",
        "// it under the terms of the GNU General Public License as published by",
        "// the Free Software Foundation, either version 3 of the License, or",
        "// (at your option) any later version.",
        "",
        "//! The game list as a table: (set, title, settings). Generated from tools/cartconv/games.py of the NeoMillie",
        "//! repository by tests/gen_games.py, which tests/run_all.py runs to check it. Do not edit.",
        "",
        "pub static GAMES: &[(&str, &str, &[(u32, u32)])] = &[",
    ]
    for k, (title, regs) in mod.GAMES.items():
        pairs = ", ".join(f"({a:#x}, {b:#x})" for a, b in regs.items())
        lines.append(f"    ({rust_str(k)}, {rust_str(title)}, &[{pairs}]),")
    lines.append("];")
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    text = render()
    if "--write" in sys.argv:
        OUT.write_bytes(text.encode())
        print(f"wrote {OUT}")
    else:
        same = OUT.exists() and OUT.read_bytes() == text.encode()
        print("src/games.rs is the game list of cartconv" if same else "FAIL src/games.rs differs from cartconv's games.py")
        sys.exit(0 if same else 1)
