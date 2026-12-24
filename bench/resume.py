"""Does Claude ask "from a summary or as it is?" on resuming, and can it be told not to?
A conversation of its own, with the thresholds set so low that any one counts as long.

    python bench/resume.py <trusted folder>
"""
import asyncio
import os
import subprocess
import sys
import tempfile

import aiohttp
from agents import BASE, PORT, ROOT, Pane, ready

LOW = {"CLAUDE_CODE_RESUME_TOKEN_THRESHOLD": "1", "CLAUDE_CODE_RESUME_THRESHOLD_MINUTES": "0"}


async def main():
    data = tempfile.mkdtemp()
    for env in ({}, LOW):
        p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data], stdout=subprocess.PIPE, text=True, env=os.environ | env)
        try:
            link = p.stdout.readline().strip()
            async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
                await (await h.get(link)).read()
                if not env:
                    async with h.post("/api/s", json={"kind": "claude", "cwd": sys.argv[1]}) as r:
                        sid = (await r.json())["id"]
                    pane = Pane(h, sid, "claude")
                    await pane.attach()
                    await ready(pane)
                    async with h.post("/api/do", json={"do": "queue", "id": sid, "text": "Reply with only the word PLUM."}) as r:
                        assert r.status == 204
                    print("answered:", bool(await pane.until(lambda i: i["conversation"] and i["doing"] == "working", 30) and await pane.until(lambda i: i["doing"] == "idle", 60)))
                else:
                    await h.post(f"/api/s/{sid}/wake", json={})
                    pane = Pane(h, sid, "claude")
                    await pane.attach()
                    await asyncio.sleep(9)
                    print("with low thresholds the screen says:\n" + pane.screen())
        finally:
            p.kill()
            p.wait()


asyncio.run(main())
