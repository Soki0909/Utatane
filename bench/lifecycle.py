"""Crashes, restarts and automatic hibernation with the real CLIs.

    python bench/lifecycle.py <trusted folder>
"""
import asyncio
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
import psutil
from agents import BASE, PORT, ROOT, Pane, ready
import core
from core import check, mem

ASK = "Which word did I ask you to remember? Reply with only that word reversed."


def launch(data, *more):
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data, *more], stdout=subprocess.PIPE, text=True)
    return p, p.stdout.readline().strip()


def servers(core):
    found = []
    for c in core.children(recursive=True):
        try:
            if c.name() == "codex.exe" and "app-server" in c.cmdline():
                found.append(c)
        except psutil.NoSuchProcess:
            pass
    return found


async def recall(p):
    await p.turn(ASK)
    await asyncio.sleep(2)
    ok = "TOCIRPA" in p.screen()
    return ok, "" if ok else p.screen()


async def main():
    cwd, data = sys.argv[1], tempfile.mkdtemp()
    proc, link = launch(data)
    try:
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as http:
            await (await http.get(link)).read()

            async def new(kind):
                async with http.post("/api/s", json={"kind": kind, "cwd": cwd}) as r:
                    p = Pane(http, (await r.json())["id"], kind)
                await p.attach()
                return p

            panes = [await new(k) for k in ("claude", "codex", "agy")]
            silent = await new("codex")
            for p in panes:
                await ready(p)
                check(f"{p.name} answers", await p.turn("Remember the word APRICOT. Without tools reply only: ok"))
            ids = [(await p.info())["conversation"] for p in panes]
            check("two codex screens are told apart", len({*ids, (await silent.info())["conversation"]}) == 4)

            core = psutil.Process(proc.pid)
            servers(core)[0].kill()
            await asyncio.sleep(12)
            check("a dead codex server comes back", len(servers(core)) == 1)
            check("and its screen remembers", *await recall(panes[1]))

            kids = core.children(recursive=True)
            proc.kill()
            proc.wait()
            _, alive = psutil.wait_procs(kids, timeout=5)
            check("a dead core leaves nothing behind", not alive)

            proc, link2 = launch(data, "--idle-s", "20")
            core = psutil.Process(proc.pid)
            check("the link and sign-in survive", link2 == link)
            async with http.get("/api/s") as r:
                now = {s["id"]: s for s in await r.json()}
            check("every conversation is listed, asleep", [now[p.sid]["conversation"] for p in panes] == ids and all(s["state"] == "asleep" for s in now.values()))
            print(f"    all asleep: {mem([core, *core.children(recursive=True)])}")
            for p in panes:
                p.text = b""
                s, t = await p.act("wake")
                await p.attach()
                await ready(p)
                check(f"{p.name} remembers after the restart", *await recall(p))
            silent.text = b""
            await silent.act("wake")
            await silent.attach()
            await ready(silent)
            check("a codex that never spoke opens afresh", (await silent.info())["state"] == "live" and "Error" not in silent.screen(), silent.screen()[-200:])

            await panes[0].say("/clear")
            check("/clear is noticed before the next prompt", await panes[0].until(lambda i: i["conversation"] != ids[0], 15))
            await asyncio.sleep(30)
            check("a watched conversation stays awake", all([(await p.info())["state"] == "live" for p in panes]))
            for p in [*panes, silent]:
                await p.ws.close()
            t0 = time.monotonic()
            for p in [*panes, silent]:
                await p.until(lambda i: i["state"] == "asleep", 60)
            states = [(await p.info())["state"] for p in [*panes, silent]]
            check("unwatched ones go to sleep", states == ["asleep"] * 4 and time.monotonic() - t0 > 18, f"{time.monotonic() - t0:.0f} s {states}")

            p = panes[1]
            p.text = b""
            await p.act("wake")
            await p.attach()
            await ready(p)
            await p.say("Without tools, count from 1 to 3000 in words, one per line.")
            await p.until(lambda i: i["doing"] == "working", 20)
            await asyncio.sleep(3)
            await p.act("close")
            end = time.monotonic() + 100
            while time.monotonic() < end and servers(core):
                await asyncio.sleep(1)
            check("closing a working codex ends its work and then the server", not servers(core), f"{100 - end + time.monotonic():.0f} s")
            print(f"    at rest: {mem([core, *core.children(recursive=True)])}")
            saved = json.loads((Path(data) / "sessions.json").read_text())
            check("a closed one is forgotten", p.sid not in [s["id"] for s in saved["sessions"]])
    finally:
        proc.kill()
        proc.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
