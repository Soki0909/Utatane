"""Queued messages, limits, and the tools agents get, with the real CLIs.
Needs aiohttp, psutil and pyte.

    python bench/work.py <trusted folder>

Sends a few short prompts.
"""
import asyncio
import http.server
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import aiohttp
import psutil
from agents import BASE, PORT, ROOT
import core
from core import check

KINDS = ("claude", "codex", "agy")


async def main():
    cwd = sys.argv[1]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        other = Path(tmp) / "other"
        other.mkdir()
        core = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", str(Path(tmp) / "d")], stdout=subprocess.PIPE, text=True)
        try:
            link = core.stdout.readline().strip()
            async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
                await (await h.get(link)).read()
                live = await h.ws_connect("/live")
                now = {}

                async def watch():
                    async for m in live:
                        now.update(m.json())

                asyncio.create_task(watch())

                async def do(**c):
                    async with h.post("/api/do", json=c) as r:
                        return r.status, await r.text()

                async def until(f, cap=90):
                    end = time.monotonic() + cap
                    while time.monotonic() < end:
                        if now and f():
                            return True
                        await asyncio.sleep(0.2)
                    return False

                async def said(sid):
                    s = next(s for s in now["sessions"] if s["id"] == sid)
                    async with h.get("/api/talk", params={"kind": s["kind"], "id": s["conversation"] or "x"}) as r:
                        return [(i["who"], i["text"]) for i in (await r.json())["items"]] if r.status == 200 else []

                async def answered(sid, word, cap=90):
                    end = time.monotonic() + cap
                    while time.monotonic() < end:
                        if any(w == "it" and word in t for w, t in await said(sid)):
                            return True
                        await asyncio.sleep(1)
                    return False

                ids = {}
                for k in KINDS:
                    async with h.post("/api/s", json={"kind": k, "cwd": cwd}) as r:
                        ids[k] = (await r.json())["id"]
                for k, i in ids.items():
                    assert (await do(do="queue", id=i, text="Reply with only the word PLUM."))[0] == 204
                for k, i in ids.items():
                    check(f"{k}: a message queued at once arrives", await answered(i, "PLUM"))
                check("and leaves the queue", await until(lambda: not now["queue"], 20), now["queue"])
                for k, i in ids.items():
                    print(k, "limits:", [(w["name"], w["left"], bool(w["reset"])) for w in now["quota"].get(k, {}).get("windows", [])])
                check("Claude and Codex report their limits", all(now["quota"].get(k, {}).get("windows") for k in ("claude", "codex")))
                async with h.post("/api/quota", json={}) as r:
                    check("asking again works", r.status == 204)
                check("agy reports its limits", await until(lambda: now["quota"].get("agy"), 40))

                st, m = await do(do="queue", id=ids["claude"], text="x", at=int(time.time()) - 60)
                check("a time in the past is refused", st == 409, m)
                st, m = await do(do="queue", id=ids["claude"], text="x", after_limit=True)
                q = next(iter(now["queue"]), None) if await until(lambda: now["queue"], 5) else None
                check("after the limit means a time to come", st == 204 and q and q["at"] > time.time() + 30, f"in {(q['at'] - time.time()) / 60:.0f} min" if q else m)
                await do(do="unqueue", n=q["n"])
                for k, i in ids.items():
                    await do(do="queue", id=i, text="Which one word did I ask you for? Reply with it reversed and nothing else.", at=int(time.time()) + 12)
                for k, i in ids.items():
                    check(f"{k}: a timed message restarts it and arrives with the context", await answered(i, "MULP", 120))

                # The tools, called by the agents themselves.
                class Quiet(http.server.BaseHTTPRequestHandler):
                    def do_GET(self):
                        self.send_response(200)
                        self.end_headers()
                        self.wfile.write(b"papaya")

                    def log_message(self, *a):
                        pass

                web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Quiet)
                threading.Thread(target=web.serve_forever, daemon=True).start()
                port = web.server_port
                await do(do="queue", id=ids["claude"], text=f"Use the utatane tool send_message to tell session {ids['codex']}: Reply with only the word PEAR. Then use the utatane tool share_local for port {port}. Then stop.")
                check("Claude reaches Codex", await answered(ids["codex"], "PEAR", 120))
                check("and shares a port", await until(lambda: now["shares"], 60))
                if now["shares"]:
                    url = now["shares"][0]["url"]
                    async with aiohttp.ClientSession() as out:
                        async with out.get(url) as r:
                            check("which opens through the tailnet", await r.text() == "papaya")
                await until(lambda: all(s["doing"] != "working" for s in now["sessions"]), 60)
                await do(do="queue", id=ids["codex"], text=f"Use the utatane tool send_message to tell session {ids['claude']}: Reply with only the word GRAPE. Then stop.")
                check("Codex reaches Claude", await answered(ids["claude"], "GRAPE", 120))
                check("no one was asked for permission", not any(s["ask"] for s in now["sessions"]), [s["ask"] for s in now["sessions"] if s["ask"]])

                await do(do="add_project", root=str(other))
                theirs = lambda: [s for s in now["sessions"] if s["project"] == next(p["id"] for p in now["projects"] if p["name"] == "other")]
                await until(lambda: all(s["doing"] != "working" for s in now["sessions"]), 60)
                await do(do="queue", id=ids["claude"], text="Use the utatane tool start_session with project 'other' and task 'say hi'. Then stop.")
                check("a session starts in another Project, with no one asked", await until(lambda: len(theirs()) == 1, 90))
                await until(lambda: all(s["doing"] != "working" for s in now["sessions"]), 60)
                check("and only one", len(theirs()) == 1, theirs())
                async with h.post(f"/api/s/{ids['claude']}/close", json={}) as r:
                    pass
                check("a share closes with its session", await until(lambda: not now["shares"], 30))
                web.shutdown()
        finally:
            for c in psutil.Process(core.pid).children(recursive=True):
                try:
                    c.kill()
                except psutil.NoSuchProcess:
                    pass
            core.kill()
            core.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
