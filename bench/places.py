"""With one place left for sessions that agents start, the real Claude, Codex and agy take
turns: each starts once the one before it has done its task, which then sleeps.

    python bench/places.py <trusted folder>

A question of agy's own is only ever refused. It asks before it tells the answer to who
asked, so a refusal can be all there is to see of it.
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
from agents import PORT, BASE, ROOT
import core
from core import check


async def main():
    cwd = Path(sys.argv[1]).resolve()
    data = Path(tempfile.mkdtemp())
    # Three places are taken: a message waits there for tomorrow.
    held = [{"id": i, "project": 1, "kind": "claude", "cwd": str(cwd), "conversation": None, "spoken": False} for i in range(11, 14)]
    queue = [{"n": i + 10, "session": i, "text": "x", "at": int(time.time()) + 86400} for i in range(11, 14)]
    (data / "sessions.json").write_text(json.dumps({"next": 30, "projects": [{"id": 1, "name": cwd.name, "root": str(cwd), "hidden": False, "added": True}], "sessions": held, "queue": queue, "hired": [11, 12, 13]}), encoding="utf-8")
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", str(data)], stdout=subprocess.PIPE, text=True)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            live, now, began, over, most = await h.ws_connect("/live"), {}, {}, {}, 0

            async def watch():
                nonlocal most
                async for m in live:
                    now.update(m.json())
                    ours = [s for s in now["sessions"] if s["id"] > 30]
                    for s in ours:
                        began.setdefault(s["id"], time.monotonic())
                        if s["state"] == "asleep" and s["conversation"]:
                            over.setdefault(s["id"], time.monotonic())
                    most = max(most, sum(s["state"] == "live" for s in ours))

            task = asyncio.create_task(watch())
            async with h.post("/api/s", json={"kind": "agy", "cwd": str(cwd), "project": 1}) as r:
                boss = (await r.json())["id"]
            conf = json.loads((data / f"agy/{boss}/.agents/mcp_config.json").read_text())["mcpServers"]["utatane"]

            async def ask(kind):
                async with aiohttp.request("POST", conf["serverUrl"], headers=conf["headers"], json={"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "start_session", "arguments": {"kind": kind, "task": "Read the first line of README.md, then reply with only the word PLUM. Tell nobody else."}}}) as r:
                    return (await r.json())["result"]["content"][0]["text"]

            refused = []
            kinds = ["claude", "codex", "agy", "claude"]
            r = [await ask(k) for k in kinds]
            check("one starts and the others wait", "Started" in r[0] and all("waits in line" in x for x in r[1:]), r)
            end = time.monotonic() + 420
            mine = lambda: sorted(i for i in began if i != boss)
            while time.monotonic() < end and (now["wishes"] or len(mine()) < 4 or any(s["doing"] != "idle" for s in now["sessions"] if s["id"] == mine()[-1])):
                for s in now["sessions"]:
                    if s["ask"] and s["kind"] == "agy":
                        refused.append(s["ask"]["text"][:200])
                        async with h.post("/api/do", json={"do": "answer", "id": s["id"], "ask": s["ask"]["n"], "allow": False}):
                            pass
                await asyncio.sleep(0.5)
            await asyncio.sleep(3)
            check("each has its turn, in order", [next(s["kind"] for s in now["sessions"] if s["id"] == i) for i in mine()] == kinds, mine())
            for i, k in zip(mine(), kinds):
                s = next(s for s in now["sessions"] if s["id"] == i)
                async with h.get("/api/talk", params={"kind": k, "id": s["conversation"] or "x"}) as r:
                    whole = [(x["who"], x["text"][-200:]) for x in (await r.json())["items"]] if r.status == 200 else []
                said = [t for w, t in whole if w == "it"]
                asked = [q for q in now["queue"] if q["session"] == i]
                check(f"{k} did its task, once", (any("PLUM" in t for t in said) or k == "agy" and refused and any(w == "tool" and "README.md" in t for w, t in whole)) and not asked, (whole, refused if k == "agy" else "", f"{over[i] - began[i]:.0f} s until it slept" if i in over else "awake"))
            check("one slept before the next was there", all(over[a] <= began[b] + 1 for a, b in zip(mine(), mine()[1:]) if a in over) and len(over) >= 3, (began, over))
            check("no more than one of them ran at a time, beside who asked", most <= 2, most)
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
