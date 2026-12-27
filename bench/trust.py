"""A message for an agent in a folder never seen before must not answer the question
whether to trust it: the message waits, and the user is told. Asks nothing of any
model unless that fails.

    python bench/trust.py [--consent] [claude codex agy]

--consent adds a folder for Codex as a Project and agrees to its trust, so Codex gets
one short prompt. A folder not added must still ask. `startup.py` tests the rest.
"""
import asyncio
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
from agents import BASE, PORT, ROOT, Pane
import core
from core import check


async def main():
    tmp = Path(tempfile.mkdtemp())
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", str(tmp / "data")], stdout=subprocess.PIPE, text=True)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            live = await h.ws_connect("/live")
            panes = {}
            consent = "--consent" in sys.argv
            kinds = [k for k in sys.argv[1:] if k != "--consent"] or ["claude", "codex", "agy"]
            if consent:
                (tmp / "added").mkdir()
                await h.post("/api/do", json={"do": "add_project", "root": str(tmp / "added")})
                await h.post("/api/options", json={"consent": True, "status_line": True, "args": {}})
            for k in kinds + ["added"] * consent:
                (tmp / k).mkdir(exist_ok=True)
                async with h.post("/api/s", json={"kind": "codex" if k == "added" else k, "cwd": str(tmp / k)}) as r:
                    sid = (await r.json())["id"]
                panes[k] = Pane(h, sid, k)
                await panes[k].attach()
                await h.post("/api/do", json={"do": "queue", "id": sid, "text": "Reply with only the word PLUM."})
            now, end = {}, time.monotonic() + 80
            while time.monotonic() < end:
                try:
                    now = await asyncio.wait_for(live.receive_json(), 5)
                except asyncio.TimeoutError:
                    pass
            for k, q in panes.items():
                left = [x["failed"] for x in now["queue"] if x["session"] == q.sid]
                told = next(s for s in now["sessions"] if s["id"] == q.sid)
                if k == "added":
                    check("codex: an added folder starts and gets the message", not left and told["answered"] and "PLUM" in q.screen(), q.screen()[-300:])
                    continue
                trust = next((t for t in ("do you trust", "trust this folder", "trust the") if t in q.screen().lower()), None)
                check(f"{k}: " + ("the question is left to the user" if trust else "no question was asked"), trust in q.screen().lower() if trust else True, left)
                if trust:
                    check(f"{k}: the message waits and the user is told", left == [None] and told["doing"] == "waiting" and told["ask"], told["ask"])
                if not trust:
                    print(q.screen()[-500:])
    finally:
        p.kill()
        p.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
