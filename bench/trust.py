"""A message for an agent in a folder never seen before must not answer the question
whether to trust it. Asks nothing of any model unless that fails.

    python bench/trust.py
"""
import asyncio
import subprocess
import tempfile
import time
from pathlib import Path

import aiohttp
from agents import BASE, PORT, ROOT, Pane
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
            for k in ("claude", "codex", "agy"):
                (tmp / k).mkdir()
                async with h.post("/api/s", json={"kind": k, "cwd": str(tmp / k)}) as r:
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
                trust = next((t for t in ("do you trust", "trust this folder", "trust the") if t in q.screen().lower()), None)
                check(f"{k}: " + ("the question is left to the user" if trust else "no question was asked"), bool(left) and trust in q.screen().lower() if trust else True, left)
                if not trust:
                    print(q.screen()[-500:])
    finally:
        p.kill()
        p.wait()


asyncio.run(main())
