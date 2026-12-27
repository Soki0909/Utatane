"""Check the MCP door against bench/fake_mcp.py. Needs aiohttp and psutil."""
import asyncio
import json
import os
import secrets
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
import psutil
from core import check, mem
import core

ROOT = Path(__file__).resolve().parent.parent
PORT = 18812
BASE = f"http://127.0.0.1:{PORT}"
TOKEN = secrets.token_hex(24)


def start(data):
    env = {**os.environ, "UTATANE_MCP_TOKEN": TOKEN}
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data], stdout=subprocess.PIPE, text=True, env=env)
    p.stdout.readline()
    return p, psutil.Process(p.pid)


async def rpc(h, method, params=None, name="fake", i=7, **kw):
    async with h.post(f"/mcp/{name}", json={"jsonrpc": "2.0", "id": i, "method": method, "params": params or {}}, **kw) as r:
        if r.content_type == "text/event-stream":
            return [json.loads(x[6:]) for x in (await r.text()).splitlines() if x.startswith("data: ")]
        return [await r.json()] if r.content_type == "application/json" else [r.status]


async def tool(h, name, token=None, **a):
    p = {"name": name, "arguments": a, **({"_meta": {"progressToken": token}} if token is not None else {})}
    return await rpc(h, "tools/call", p)


def text(ms):
    return ms[-1]["result"]["content"][0]["text"]


async def main():
    data = tempfile.mkdtemp()
    fake = {"command": sys.executable, "args": [str(ROOT / "bench/fake_mcp.py")], "idleMinutes": 0.1}
    Path(data, "mcp.json").write_text(json.dumps({"mcpServers": {"fake": fake, "missing": {"command": "no-such-program"}}}))
    p, core = start(data)
    kids = lambda: core.children(recursive=True)  # noqa: E731
    try:
        async with aiohttp.ClientSession(BASE, headers={"Authorization": f"Bearer {TOKEN}"}) as h:
            check("a wrong token is refused", await rpc(h, "ping", headers={"Authorization": "Bearer x"}) == [401])
            check("a browser is refused", await rpc(h, "ping", headers={"Origin": BASE}) == [401])
            async with h.get("/api/s") as r:
                check("the MCP token does not open the shell API", r.status == 401)
            r = await rpc(h, "tools/list")
            check("an unseen server is asked once, over two pages", len(r[0]["result"]["tools"]) == 5)
            await asyncio.sleep(12)
            check("and stops when unused", not kids())
        p.kill(), p.wait()
        p, core = start(data)
        async with aiohttp.ClientSession(BASE, headers={"Authorization": f"Bearer {TOKEN}"}) as h:
            t = time.perf_counter()
            r = await rpc(h, "initialize", {"protocolVersion": "2025-06-18"})
            check("a restarted core answers from disk", r[0]["result"]["serverInfo"]["name"] == "fake" and "fruit" in r[0]["result"]["instructions"])
            r = await rpc(h, "tools/list")
            check("listing starts nothing", len(r[0]["result"]["tools"]) == 5 and not kids(), f"{(time.perf_counter() - t) * 1000:.0f} ms; core {mem([core])}")
            t = time.perf_counter()
            both = await asyncio.gather(*(tool(h, "secret_fruit") for _ in range(8)))
            check("eight first calls share one start", len({text(x) for x in both}) == 1 and "PERSIMMON" in text(both[0]), f"{time.perf_counter() - t:.1f} s")
            t = time.perf_counter()
            await tool(h, "secret_fruit")
            print(f"a later call: {(time.perf_counter() - t) * 1000:.1f} ms")
            a, b = await asyncio.gather(tool(h, "slow", token="x", s=3), tool(h, "slow", token="x", s=2))
            check("equal progress tokens do not mix", [len(a), len(b)] == [4, 3] and a[0]["params"]["progressToken"] == "x" and a[-1]["id"] == 7)
            check("a 2 MB picture passes", len((await tool(h, "picture"))[-1]["result"]["content"][0]["data"]) == 2_000_000)
            try:
                await asyncio.wait_for(tool(h, "slow", s=30), 1.5)
            except TimeoutError:
                pass
            await asyncio.sleep(0.5)
            check("a caller that leaves cancels its call", len(json.loads(text(await tool(h, "cancelled")))) == 1)
            check("a long call outlives the idle limit", text(await tool(h, "slow", s=14)) == "done")
            check("a crash is an error, not a hang", "error" in (await tool(h, "die"))[-1])
            check("and the next call starts it again", "PERSIMMON" in text(await tool(h, "secret_fruit")))
            r = await rpc(h, "tools/call", {"name": "x"}, name="missing")
            check("a missing program says so", r[-1]["result"]["isError"], r[-1]["result"]["content"][0]["text"][:80])
            check("an unknown server is 404", await rpc(h, "ping", name="none") == [404])
            left = kids()
    finally:
        p.kill(), p.wait()
    _, alive = psutil.wait_procs(left, timeout=5)
    check("killing the core ends the servers", left and not alive)


asyncio.run(main())
sys.exit(0 if core.OK else 1)
