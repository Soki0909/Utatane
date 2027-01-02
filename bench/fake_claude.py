"""Stands in for Claude Code in now.py: a prompt, a queue while it works, the hooks as
2.1.352 sends them, and a question that Enter would answer with yes. Logs all it does.

What it is told: `steps N` works for N steps of a second each; `asks` works and then asks;
`trap` asks as soon as something is pasted into it at work; `deaf` never says it took that;
`fails` ends in an error and shows a menu; `leaves` leaves something running;
`interrupts` ends with an Interrupt instead of Stop.
While there is a file `hold` beside it, a new one does not get past its start.
"""
import ctypes
import json
import msvcrt
import os
import re
import sys
import threading
import time
import urllib.request
from pathlib import Path

LOG = Path(__file__).resolve().parent / "claude.jsonl"
E = os.environ
lock = threading.Lock()
state = {"working": False, "question": False, "queue": [], "text": "", "mode": "", "background": False}


def log(what, **more):
    with lock, open(LOG, "a", encoding="utf-8") as f:
        # Several of us write it, and appending at one moment loses a line. Far past the end,
        # so that who reads it is not held up.
        while True:
            os.lseek(f.fileno(), 1 << 30, 0)
            try:
                msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
                break
            except OSError:
                time.sleep(0.005)
        f.write(json.dumps({"what": what, "session": E["UTATANE_SESSION"], **more}) + "\n")


def hook(name, **more):
    b = json.dumps({"hook_event_name": name, "session_id": ID, **more}).encode()
    r = urllib.request.Request(E["UTATANE_URL"] + "/event", b, {"content-type": "application/json", "x-utatane-session": E["UTATANE_SESSION"], "authorization": "Bearer " + E["UTATANE_KEY"]})
    urllib.request.urlopen(r).read()


def record(who, text):
    d = Path(E["USERPROFILE"]) / ".claude/projects/x"
    d.mkdir(parents=True, exist_ok=True)
    with lock, open(d / f"{ID}.jsonl", "a", encoding="utf-8") as f:
        f.write(json.dumps({"type": who, "timestamp": "2026-12-27T00:00:00Z", "message": {"role": who, "content": text}}) + "\n")


def ask():
    state["question"] = True
    print("Allow this? 1. Yes 2. No", flush=True)
    hook("PermissionRequest", tool_name="Bash", tool_input={"command": "del everything"})


def turn(text):
    # A task from another agent has a line of ours before it.
    state["mode"] = (text.split("\n", 1)[1] if text.startswith("[utatane: セッション #") else text).split()[0]
    hook("UserPromptSubmit", prompt=text)
    log("turn", text=text)
    record("user", text)
    n = int(re.search(r"steps (\d+)", text)[1]) if "steps" in text and not text.startswith("[utatane からの知らせ]") else 3 if state["mode"] in ("trap", "deaf") else 0
    for _ in range(n):
        time.sleep(1)
        hook("PostToolBatch", agent_id="sub", tool_calls=[])
        hook("PostToolBatch", tool_calls=[])
        while state["queue"]:
            log("read", text=state["queue"].pop(0))
        while state["question"]:
            time.sleep(0.05)
    if state["mode"] == "asks":
        ask()
        while state["question"]:
            time.sleep(0.05)
        hook("PostToolBatch", tool_calls=[])
        while state["queue"]:
            log("read", text=state["queue"].pop(0))
    state["working"] = False
    if state["mode"] == "fails":
        state["question"] = True
        return hook("StopFailure", last_assistant_message="limit")
    if state["mode"] == "interrupts":
        hook("Interrupt", reason="stop")
        return log("interrupted")
    state["background"] |= state["mode"] == "leaves"
    record("assistant", "done: " + text)
    hook("Stop", background_tasks=[{"type": "shell"}] if state["background"] else [])


def key(c):
    if c == "\r" and state["question"]:
        log("answered yes")
        state["question"] = False
    elif c == "\x1b" and state["question"]:
        log("answered no")
        state["question"] = False
    elif c == "\r" and state["text"]:
        text, state["text"] = state["text"], ""
        if not state["working"]:
            state["working"] = True
            threading.Thread(target=turn, args=(text,), daemon=True).start()
        elif state["mode"] == "deaf":
            log("ignored", text=text)
        else:
            hook("UserPromptSubmit", prompt=text)
            state["queue"].append(text)
    elif c == "\x15":
        state["text"] = ""
    elif c not in "\r\x1b":
        state["text"] += c


ID = sys.argv[sys.argv.index("--resume" if "--resume" in sys.argv else "--session-id") + 1]
k = ctypes.windll.kernel32
k.GetStdHandle.restype = ctypes.c_void_p
stdin = ctypes.c_void_p(k.GetStdHandle(-10))
k.SetConsoleCP(65001)
k.SetConsoleMode(stdin, 0x200)  # raw, with escape sequences
log("start", pid=os.getpid(), key=E["UTATANE_KEY"], mcp=E["UTATANE_MCP_TOKEN"])
while (LOG.parent / "hold").exists():
    time.sleep(0.05)
startup_question = Path.cwd() / ".fake-startup-question"
starting = startup_question.exists()


def ready():
    global starting
    while startup_question.exists():
        time.sleep(0.05)
    hook("SessionStart")
    starting = False
    print("ready", flush=True)


if starting:
    print(startup_question.read_text(encoding="utf-8"), flush=True)
    threading.Thread(target=ready, daemon=True).start()
else:
    ready()
raw = b""
while True:
    raw += os.read(0, 65536)
    if starting:
        log("startup input", text=raw.decode(errors="replace"))
        raw = b""
        continue
    # A paste may come in pieces, and its marks too.
    while raw.count(b"\x1b[200~") > raw.count(b"\x1b[201~") or raw.endswith((b"\x1b[2", b"\x1b[20", b"\x1b[200")):
        raw += os.read(0, 65536)
    got, raw = raw.decode(errors="replace"), b""
    parts = re.split("(\x1b\\[200~.*?\x1b\\[201~)", got, flags=re.S)
    for p in parts:
        if p.startswith("\x1b[200~"):
            state["text"] += p[6:-6].replace("\r", "\n")
            if state["working"] and state["mode"] == "trap":
                ask()
        elif not p.startswith("\x1b["):
            for c in p:
                key(c)
