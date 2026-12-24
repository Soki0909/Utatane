"""What the real agy does too rarely to wait for: it fails, dies, asks twice, or leaves
work running. A script stands in for it, so this costs nothing. Needs aiohttp, psutil.

    python bench/agy_fake.py
"""
import asyncio
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
from core import ROOT, check

PORT = 18817
BASE = f"http://127.0.0.1:{PORT}"
UID = "00000000-0000-4000-8000-000000000001"
# Python, renamed: `agy.exe acp ...` then runs the file `acp` of the session's folder.
FAKE = r'''
import json, os, sys, threading, time, urllib.request
def send(m): print(json.dumps({"jsonrpc": "2.0", **m}), flush=True)
def say(t): send({"method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "messageId": t, "content": {"type": "text", "text": t}}}})
def stop(idle):
    e = os.environ
    r = urllib.request.Request(e["UTATANE_URL"] + "/event", json.dumps({"hookEventName": "Stop", "conversationId": sid, "fullyIdle": idle}).encode(), {"content-type": "application/json", "x-utatane-session": e["UTATANE_SESSION"], "authorization": "Bearer " + e["UTATANE_KEY"]})
    urllib.request.urlopen(r).read()
def ask(i, options=("allow_once", "reject_once")): send({"id": i, "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": {"title": "short", "rawInput": {"CommandLine": "do " + i}}, "options": [{"optionId": k, "name": k, "kind": k} for k in options]}})
answers = []
for l in sys.stdin:
    m = json.loads(l); k = m.get("method"); i = m.get("id")
    open("heard.txt", "a").write(l)
    if k == "initialize": send({"id": i, "result": {"protocolVersion": 1}})
    elif k in ("session/resume", "session/new"):
        sid = m["params"].get("sessionId", "new"); send({"id": i, "result": {}})
    elif k == "session/cancel": say("cancelled"); time.sleep(1); send({"id": turn, "result": {"stopReason": "cancelled"}})
    elif k == "session/prompt":
        turn = i; t = m["params"]["prompt"][0]["text"]
        if t == "refuse": send({"id": i, "error": {"code": -32603, "message": "no quota"}})
        elif t == "die": say("half"); time.sleep(1); os._exit(1)
        elif t == "ask": ask("one"); ask("two")
        elif t == "odd": ask("odd", ("allow_always",))
        elif t == "long": say("working")
        elif t == "left":
            say("started it"); stop(False); send({"id": i, "result": {"stopReason": "end_turn"}})
            def later(): time.sleep(5); say("it is built"); stop(True)
            threading.Thread(target=later, daemon=True).start()
        else: say("done " + t); stop(True); send({"id": i, "result": {"stopReason": "end_turn"}})
    elif k is None:
        answers.append(m["result"]["outcome"])
        if len(answers) == 2 or i == "odd": say("answers " + json.dumps(answers)); time.sleep(1); send({"id": turn, "result": {"stopReason": "end_turn"}})
'''


async def main():
    tmp = Path(tempfile.mkdtemp())
    known, new, bin, data = (tmp / n for n in ("known", "new", "bin", "data"))
    for d in (known, new, bin, data):
        d.mkdir()
    for d in (known, new):
        (d / "acp").write_text(FAKE)
    base = Path(sys.base_prefix)
    for f in [base / "python.exe", *base.glob("*.dll")]:
        shutil.copy(f, bin / ("agy.exe" if f.suffix == ".exe" else f.name))
    session = lambda i, d: {"id": i, "project": 1, "kind": "agy", "cwd": str(d), "title": "t", "conversation": UID[:-1] + str(i), "spoken": True}
    (data / "sessions.json").write_text(json.dumps({"next": 10, "projects": [{"id": 1, "name": "p", "root": str(tmp)}], "sessions": [session(2, known), session(3, new), session(4, known)], "trusted": [str(known)]}))
    env = os.environ | {"PATH": f"{bin};{os.environ['PATH']}", "PYTHONHOME": str(base)}
    core = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data], stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = core.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            live = await h.ws_connect("/live")
            now = {}

            async def watch():
                async for m in live:
                    now.update(m.json())

            task = asyncio.create_task(watch())
            of = lambda i=2: next(s for s in now["sessions"] if s["id"] == i)
            waits = lambda i=2: [q for q in now["queue"] if q["session"] == i]

            async def do(**c):
                async with h.post("/api/do", json=c) as r:
                    return r.status

            async def until(f, cap=20):
                end = time.monotonic() + cap
                while time.monotonic() < end:
                    if now and f():
                        return True
                    await asyncio.sleep(0.05)
                return False

            async def keys(i, *all):
                async with h.ws_connect(f"/ws/{i}") as w:
                    for k in all:
                        await w.send_bytes(k)
                        await asyncio.sleep(0.3)

            say = lambda t, i=2: do(do="queue", id=i, text=t)
            heard = lambda d=known: (d / "heard.txt").read_text() if (d / "heard.txt").exists() else ""
            rests = lambda: until(lambda: of()["state"] == "asleep" and not of()["hosted"])

            await say("hi")
            check("a message is worked on and the session sleeps on", await until(lambda: of()["hosted"]) and await rests() and not waits(), of())
            await say("refuse")
            check("one that never began is kept, with the reason", await until(lambda: waits() and waits()[0]["failed"]) and "no quota" in waits()[0]["failed"] and await rests(), waits())
            await do(do="unqueue", n=waits()[0]["n"])
            await say("die")
            check("one that broke off is not sent again", await until(lambda: of()["state"] == "exited") and not waits(), of())
            await say("ask")
            await until(lambda: of()["ask"])
            first = of()["ask"]
            await do(do="answer", id=2, ask=first["n"], allow=False)
            check("two questions come one after the other", first["text"] == "do one" and await until(lambda: of()["ask"] and of()["ask"]["text"] == "do two") and of()["ask"]["n"] != first["n"], of()["ask"])
            check("an old button does nothing", await do(do="answer", id=2, ask=first["n"], allow=True) == 409)
            await asyncio.sleep(1)
            await keys(2, b"2")
            check("a key in the terminal refuses too", await rests() and heard().count("reject_once") == 2 and "allow_once" not in heard())
            await say("odd")
            await until(lambda: of()["ask"])
            check("a question with other choices gets no buttons", of()["ask"] and not of()["ask"]["plain"], of()["ask"])
            await keys(2, b"1")
            check("and is never allowed for good", await rests() and "allow_always" not in heard())

            await say("left")
            ran = await until(lambda: of()["background"] == 1 and of()["doing"] == "idle")
            await say("wait", 4)
            async with h.post("/api/s/2/sleep", json={}) as r:
                check("work left running keeps it awake", ran and r.status == 409 and of()["hosted"], of())
            await asyncio.sleep(2)
            check("and holds other agys back", of(4)["state"] == "asleep" and waits(4))
            check("until it is over", await rests() and await until(lambda: of(4)["hosted"] or not waits(4)))
            await until(lambda: of(4)["state"] == "asleep" and not waits(4))
            await say("long")
            await until(lambda: of()["hosted"] and not waits())
            await say("next")
            await asyncio.sleep(2)
            check("a second message waits its turn", len(waits()) == 1 and of()["hosted"], waits())
            await keys(2, b"abc", b"\x1b")
            check("Esc stops the first, and the second goes", await until(lambda: '"next"' in heard(), 15) and "session/cancel" in heard() and await rests())

            await say("hi", 3)
            await asyncio.sleep(6)
            check("in a folder never opened before it is not started without a screen", not heard(new), heard(new))
            task.cancel()
    finally:
        core.kill()
        core.wait()


asyncio.run(main())
