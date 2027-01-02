"""Drive the real CLIs through utatane: state, conversation id, sleep, wake.
Needs aiohttp, psutil and pyte.

    python bench/agents.py <trusted folder> [claude codex agy]

Sends a few one-word prompts to each. Every permission question is left alone.
"""
import asyncio
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
import psutil
import pyte
import core
from core import check, mem

ROOT = Path(__file__).resolve().parent.parent
PORT = 18813
BASE = f"http://127.0.0.1:{PORT}"
CLEAR = {"claude": "/clear", "codex": "/new"}
RECALL = "Which word did I ask you to remember? Reply with only that word reversed."
UNCHECKED = False
KINDS = ("claude", "codex", "agy")


class Pane:
    def __init__(self, http, sid, name):
        self.http, self.sid, self.name, self.text = http, sid, name, b""
        self.start = 0

    async def attach(self):
        self.ws = await self.http.ws_connect(f"/ws/{self.sid}", max_msg_size=0)
        await self.ws.send_str("[120,40]")
        self.task = asyncio.create_task(self.read())

    async def read(self):
        async for m in self.ws:
            if m.type == aiohttp.WSMsgType.BINARY:
                self.text += m.data

    def screen(self):
        """What a person sees now; the raw stream splits words between repaints."""
        s = pyte.Screen(120, 40)
        pyte.ByteStream(s).feed(re.sub(rb"\x1b\[[<>=?][0-9;]*[a-ln-z]|\x1b\][^\x07\x1b]*(\x07|\x1b\\\\)", b"", self.text[self.start:]))
        return "\n".join(x.rstrip() for x in s.display if x.strip())

    async def info(self):
        async with self.http.get("/api/s") as r:
            return next(s for s in await r.json() if s["id"] == self.sid)

    async def until(self, f, cap=60):
        end = time.monotonic() + cap
        while time.monotonic() < end:
            i = await self.info()
            if f(i):
                return i
            await asyncio.sleep(0.2)
        return None

    async def say(self, text):
        # Only a person types into agy's screen. Ours go the way the core sends them.
        if self.name == "agy":
            async with self.http.post("/api/do", json={"do": "queue", "id": self.sid, "text": text}) as r:
                assert r.status == 204, await r.text()
            return
        await self.ws.send_bytes(text.encode())
        await asyncio.sleep(1.5)
        await self.ws.send_bytes(b"\r")

    async def turn(self, text):
        await self.say(text)
        busy = await self.until(lambda i: i["doing"] == "working", 60 if self.name == "agy" else 20)
        done = await self.until(lambda i: i["doing"] == "idle" and not i["hosted"], 90)
        if self.name == "agy":  # its screen opens again
            await asyncio.sleep(8)
        return bool(busy and done)

    async def act(self, what):
        async with self.http.post(f"/api/s/{self.sid}/{what}") as r:
            return r.status, await r.text()


async def ready(p):
    await p.until(lambda i: i["quiet_s"] >= 4, 60)
    if p.name == "agy":  # drops what is typed while it checks its sign-in
        await p.until(lambda i: i["doing"] == "idle", 30)
        await asyncio.sleep(6)


async def live_state(http):
    async with http.ws_connect("/live") as ws:
        return await ws.receive_json(timeout=5)


def agy_quota_reason(state, sid, previous, now):
    # A wrong reply clears the queued prompt. It is a test failure even if quota
    # is low afterwards. Only consider the recall attempt we just enqueued.
    q = next((q for q in state["queue"] if q["session"] == sid and q["text"] == RECALL and q["n"] not in previous), None)
    if not q or q["sending"]:
        return None
    if q["failed"]:
        # The refusal comes from ACP through the delivery queue, not answer text.
        if re.search(r"\b(?:no quota|quota (?:is )?(?:exhausted|exceeded)|usage limit (?:reached|exceeded))\b", q["failed"], re.I):
            return q["failed"]
        return None
    usage = state["quota"].get("agy") or {}
    if not now - 900 <= usage.get("at", 0) <= now:
        return None
    for window in usage["windows"]:
        # Same scope and cutoff as quota::blocked_until.
        name = window["name"]
        if (" " not in name or name.startswith("Gemini")) and window["left"] < 0.5 and (window.get("reset") or 0) > now:
            return f"{name}: {window['left']}%"


async def check_recall(p, name, woke=True, detail=""):
    global UNCHECKED
    previous = set()
    if p.name == "agy":
        previous = {q["n"] for q in (await live_state(p.http))["queue"]}
        async with p.http.get("/api/memory") as response:
            await response.read()
    await p.turn(RECALL)
    await asyncio.sleep(2)
    screen = p.screen()
    if woke and p.name == "agy" and "TOCIRPA" not in screen:
        state = await live_state(p.http)
        reason = agy_quota_reason(state, p.sid, previous, time.time())
        if reason:
            UNCHECKED = True
            print(f"NOT CHECKED  {name}  利用枠切れ: {reason}")
            return
    check(name, woke and "TOCIRPA" in screen, detail or ("" if "TOCIRPA" in screen else screen))


def result_code():
    if not core.OK:
        return 1
    return 2 if UNCHECKED else 0


async def agent(http, core, name, cwd):
    async with http.post("/api/s", json={"kind": name, "cwd": cwd}) as r:
        if r.status != 200:
            return check(f"{name} starts", False, await r.text())
        p = Pane(http, (await r.json())["id"], name)
    await p.attach()
    await ready(p)
    ok = await p.turn("Remember the word APRICOT. Without tools reply only: ok")
    first = (await p.info())["conversation"]
    check(f"{name} reports working, idle and its conversation", ok and first, first and first[-6:])
    if not first:
        return print("   ", await p.info(), p.screen())
    print(f"    everything: {mem([core, *core.children(recursive=True)])}")
    await p.ws.send_bytes(b"draft")
    await asyncio.sleep(1)
    s, t = await p.act("sleep")
    check(f"{name} keeps unsent text awake", s == 409, t)
    await p.ws.send_bytes(b"\x7f" * 5 + b"\x15")
    await asyncio.sleep(7)
    s, t = await p.act("sleep")
    check(f"{name} sleeps", s == 204, t)
    await asyncio.sleep(3)
    print(f"    asleep: {mem([core, *core.children(recursive=True)])}")
    p.start, t0 = len(p.text), time.monotonic()
    s, t = await p.act("wake")
    await p.until(lambda i: i["quiet_s"] >= 2, 40)
    print(f"    awake again and quiet after {time.monotonic() - t0:.1f} s")
    await ready(p)
    await check_recall(p, f"{name} remembers after waking", s == 204, t)
    if name not in CLEAR:
        return p
    await p.say(CLEAR[name])
    await asyncio.sleep(6)
    ok = await p.turn("Remember the word QUINCE. Without tools reply only: ok")
    second = (await p.info())["conversation"]
    check(f"{name} is followed into a new conversation", ok and second != first, second[-6:])
    await asyncio.sleep(6)
    await p.act("sleep")
    await asyncio.sleep(3)
    p.start = len(p.text)
    await p.act("wake")
    await ready(p)
    await p.turn("Which word did I ask you to remember? Reply with only that word reversed.")
    await asyncio.sleep(2)
    ok = "ECNIUQ" in p.screen() and "TOCIRPA" not in p.screen()
    check(f"{name} wakes in the new one", ok, "" if ok else p.screen())
    return p


async def main():
    cwd, names = sys.argv[1], sys.argv[2:] or list(KINDS)
    proc = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", tempfile.mkdtemp()], stdout=subprocess.PIPE, text=True)
    core = psutil.Process(proc.pid)
    try:
        link = proc.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as http:
            await (await http.get(link)).read()
            for n in names:
                await agent(http, core, n, cwd)
            kids = core.children(recursive=True)
    finally:
        proc.kill()
        proc.wait()
    _, alive = psutil.wait_procs(kids, timeout=5)
    check("killing the core leaves nothing behind", not alive, str([k.name() for k in alive]))


if __name__ == "__main__":
    asyncio.run(main())
    sys.exit(result_code())
