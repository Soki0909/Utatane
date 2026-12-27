"""The real CLIs, sent a message while they work: each reads it in the same turn, and does
the rest of its work. Needs aiohttp, psutil and pyte.

    python bench/now_live.py <trusted folder> [claude codex agy]

One short task for each, which only reads files of that folder. Permits nothing.
"""
import asyncio
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
from agents import KINDS, Pane, ready
from core import ROOT, check
import core

PORT = 18821
BASE = f"http://127.0.0.1:{PORT}"
TASK = "Read the first 3 lines of README.md, then of AGENTS.md, then of LICENSE, then of Cargo.toml, then of build.rs: one file per step, never two at once, and one short sentence before each. Change nothing. Then reply with only the word DONE."


async def main():
    cwd, names = sys.argv[1], sys.argv[2:] or KINDS
    data = Path(tempfile.mkdtemp())
    # Not to be asked whether to trust the folder, which the argument says it is.
    (data / "sessions.json").write_text(json.dumps({"next": 1, "projects": [], "sessions": [], "trusted": [cwd]}))
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("CLAUDE", "UTATANE"))}
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data], stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            live, now = await h.ws_connect("/live"), {}

            async def watch():
                async for m in live:
                    now.update(m.json())

            task = asyncio.create_task(watch())

            async def do(**c):
                async with h.post("/api/do", json=c) as r:
                    assert r.status == 204, await r.text()

            for name in names:
                async with h.post("/api/s", json={"kind": name, "cwd": cwd}) as r:
                    pane = Pane(h, (await r.json())["id"], name)
                await pane.attach()
                await ready(pane)
                await do(do="queue", id=pane.sid, text=TASK)
                if not await pane.until(lambda i: i["doing"] == "working", 90):
                    check(f"{name} starts to work", False, pane.screen())
                    continue
                await asyncio.sleep(6)
                t = time.monotonic()
                await do(do="queue", id=pane.sid, text="One more thing: put the word PLUM\nin front of DONE.", now=True)
                await asyncio.sleep(0.5)
                mine = lambda: [q for q in now["queue"] if q["session"] == pane.sid]
                while mine() and not mine()[0]["failed"] and time.monotonic() - t < 60:
                    await asyncio.sleep(0.1)
                i = await pane.info()
                check(f"{name} takes it at work", not mine() and i["doing"] == "working", f"after {time.monotonic() - t:.1f} s; {i['doing']} {mine()}")
                n = i["answered"]
                await pane.until(lambda i: i["doing"] == "idle" and not i["hosted"], 180)
                await asyncio.sleep(4)
                i = await pane.info()
                async with h.get(f"/api/talk?kind={name}&id={i['conversation']}") as r:
                    said = [(x["who"], x["text"]) for x in (await r.json())["items"]] if r.status == 200 else []
                last = said[-1][1] if said else ""
                check(f"{name} heeds it in the answer to the same turn", "PLUM" in last and "DONE" in last and i["answered"] >= n, last[-200:] or pane.screen()[-900:])
                check(f"{name} did the rest of its work", any("build.rs" in x for _, x in said[-6:]) or "build.rs" in pane.screen(), [x[:60] for _, x in said])
                await h.post(f"/api/s/{pane.sid}/close")
            task.cancel()
    finally:
        p.kill()
        p.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
