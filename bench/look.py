"""One woken for a look goes back to sleep soon; one that was asked something stays.
Also that `/busy`, which the updater trusts, sees a turn. About five minutes.

    python bench/look.py <trusted folder>
"""
import asyncio
import subprocess
import sys
import tempfile
import time

import aiohttp
from agents import BASE, PORT, ROOT, Pane, ready
import core
from core import check


async def main():
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--low-mb", "0", "--data", tempfile.mkdtemp()], stdout=subprocess.PIPE, text=True)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()

            async def busy():
                async with aiohttp.ClientSession() as plain, plain.get(BASE + "/busy") as r:
                    return await r.text()

            panes = []
            for kind in ("claude", "agy"):
                async with h.post("/api/s", json={"kind": kind, "cwd": sys.argv[1]}) as r:
                    panes.append(Pane(h, (await r.json())["id"], kind))
                await panes[-1].attach()
                await ready(panes[-1])
            check("nobody is at work", await busy() == "0", await busy())
            await panes[0].say("Without tools, count from 1 to 40 in words, one per line.")
            await panes[0].until(lambda i: i["doing"] == "working", 20)
            check("a turn counts as work", await busy() == "1", await busy())
            await panes[0].until(lambda i: i["doing"] == "idle", 90)
            await panes[1].turn("Reply with only: ok")
            check("and its end does not", await busy() == "0", await busy())
            for x in panes:
                await x.until(lambda i: i["quiet_s"] > 6, 30)
                await x.ws.close()  # or somebody is still looking
                s, t = await x.act("sleep")
                await x.until(lambda i: i["state"] == "asleep", 20)
                # Refused while the old process is still ending.
                for _ in range(20):
                    s, t = await x.act("wake")
                    if s == 204:
                        break
                    await asyncio.sleep(0.5)
                check(f"{x.name} wakes", s == 204, t)
                x.text = b""
                await x.attach()
                await ready(x)
            await panes[1].turn("Reply with only: ok")
            for x in panes:
                await x.ws.close()
            t = time.monotonic()
            await panes[0].until(lambda i: i["state"] == "asleep", 170)
            states = [(await x.info())["state"] for x in panes]
            check("one only looked at sleeps after two minutes, the other stays", states == ["asleep", "live"] and time.monotonic() - t > 100, f"{time.monotonic() - t:.0f} s {states}")
    finally:
        p.kill()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
