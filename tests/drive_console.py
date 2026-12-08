# SPDX-License-Identifier: GPL-3.0-or-later
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.

# Runs pupdate in a console of its own, types keys into it and writes what the screen shows (Windows).
# Usage: python drive_console.py <pupdate.exe> <card folder> <output text file> <keys: ENTER, DOWN>...
# pupdate is started as "pupdate plugins -p <card folder> -r uniplexed/neomillie-games-plugin": give it a copy of
# pupdate.exe kept for tests and a folder made for the test, never a real card, since it moves its plugins folder to
# the -p path.
import ctypes, subprocess, sys, time
from ctypes import wintypes as w
k = ctypes.WinDLL("kernel32", use_last_error=True)
class KEY(ctypes.Structure):
    _fields_ = [("bKeyDown", w.BOOL), ("wRepeatCount", w.WORD), ("wVirtualKeyCode", w.WORD),
                ("wVirtualScanCode", w.WORD), ("uChar", w.WCHAR), ("dwControlKeyState", w.DWORD)]
class REC(ctypes.Structure):
    _fields_ = [("EventType", w.WORD), ("_pad", w.WORD), ("Event", KEY)]
exe, sd, OUT, keys = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
p = subprocess.Popen([exe, "plugins", "-p", sd, "-r", "uniplexed/neomillie-games-plugin"],
                     creationflags=subprocess.CREATE_NEW_CONSOLE, cwd=sys.argv[1].rsplit("\\", 1)[0])
time.sleep(4)
k.FreeConsole()
assert k.AttachConsole(p.pid), ctypes.get_last_error()
GEN = 0xC0000000
cin = k.CreateFileW("CONIN$", GEN, 3, None, 3, 0, None)
cout = k.CreateFileW("CONOUT$", GEN, 3, None, 3, 0, None)
def screen():
    buf = ctypes.create_unicode_buffer(120 * 400); n = w.DWORD()
    k.ReadConsoleOutputCharacterW(cout, buf, 120 * 400, w.DWORD(0), ctypes.byref(n))
    s = buf.value
    return "\n".join(s[i:i+120].rstrip() for i in range(0, len(s), 120) if s[i:i+120].strip())
log = ["--- before keys ---", screen()]
VK = {"ENTER": (0x0D, "\r"), "DOWN": (0x28, "\0")}
for key in keys:
    vk, ch = VK[key]
    recs = (REC * 2)(REC(1, 0, KEY(True, 1, vk, 0, ch, 0)), REC(1, 0, KEY(False, 1, vk, 0, ch, 0)))
    k.WriteConsoleInputW(cin, recs, 2, ctypes.byref(w.DWORD()))
    time.sleep(1.5)
for _ in range(600):
    if p.poll() is not None: break
    time.sleep(0.5)
log += ["--- after keys ---", screen(), f"--- exit {p.poll()} ---"]
if p.poll() is None:
    p.kill()
k.FreeConsole()
open(sys.argv[3] if False else OUT, "w", encoding="utf-8").write("\n".join(log))
