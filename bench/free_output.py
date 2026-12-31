"""Check terminal memory, fast wakes and delivery when a CLI exits at startup.

    python bench/free_output.py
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
from core import ROOT, check, read_until
from now import FORWARD
import core

PORT = 18824
BASE = f"http://127.0.0.1:{PORT}"
FAKE = r"""
import ctypes
import json
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

e = os.environ
args = sys.argv
native = args[args.index("--resume" if "--resume" in args else "--session-id") + 1]
sid = e["UTATANE_SESSION"]
mode = Path("mode").read_text().strip()
with Path(f"starts-{sid}").open("a") as f:
    print(os.getpid(), file=f)


def hook(event, **more):
    body = json.dumps({"hook_event_name": event, "session_id": native, **more}).encode()
    req = urllib.request.Request(e["UTATANE_URL"] + "/event", body, {
        "content-type": "application/json", "x-utatane-session": sid,
        "authorization": "Bearer " + e["UTATANE_KEY"],
    })
    # Starting a session and putting it in the core's list are separate steps.
    for attempt in range(40):
        try:
            with urllib.request.urlopen(req) as r:
                r.read()
            return
        except urllib.error.HTTPError as err:
            if event != "SessionStart" or err.code != 401 or attempt == 39:
                raise
            time.sleep(0.05)


k = ctypes.windll.kernel32
k.GetStdHandle.restype = ctypes.c_void_p
k.SetConsoleMode(ctypes.c_void_p(k.GetStdHandle(-10)), 0x200)
hook("SessionStart")
if mode.startswith("menu"):
    print("Resume full session", flush=True)
if mode.endswith("exits"):
    sys.exit(0)
if mode == "bulk":
    out = sys.stdout.buffer
    for n in range(1500 * 1024 // 80):
        out.write(f"{n:06d} ".encode() + b"lorem ipsum dolor " * 4 + b"\n")
    out.flush()
print(f"first-{os.getpid()}\nlast-{os.getpid()}", flush=True)
hook("Stop")
raw = b""
while True:
    raw += os.read(0, 65536)
    while b"\r" in raw:
        line, raw = raw.split(b"\r", 1)
        if b"SEND-MARKER" in line:
            with Path(f"received-{sid}").open("a") as f:
                print("received", file=f)
            hook("UserPromptSubmit", prompt="SEND-MARKER")
            hook("Stop")
"""


async def until(look, timeout=30):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        result = await look()
        if result:
            return result
        await asyncio.sleep(0.03)
    raise TimeoutError("condition did not arrive")


async def create(h, cwd):
    async with h.post("/api/s", json={"kind": "claude", "cwd": str(cwd)}) as r:
        r.raise_for_status()
        return (await r.json())["id"]


async def act(h, sid, call):
    async with h.post(f"/api/s/{sid}/{call}", json={}) as r:
        return r.status


async def command(h, **body):
    async with h.post("/api/do", json=body) as r:
        r.raise_for_status()


def lines(f):
    return f.read_text().splitlines() if f.exists() else []


async def end_of_output(h, cwd, sid):
    p = cwd / f"starts-{sid}"

    async def count_started():
        return len(lines(p))

    await until(count_started)
    pid = lines(p)[-1].encode()
    async with h.ws_connect(f"/ws/{sid}") as w:
        return await read_until(w, b"last-" + pid, 90), pid


async def idle(h, ids, quiet=0):
    async with h.get("/api/s") as r:
        sessions = [s for s in await r.json() if s["id"] in ids]
    return len(sessions) == len(ids) and all(s["state"] == "live" and s["doing"] == "idle" and s["quiet_s"] >= quiet
                                            for s in sessions)


async def empty(h, sid):
    async with h.ws_connect(f"/ws/{sid}") as w:
        first = await w.receive(timeout=5)
        data = await w.receive(timeout=5)
        return first.data == "reset" and data.type == aiohttp.WSMsgType.BINARY and data.data == b""


async def memory(h, tmp, proc):
    d = tmp / "bulk"
    d.mkdir()
    (d / "mode").write_text("bulk")
    private = lambda: proc.memory_info().private / 2**20
    await asyncio.sleep(2)
    before = private()
    ids = [await create(h, d) for _ in range(12)]
    for turn in (1, 2):
        await until(lambda: idle(h, ids, quiet=2), 120)
        full = private()
        for sid in ids:
            assert await act(h, sid, "sleep") == 204
        await asyncio.sleep(3)
        after = private()
        check(f"sleeping sessions cost at most 2 MB (round {turn})", after <= before + 2,
              f"empty {before:.2f}, live {full:.2f}, asleep {after:.2f} MB")
        if turn == 1:
            for sid in ids:
                assert await act(h, sid, "wake") == 204
    check("all 12 histories empty after sleep", all(await asyncio.gather(*(empty(h, sid) for sid in ids))))


async def fast_wakes(h, tmp):
    d = tmp / "cycle"
    d.mkdir()
    (d / "mode").write_text("cycle")
    sid = await create(h, d)
    seen = set()
    for _ in range(8):
        data, pid = await end_of_output(h, d, sid)
        check("the new terminal has its first and last output", pid not in seen and b"first-" + pid in data, pid.decode())
        seen.add(pid)
        await until(lambda: idle(h, [sid]))
        assert await act(h, sid, "sleep") == 204

        async def wake():
            return await act(h, sid, "wake") == 204

        if len(seen) < 8:
            await until(wake)

            async def new_pid():
                return len(lines(d / f"starts-{sid}")) > len(seen)

            await until(new_pid)


async def deliveries(h, tmp):
    live = await h.ws_connect("/live")
    now = {}

    async def watch():
        async for m in live:
            now.update(m.json())

    watcher = asyncio.create_task(watch())
    try:
        cases = []
        records = tmp / "home/.claude/projects/fake"
        records.mkdir(parents=True)
        for n, mode in enumerate(("menu-exits", "plain-exits", "menu"), 1):
            d = tmp / mode
            d.mkdir()
            (d / "mode").write_text(mode)
            native = f"00000000-0000-4000-8000-{n:012x}"
            (records / f"{native}.jsonl").touch()
            await command(h, do="import", sessions=[{"kind": "claude", "id": native, "cwd": str(d),
                                                     "title": mode, "at": 0}], closed=[], quota={})
            async with h.get("/api/s") as r:
                info = next(x for x in await r.json() if x["conversation"] == native)
            sid = info["id"]
            assert info["state"] == "asleep" and not lines(d / f"starts-{sid}")
            cases.append((mode, d, sid))
            await command(h, do="queue", id=sid, text="SEND-MARKER")

        failed = {}
        for mode, d, sid in cases:
            async def failure():
                return next((q for q in now.get("queue", ()) if q["session"] == sid and q["failed"]), None)

            failed[sid] = q = await until(failure)
            why = "再開の方法を尋ねられています" if mode == "menu" else "起動の途中で終了しました"
            check(f"{mode}: the delivery failed with the expected message", why in q["failed"], q["failed"])
        await asyncio.sleep(5)
        for mode, d, sid in cases:
            starts = lines(d / f"starts-{sid}")
            check(f"{mode}: only one start", len(starts) == 1, starts)
            if mode.endswith("exits"):
                check(f"{mode}: no output retained", await empty(h, sid))

        _, d, sid = cases[0]
        (d / "mode").write_text("cycle")
        q = failed[sid]
        await command(h, do="retry", n=q["n"])

        async def delivered():
            return all(x["n"] != q["n"] for x in now.get("queue", ()))

        await until(delivered)
        starts, received = lines(d / f"starts-{sid}"), lines(d / f"received-{sid}")
        check("retry started once and delivered once", len(starts) == 2 and received == ["received"],
              f"starts {starts}; deliveries {received}")
    finally:
        watcher.cancel()
        await live.close()


async def main(tmp):
    home = tmp / "home"
    home.mkdir()
    (tmp / "fake.py").write_text(FAKE)
    (tmp / "fake.rs").write_text(FORWARD.replace("PYTHON", json.dumps(sys.executable))
                               .replace("FAKE", json.dumps(str(tmp / "fake.py"))))
    subprocess.run(["rustc", "-o", tmp / "claude.exe", tmp / "fake.rs"], check=True)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("CLAUDE", "CODEX", "UTATANE"))}
    env.update(PATH=f"{tmp};{os.environ['PATH']}", USERPROFILE=str(home))
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT),
                          "--data", tmp / "data", "--idle-s", "0", "--low-mb", "0"],
                         stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True),
                                         headers={"Origin": BASE}) as h:
            async with h.get(link) as r:
                r.raise_for_status()
            await memory(h, tmp, psutil.Process(p.pid))
            await fast_wakes(h, tmp)
            await deliveries(h, tmp)
    finally:
        p.kill()
        p.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        asyncio.run(main(Path(tmp)))
    sys.exit(0 if core.OK else 1)
