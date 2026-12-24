"""What the installed core and its window cost, open, minimised and closed.  python bench/window.py"""
import ctypes
import os
import subprocess
import time
from pathlib import Path

import psutil

BIN = Path(os.environ["LOCALAPPDATA"]) / "utatane/bin"


def tree(name):
    for p in psutil.process_iter(["exe"]):
        if p.info["exe"] and Path(p.info["exe"]) == BIN / name:
            return [p, *(p.children(recursive=True) if name == "utatane-window.exe" else [])]
    return []


def cost(name):
    t = tree(name)
    return f"{sum(p.memory_info().private for p in t) / 1e6:.1f} MB private, {sum(p.memory_info().rss for p in t) / 1e6:.1f} MB rss, {len(t)} processes"


print("core:", cost("utatane.exe"))
t0 = time.monotonic()
subprocess.Popen([BIN / "utatane-window.exe"])
user = ctypes.windll.user32
while not (h := user.FindWindowW("utatane-window", None)):
    time.sleep(0.02)
print(f"window after {time.monotonic() - t0:.2f} s")
time.sleep(12)
print("window:", cost("utatane-window.exe"))
user.ShowWindow(h, 6)
time.sleep(10)
print("minimised:", cost("utatane-window.exe"))
user.PostMessageW(h, 0x10, 0, 0)
time.sleep(3)
print("closed:", cost("utatane-window.exe"))
