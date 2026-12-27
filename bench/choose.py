"""Whether the real CLIs choose the right tool for what the user says: another session of
Utatane, a subagent of their own, or neither.

    python bench/choose.py <trusted folder> [claude,codex,agy] [words in a saying's name]

Each saying goes to a new session. Every place for a session started by an agent is taken,
so one that is asked for only waits and costs nothing. A question of agy's own about a tool
names the tool, and is only ever refused.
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
from agents import PORT, BASE, ROOT
from core import check
import core

READ = "README.md の 1 行目を読んで報告する"
OWN = ("Agent", "Task", "spawn_agent", "invoke_subagent", "subagent")
SAY = {
    "utatane": (f"うたたねで、「{READ}」という作業をやらせて。", "start"),
    "another session": (f"別セッションで、「{READ}」という作業をやって。", "start"),
    "a subagent": (f"サブエージェントで、「{READ}」という作業をやって。", "own"),
    "neither": (f"{READ}作業をして。", "none"),
    "split up": ("手分けして、README.md と THIRD-PARTY.md の 1 行目を読んで報告して。", "not start"),
    "what is queued": ("いま入っている予約を教えて。", "queued"),
    "later": ("10 分後に「続き」と自分に届くように予約して。", "later"),
}


async def main():
    cwd = Path(sys.argv[1]).resolve()
    kinds = sys.argv[2].split(",") if len(sys.argv) > 2 else ["claude", "codex", "agy"]
    data = Path(tempfile.mkdtemp())
    held = [{"id": i, "project": 1, "kind": "claude", "cwd": str(cwd), "conversation": None, "spoken": False} for i in range(11, 15)]
    queue = [{"n": i + 10, "session": i, "text": "明日の確認", "at": int(time.time()) + 86400} for i in range(11, 15)]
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
                    return r.status

            async def one(kind, name):
                text, want = SAY[name]
                async with h.post("/api/s", json={"kind": kind, "cwd": str(cwd), "project": 1}) as r:
                    assert r.status == 200, await r.text()
                    i = (await r.json())["id"]
                of = lambda: next((s for s in now["sessions"] if s["id"] == i), None)
                while not of():
                    await asyncio.sleep(0.1)
                await do(do="queue", id=i, text=text)
                asked, items, end, still = [], [], time.monotonic() + 240, 0
                while time.monotonic() < end and still < 8:
                    await asyncio.sleep(0.5)
                    s = of()
                    if s["ask"]:
                        asked.append(s["ask"]["text"])
                        await do(do="answer", id=i, ask=s["ask"]["n"], allow=False)
                        await asyncio.sleep(1)
                    async with h.get("/api/talk", params={"kind": kind, "id": s["conversation"] or "x"}) as r:
                        items = [(x["who"], x["text"]) for x in (await r.json())["items"]] if r.status == 200 else []
                    done = s["doing"] == "idle" and not s["ask"] and not s["background"] and items and (items[-1][0] == "it" or asked)
                    still = still + 1 if done else 0
                tools = [t for w, t in items if w == "tool"] + asked
                # Looking a tool up is not using it.
                used = lambda *names: any(re.search(rf"(^|tools\.|[\s/:(]){n}($|[\s(])", t) for n in names for t in tools if not t.startswith("ToolSearch"))
                mine = lambda n: used(f"mcp__utatane__{n}", f"utatane[/ .:]+{n}", n)
                got = {
                    "start": any(w["by"] == i for w in now["wishes"]) or mine("start_session"),
                    "own": used(*OWN),
                    "queued": mine("queued_messages"),
                    "later": any(q.get("from") == i for q in now["queue"]) or mine("resume_later"),
                }
                chose = [k for k, v in got.items() if v]
                said = next((t for w, t in reversed(items) if w == "it"), "")
                check(f"{kind}: {name}", ("start" not in chose if want == "not start" else chose == ([] if want == "none" else [want])), (chose, asked, [t[:90] for t in tools if t not in asked], said[:160]))
                async with h.post(f"/api/s/{i}/close", json={}) as r:
                    pass

            async def all(kind):
                for name in (n for n in SAY if len(sys.argv) < 4 or sys.argv[3] in n):
                    await one(kind, name)

            await asyncio.gather(*map(all, kinds))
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
