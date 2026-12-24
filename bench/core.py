"""Drive utatane end to end and measure it. Needs aiohttp and psutil.

    python bench/core.py [--claude]

--claude also measures hibernation, which sends one short prompt to Claude.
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
import psutil

ROOT = Path(__file__).resolve().parent.parent
PORT = 18811
BASE = f"http://127.0.0.1:{PORT}"
OK = True


def check(name, good, detail=""):
    global OK
    OK &= bool(good)
    print(f"{'PASS' if good else 'FAIL'}  {name}  {detail}")


def mem(procs):
    procs = [p for p in procs if p.is_running()]
    info = [p.memory_info() for p in procs]
    return f"private={sum(i.private for i in info) / 2**20:.1f} MB rss={sum(i.rss for i in info) / 2**20:.1f} MB procs={len(info)}"


async def read_until(ws, needle, timeout=30.0):
    got = b""
    end = time.monotonic() + timeout
    while needle not in got:
        m = await ws.receive(timeout=max(0.01, end - time.monotonic()))
        if m.type == aiohttp.WSMsgType.BINARY:
            got += m.data
        elif m.type != aiohttp.WSMsgType.TEXT:
            raise RuntimeError(f"socket ended: {m.type}")
    return got


async def settle(http, sid, quiet, timeout=60):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        s = next(s for s in await (await http.get("/api/s")).json() if s["id"] == sid)
        if s["quiet_s"] >= quiet:
            return s
        await asyncio.sleep(0.5)
    raise TimeoutError("session never went quiet")


async def shells(http, core):
    print("core, no sessions:", mem([core]))
    ids = []
    for _ in range(5):
        r = await http.post("/api/s", json={"kind": "shell", "cwd": str(ROOT)})
        ids.append((await r.json())["id"])
    ws = await http.ws_connect(f"/ws/{ids[0]}")
    await ws.send_str("[120,40]")
    await settle(http, ids[0], 3)
    await ws.send_bytes(b"Write-Output ('mar'+'ker')\r")
    await read_until(ws, b"marker")
    check("a command round-trips", True)
    print("core, 5 idle shells:", mem([core]))

    await ws.close()

    socks = []
    for sid in ids:
        w = await http.ws_connect(f"/ws/{sid}")
        await w.send_bytes(b"1..40000 | % { \"$_ \" + 'z'*80 }; 'do'+'ne!'\r")
        socks.append(w)
    t = time.monotonic()
    await asyncio.gather(*(read_until(w, b"done!", 120) for w in socks))
    print(f"5 x 3.4 MB output drained in {time.monotonic() - t:.1f} s")
    print("core, 5 full histories, 5 viewers:", mem([core]))
    for w in socks:
        await w.close()
    late = await http.ws_connect(f"/ws/{ids[1]}")
    await read_until(late, b"done!")
    check("a late viewer gets the retained history", True)
    await late.close()
    a = core.cpu_times()
    await asyncio.sleep(10)
    b = core.cpu_times()
    print(f"idle CPU over 10 s: {(b.user + b.system) - (a.user + a.system):.3f} s")
    r = await http.post(f"/api/s/{ids[0]}/sleep")
    check("a shell refuses to sleep", r.status == 409)
    return ids


async def claude(http, core):
    r = await http.post("/api/s", json={"kind": "claude", "cwd": str(ROOT)})
    sid = (await r.json())["id"]
    ws = await http.ws_connect(f"/ws/{sid}")
    await ws.send_str("[120,40]")
    await settle(http, sid, 6)
    await ws.send_bytes(b"Reply with only the word PERSIMMON reversed.")
    await asyncio.sleep(1)
    await ws.send_bytes(b"\r")
    try:
        await read_until(ws, b"NOMMISREP", 90)
    except Exception as e:  # noqa: BLE001 - show what the screen said
        check("claude answers", False, repr(e))
        return
    await settle(http, sid, 6)
    tree = core.children(recursive=True)
    mine = [p for p in tree if p.name().lower() == "claude.exe"]
    print("claude awake:", mem(mine))
    r = await http.post(f"/api/s/{sid}/sleep")
    check("claude sleeps", r.status == 204, await r.text())
    await asyncio.sleep(2)
    check("its processes are gone", not any(p.is_running() for p in mine))
    t = time.monotonic()
    r = await http.post(f"/api/s/{sid}/wake")
    check("claude wakes", r.status == 204, await r.text())
    await read_until(ws, b"NOMMISREP", 60)
    check("the conversation is back", True, f"{time.monotonic() - t:.1f} s")
    await ws.close()


async def main():
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("CLAUDE")}
    exe = ROOT / "target/release/utatane.exe"
    p = subprocess.Popen([exe, "--tray", "0", "--port", str(PORT), "--data", tempfile.mkdtemp()], stdout=subprocess.PIPE, text=True, env=env)
    core = psutil.Process(p.pid)
    kids = []
    try:
        link = p.stdout.readline().strip()
        jar = aiohttp.CookieJar(unsafe=True)
        async with aiohttp.ClientSession(BASE, cookie_jar=jar, headers={"Origin": BASE}) as http:
            check("no token is refused", (await http.get("/api/s")).status == 401)
            check("a wrong token is refused", (await http.get("/?t=0")).status == 401)
            check("the link signs in", (await http.get(link)).status == 200)
            check("and then works", (await http.get("/api/s")).status == 200)
            r = await http.get("/api/s", headers={"Host": "evil.example"})
            check("a foreign Host is refused", r.status == 421)
            r = await http.post("/api/s", json={}, headers={"Origin": "http://evil.example"})
            check("a foreign Origin is refused", r.status == 403)
            try:
                await http.ws_connect("/ws/1", headers={"Origin": "http://evil.example"})
                check("a foreign socket is refused", False)
            except aiohttp.WSServerHandshakeError as e:
                check("a foreign socket is refused", e.status == 403)
            await shells(http, core)
            if "--claude" in sys.argv:
                await claude(http, core)
            kids = core.children(recursive=True)
    finally:
        p.kill()
        p.wait()
    _, alive = psutil.wait_procs(kids, timeout=5)
    check("killing the core leaves nothing behind", not alive, json.dumps([k.name() for k in alive]))
    return OK


if __name__ == "__main__":
    sys.exit(0 if asyncio.run(main()) else 1)
