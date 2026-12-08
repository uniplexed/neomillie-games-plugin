# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

"""Lists a WASM module's imports, and fails if it imports a WASI call that reads file times.

    python tests/wasm_imports.py <plugin.wasm> [--list]

pupdate's runtime panics converting a file time before 1970 (the Pocket leaves some at 1601). Without these imports
the plugin cannot ask for file times on any host.
"""
import sys

FORBIDDEN = {"fd_filestat_get", "path_filestat_get"}


def leb(b, i):
    n = shift = 0
    while True:
        x = b[i]
        i += 1
        n |= (x & 0x7F) << shift
        shift += 7
        if not x & 0x80:
            return n, i


def imports(data):
    assert data[:4] == b"\0asm", "not a WASM module"
    i, out = 8, []
    while i < len(data):
        sid = data[i]
        size, i = leb(data, i + 1)
        end = i + size
        if sid == 2:
            count, i = leb(data, i)
            for _ in range(count):
                n, i = leb(data, i); mod = data[i:i + n].decode(); i += n
                n, i = leb(data, i); name = data[i:i + n].decode(); i += n
                kind = data[i]; i += 1
                if kind == 0:
                    _, i = leb(data, i)
                elif kind == 1:
                    i += 1; flags, i = leb(data, i); _, i = leb(data, i)
                    if flags & 1: _, i = leb(data, i)
                elif kind == 2:
                    flags, i = leb(data, i); _, i = leb(data, i)
                    if flags & 1: _, i = leb(data, i)
                elif kind == 3:
                    i += 2
                out.append((mod, name))
        i = end
    return out


if __name__ == "__main__":
    found = imports(open(sys.argv[1], "rb").read())
    if "--list" in sys.argv:
        print("\n".join(f"{m}.{n}" for m, n in found))
    bad = [n for _, n in found if n in FORBIDDEN]
    print(f"{len(found)} imports; file-time calls: {bad or 'none'}")
    sys.exit(1 if bad else 0)
