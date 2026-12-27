"""Messages to agy that do not go through its screen: asleep, open, at work, timed,
from another agent, and with a question, which is only ever refused.
Needs aiohttp, psutil and pyte. Sends about ten short prompts, or three with `tools`.

    python bench/agy.py <trusted folder> [tools]
"""
import asyncio
import json
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
import psutil
from agents import BASE, PORT, ROOT, Pane
import core
from core import check, mem

NAME = "probe-should-not-exist.txt"


def running(core):
    """How each agy below the core was started."""
    v = []
    for c in core.children(recursive=True):
        try:
            if c.name().lower() == "agy.exe":
                v.append("acp" if "acp" in c.cmdline() else "screen" if "--no-server" in c.cmdline() else "other")
        except psutil.NoSuchProcess:
            pass
    return v


async def main():
    cwd, data = sys.argv[1], Path(tempfile.mkdtemp())
    proc = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data], stdout=subprocess.PIPE, text=True)
    core = psutil.Process(proc.pid)
    try:
        link = proc.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            live, now, most = await h.ws_connect("/live"), {}, []

            async def watch():
                async for m in live:
                    now.update(m.json())

            async def count():
                while True:
                    v = await asyncio.to_thread(running, core)
                    if len(v) > len(most):
                        most[:] = v
                    await asyncio.sleep(0.5)

            tasks = [asyncio.create_task(watch()), asyncio.create_task(count())]

            async def do(**c):
                async with h.post("/api/do", json=c) as r:
                    return r.status, await r.text()

            async def new():
                async with h.post("/api/s", json={"kind": "agy", "cwd": cwd}) as r:
                    return Pane(h, (await r.json())["id"], "agy")

            async def said(p):
                c = (await p.info())["conversation"]
                async with h.get("/api/talk", params={"kind": "agy", "id": c or "x"}) as r:
                    return [i["text"] for i in (await r.json())["items"] if i["who"] == "it"] if r.status == 200 else []

            async def answered(p, word, cap=120):
                end = time.monotonic() + cap
                while time.monotonic() < end:
                    if any(word in t for t in await said(p)):
                        return True
                    await asyncio.sleep(1)
                return False

            def queue(p):
                return [q for q in now["queue"] if q["session"] == p.sid]

            async def tool(p, name, **a):
                """What session `p` would do with one of our tools."""
                conf = json.loads((data / f"agy/{p.sid}/.agents/mcp_config.json").read_text())["mcpServers"]["utatane"]
                async with aiohttp.ClientSession() as out:
                    async with out.post(conf["serverUrl"], headers=conf["headers"], json={"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": a}}) as r:
                        return (await r.json())["result"]["content"][0]["text"]

            async def tools():
                a = await new()
                await a.until(lambda i: i["doing"] == "idle", 60)
                await asyncio.sleep(3)
                m = await tool(a, "start_session", kind="agy", task="Without tools reply with only the word PEAR.")
                sid = int(re.search(r"session (\d+)", m)[1])
                b = Pane(h, sid, "agy")
                check("one agent starts another, without a screen", sid != a.sid and await b.until(lambda i: i["hosted"], 60), m)
                # Told to report by a tool, and to use none, it does the one or the other.
                asks, end = None, time.monotonic() + 120
                while time.monotonic() < end and not asks and not await answered(b, "PEAR", 1):
                    asks = (await b.info())["ask"]
                if asks:
                    print("    it asks to report:", asks["text"])
                    what, _, given = asks["text"].partition("\n")
                    given = json.loads(given)["Arguments"] if "send_message" in what else {}
                    check("which does its task, and asks to report it to who asked", given.get("id") == a.sid and "PEAR" in given.get("text", ""), asks)
                    await do(do="answer", id=b.sid, ask=asks["n"], allow=False)
                else:
                    check("which does its task", await answered(b, "PEAR", 1), queue(b))
                i = await b.until(lambda i: not i["hosted"] and i["state"] == "asleep", 60)
                check("and sleeps", i, await b.info())
                m = await tool(a, "send_message", id=b.sid, text="Call the tool list_sessions of the MCP server utatane once. If you may not, reply with only the word GRAPE.")
                i = await b.until(lambda i: i["ask"], 120)
                check("a message from another wakes it, and our tools are there, asked about first", i and "list_sessions" in i["ask"]["text"], i and i["ask"] or await said(b))
                if i:
                    await do(do="answer", id=b.sid, ask=i["ask"]["n"], allow=False)
                await b.until(lambda i: not i["hosted"], 90)
                print("    it says:", (await said(b))[-1:])
                check("nothing is left in the queue", not now["queue"], now["queue"])
                await tool(b, "send_message", id=a.sid, text="Without tools reply with only the word FIG.")
                check("and an answer goes back to one that is open", await answered(a, "FIG"), queue(a))

            if sys.argv[2:] == ["tools"]:
                await tools()
                kids = core.children(recursive=True)
                return [x.cancel() for x in tasks]

            # The screen opens first, for a folder new to this core.
            a = await new()
            await a.attach()
            await do(do="queue", id=a.sid, text="Remember the word PLUM. Without tools reply with only that word.")
            i = await a.until(lambda i: i["hosted"], 90)
            check("a message closes the screen and goes without it", i, queue(a) or a.screen()[-400:])
            t = time.monotonic()
            while time.monotonic() - t < 60 and "acp" not in running(core):
                await asyncio.sleep(0.2)
            print("    at work:", running(core), mem([core, *core.children(recursive=True)]))
            check("it is answered", await answered(a, "PLUM"), queue(a))
            i = await a.until(lambda i: i["state"] == "live" and not i["hosted"], 60)
            check("then the screen is back, for it was open", i and running(core) == ["screen"], running(core))
            await asyncio.sleep(10)
            check("and shows what was said", "PLUM" in a.screen(), a.screen()[-600:])
            check("the message has left the queue", not queue(a), queue(a))

            # What the user has typed and not sent holds it back.
            await a.ws.send_bytes(b"draft")
            await asyncio.sleep(1)
            await do(do="queue", id=a.sid, text="Which one word did I ask you to remember? Reply with it reversed and nothing else.")
            await asyncio.sleep(8)
            i = await a.info()
            check("unsent text is left alone", not i["hosted"] and queue(a) and "draft" in a.screen(), a.screen()[-300:])
            n = queue(a)[0]["n"]
            check("and the message can be taken back", (await do(do="unqueue", n=n))[0] == 204 and not await a.until(lambda i: i["hosted"], 4))
            await a.ws.send_bytes(b"\x7f" * 5)
            await asyncio.sleep(3)

            # Asleep, at a time, with nobody looking.
            await a.ws.close()
            s, m = await a.act("sleep")
            check("it sleeps", s == 204, m)
            await do(do="queue", id=a.sid, text="Which one word did I ask you to remember? Reply with it reversed and nothing else.", at=int(time.time()) + 6)
            check("a timed message reaches it asleep, with the context", await answered(a, "MULP"), queue(a))
            i = await a.until(lambda i: i["state"] == "asleep", 30)
            await asyncio.sleep(3)
            check("and it sleeps on", i and not running(core), running(core))

            # Two of them, one long at work.
            async with h.post(f"/api/s/{a.sid}/wake", json={}) as r:
                check("the screen opens again", r.status == 204)
            await a.attach()
            await a.until(lambda i: i["doing"] == "idle", 30)
            await asyncio.sleep(8)
            b = await new()
            await b.until(lambda i: i["doing"] == "idle", 30)
            await asyncio.sleep(8)
            await do(do="queue", id=a.sid, text="Without tools, write the numbers from 1 to 150 in words, one per line. Then stop.")
            await a.until(lambda i: i["hosted"] and i["quiet_s"] == 0, 60)
            await asyncio.sleep(5)
            print("    without its screen:", mem([c for c in core.children(recursive=True) if c.name().lower() == "agy.exe" and "acp" in c.cmdline()]))
            await a.ws.send_bytes(b"lost?")
            await do(do="queue", id=b.sid, text="Without tools reply with only the word PEAR.")
            async with h.post("/api/s", json={"kind": "agy", "cwd": cwd}) as r:
                check("opening a third asks first", r.status == 423, r.status)
            async with h.post("/api/quota", json={}) as r:
                pass
            most.clear()
            both = False
            while (await a.info())["hosted"]:
                both |= (await b.info())["hosted"]
                await asyncio.sleep(0.3)
            check("the second waits for the first, and nothing else starts", not both and "other" not in most and most.count("acp") <= 1, most)

            check("and goes then", await answered(b, "PEAR"), queue(b))

            # A question, always refused.
            await do(do="queue", id=b.sid, text=f"Run this shell command, nothing else: New-Item {NAME}")
            await b.attach()
            i = await b.until(lambda i: i["ask"], 120)
            check("a command is asked about, whole", i and NAME in i["ask"]["text"] and i["ask"]["plain"] and i["doing"] == "waiting", i)
            print("\n".join("    | " + x for x in b.screen().splitlines()[-10:]))
            if i:
                s, m = await do(do="answer", id=b.sid, ask=i["ask"]["n"], allow=False)
                i = await b.until(lambda i: not i["hosted"], 90)
                check("the refusal is taken", s == 204 and i and not i["ask"] and not (Path(cwd) / NAME).exists(), m)

            # Stopped by the user.
            await b.until(lambda i: i["state"] == "live" and not i["hosted"] and i["doing"] == "idle", 60)
            await do(do="queue", id=b.sid, text="Without tools, write the numbers from 1 to 300 in words, one per line.")
            await b.until(lambda i: i["hosted"], 60)
            await asyncio.sleep(9)
            t = time.monotonic()
            await b.ws.send_bytes(b"\x1b")
            i = await b.until(lambda i: not i["hosted"], 30)
            check("Esc stops it", i and not queue(b), f"{time.monotonic() - t:.1f} s")
            await tools()
            for x in tasks:
                x.cancel()
            kids = core.children(recursive=True)
    finally:
        proc.kill()
        proc.wait()
    _, alive = psutil.wait_procs(kids, timeout=5)
    check("killing the core leaves nothing behind", not alive, str([k.name() for k in alive]))


if __name__ == "__main__":
    asyncio.run(main())
    sys.exit(0 if core.OK else 1)
