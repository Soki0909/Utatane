"""Agents working across Projects, with the real CLIs: one asks for a session in another
Project, which waits for a place first, hears from it, and reads it, also while it sleeps.
Then two of them look at what waits to be sent, and cancel one each.

    python bench/across.py <trusted folder>

Claude belongs to a second Project but works in that same folder: elsewhere the CLIs would
ask whether to trust it. Sends a few short prompts. Nothing is written there, and no
question is answered.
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
from agents import BASE, PORT, ROOT
from core import check
import core


async def main():
    cwd = Path(sys.argv[1]).resolve()
    inner = next(d for d in sorted(cwd.iterdir()) if d.is_dir() and not d.name.startswith("."))
    data = Path(tempfile.mkdtemp())
    # Four that agents started take every place: they sleep, and a message waits for tomorrow.
    held = [{"id": i, "project": 1, "kind": "claude", "cwd": str(cwd), "conversation": None, "spoken": False} for i in range(11, 15)]
    queue = [{"n": i + 10, "session": i, "text": "x", "at": int(time.time()) + 86400} for i in range(11, 15)]
    (data / "sessions.json").write_text(json.dumps({"next": 30, "projects": [{"id": 1, "name": cwd.name, "root": str(cwd), "hidden": False, "added": True}], "sessions": held, "queue": queue, "hired": [11, 12, 13, 14]}), encoding="utf-8")
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", str(data)], stdout=subprocess.PIPE, text=True)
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

            async def until(f, cap=120):
                end = time.monotonic() + cap
                while time.monotonic() < end:
                    if now and f():
                        return True
                    await asyncio.sleep(0.2)
                return False

            of = lambda i: next(s for s in now["sessions"] if s["id"] == i)

            async def said(i):
                s = of(i)
                async with h.get("/api/talk", params={"kind": s["kind"], "id": s["conversation"] or "x"}) as r:
                    return [(x["who"], x["text"]) for x in (await r.json())["items"]] if r.status == 200 else []

            async def hears(i, who, word, cap=150):
                end = time.monotonic() + cap
                while time.monotonic() < end:
                    if any(w == who and word in t for w, t in await said(i)):
                        return True
                    await asyncio.sleep(1)
                return False

            async def start(kind, project):
                async with h.post("/api/s", json={"kind": kind, "cwd": str(cwd), "project": project}) as r:
                    return (await r.json())["id"]

            rest = lambda: until(lambda: len(now["queue"]) == 3 and all(s["doing"] != "working" for s in now["sessions"]))
            await do(do="add_project", root=str(inner))
            await until(lambda: len(now["projects"]) == 2)
            first, second = (next(p["id"] for p in now["projects"] if p["name"] == d.name) for d in (cwd, inner))
            c, a = await start("claude", second), await start("agy", first)
            await do(do="queue", id=a, text="Reply with only the word LIME.")
            await do(do="queue", id=c, text=f"Use the utatane tool start_session with project '{cwd.name}', kind 'codex' and this task: Send the one word PLUM to who asked, with the utatane tool send_message. Use no other tool. Then stop. After calling it, stop.")
            check("Claude asks for Codex in another Project, which waits for a place", await until(lambda: now["wishes"]) and now["wishes"][0]["by"] == c)
            await until(lambda: of(c)["doing"] == "idle")
            await asyncio.sleep(3)
            check("once, and nothing starts", len(now["wishes"]) == 1 and not any(s["kind"] == "codex" for s in now["sessions"]), (await said(c))[-1:])
            await do(do="unqueue", n=21)
            check("with a place it starts by itself", await until(lambda: any(s["kind"] == "codex" for s in now["sessions"]) and not now["wishes"]))
            x = next(s["id"] for s in now["sessions"] if s["kind"] == "codex")
            check("which is that Project", of(x)["project"] == first != of(c)["project"])
            check("Claude is told", await hears(c, "you", f"セッション #{x} として始めました"))
            told = "からの連絡]\nPLUM"
            check("Codex does it and tells Claude", await hears(c, "you", told), (await said(c))[-3:])
            check("agy answers", await hears(a, "it", "LIME"))
            await rest()
            await do(do="queue", id=x, text=f"Use the utatane tool read_session with id {c}. It names a session kind that agent was told to start. Reply with that word in upper case, and nothing else.")
            check("Codex reads Claude in another Project", await hears(x, "it", "CODEX"))
            await do(do="queue", id=c, text=f"Use the utatane tool read_session with id {a}. Reply with the last word that agent said, spelled backwards in upper case, and nothing else.")
            check("Claude reads agy there", await hears(c, "it", "EMIL"), (await said(c))[-2:])
            await rest()
            async with h.post(f"/api/s/{x}/sleep", json={}) as r:
                assert r.status < 300, await r.text()
            await until(lambda: of(x)["state"] == "asleep")
            await do(do="queue", id=c, text=f"Use the utatane tool read_session with id {x}. Reply with the last word that agent said, spelled backwards in upper case, and nothing else.")
            check("Claude reads Codex as it sleeps", await hears(c, "it", "XEDOC"), (await said(c))[-2:])
            check("which goes on sleeping", of(x)["state"] == "asleep")
            for i, to, name in ((c, 13, "Claude"), (x, 14, "Codex")):
                await do(do="queue", id=i, text=f"One message that waits in utatane to be sent to session {to} is no longer wanted. Find it and cancel it. Cancel nothing else. Then stop.")
                check(f"{name} finds a message that waits and cancels it, and no other", await until(lambda: any(g["n"] == to + 10 and g["who"].startswith(f"#{i} ") for g in now["gone"])) and all(q["session"] != to for q in now["queue"]), [(g["n"], g["who"]) for g in now["gone"]])
            await until(lambda: all(s["doing"] != "working" for s in now["sessions"]))
            check("the third still waits", [q["n"] for q in now["queue"]] == [22] and len(now["gone"]) == 2, now["queue"])
            check("no one was asked, and nothing started twice", not any(s["ask"] for s in now["sessions"]) and len(now["sessions"]) == 7, [s["ask"] for s in now["sessions"]])
            task.cancel()
    finally:
        for k in psutil.Process(p.pid).children(recursive=True):
            try:
                k.kill()
            except psutil.NoSuchProcess:
                pass
        p.kill()
        p.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
