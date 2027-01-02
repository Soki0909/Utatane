"""The numbers that must not grow. Stops with an error when one is over its limit,
and prints a line for BUDGET.md. Shells and made-up records only, so it costs nothing.
Needs aiohttp and psutil.

    python bench/budget.py
"""
import argparse
import asyncio
import ctypes
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from ctypes import wintypes
from pathlib import Path

import aiohttp
import psutil
from core import ROOT
from window_budget import measure_window

PORT = 18816
BASE = f"http://127.0.0.1:{PORT}"
MB = 1 << 20
# A shared machine is slow at whim, so there times are only shown.
SHARED = bool(os.environ.get("CI"))
got = []


def note(name, value, limit, unit):
    if SHARED and unit in ("s", "ms"):
        limit = float("inf")
    got.append((name, value, limit, unit))
    print(f"{'ok  ' if value <= limit else 'OVER'}  {name}: {value:.3g} {unit} (limit {limit})")


def pressure(label, cpu):
    free = psutil.virtual_memory().available // MB
    busy = cpu >= 80 or free < 1500
    print(f"host {label}: CPU {cpu:.0f}%, available {free} MiB" + (" (under load)" if busy else ""))


async def sample_host(label):
    psutil.cpu_percent()
    await asyncio.sleep(0.25)
    pressure(label, psutil.cpu_percent())


@contextmanager
def typing_load(mode, core):
    """Optional local experiment. Only its own core and synthetic workers are affected."""
    workers = []
    if mode is None:
        yield workers
        return

    job = None
    priority = core.nice()
    try:
        if mode == "priority":
            core.nice(psutil.ABOVE_NORMAL_PRIORITY_CLASS)
        if mode == "weight":
            kernel = ctypes.WinDLL("kernel32", use_last_error=True)
            kernel.CreateJobObjectW.argtypes = (ctypes.c_void_p, wintypes.LPCWSTR)
            kernel.CreateJobObjectW.restype = wintypes.HANDLE
            kernel.SetInformationJobObject.argtypes = (wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD)
            kernel.SetInformationJobObject.restype = wintypes.BOOL
            kernel.AssignProcessToJobObject.argtypes = (wintypes.HANDLE, wintypes.HANDLE)
            kernel.AssignProcessToJobObject.restype = wintypes.BOOL
            kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
            kernel.CloseHandle.restype = wintypes.BOOL
            job = kernel.CreateJobObjectW(None, None)
            if not job:
                raise ctypes.WinError(ctypes.get_last_error())

            # JOBOBJECT_CPU_RATE_CONTROL_INFORMATION: enable weight-based
            # scheduling, and use weight 3 on the documented 1–9 scale.
            flags, weight, info_class = 1 | 2, 3, 15
            rates = (wintypes.DWORD * 2)(flags, weight)
            if not kernel.SetInformationJobObject(job, info_class, rates, ctypes.sizeof(rates)):
                raise ctypes.WinError(ctypes.get_last_error())

        # The workers stop on their own even if the parent is interrupted.
        load = "import time\nend = time.monotonic() + 60\nwhile time.monotonic() < end: sum(range(10000))"
        for _ in range(psutil.cpu_count() or 1):
            p = subprocess.Popen([sys.executable, "-c", load],
                                 stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                 creationflags=subprocess.CREATE_NO_WINDOW)
            workers.append(p)
            # Windows Popen keeps the process creation handle for its lifetime.
            if job and not kernel.AssignProcessToJobObject(job, int(p._handle)):
                raise ctypes.WinError(ctypes.get_last_error())
        yield workers
    finally:
        for p in workers:
            p.kill()
        for p in workers:
            p.wait()
        if job:
            kernel.CloseHandle(job)
        if mode == "priority" and core.is_running():
            core.nice(priority)


def worker_time(workers):
    if any(p.poll() is not None for p in workers):
        raise RuntimeError("a synthetic CPU worker stopped before the typing sample ended")
    times = [psutil.Process(p.pid).cpu_times() for p in workers]
    return sum(t.user + t.system for t in times)


def records(home, files, each):
    """Conversations of the size a busy month leaves behind."""
    day = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - 3600))
    # Named the way Claude names it, or the search rightly skips it.
    d = home / ".claude/projects" / re.sub(r"[^a-zA-Z0-9]", "-", str(home))
    d.mkdir(parents=True)
    for n in range(files):
        with open(d / f"00000000-0000-4000-8000-{n:012x}.jsonl", "w", encoding="utf-8") as f:
            i = 0
            f.write(json.dumps({"type": "user", "cwd": str(home), "message": {"content": f"question {n}"}}) + "\n")
            while f.tell() < each:
                i += 1
                u = {"input_tokens": 3, "output_tokens": 200, "cache_read_input_tokens": 50000, "cache_creation_input_tokens": 900}
                m = {"id": f"m{n}-{i}", "model": "claude-opus-5-6", "content": [{"type": "text", "text": f"answer {i} " + "word " * 120}], "usage": u}
                f.write(json.dumps({"type": "assistant", "cwd": str(home), "timestamp": day, "message": m}) + "\n")
                f.write(json.dumps({"type": "user", "cwd": str(home), "timestamp": day, "message": {"content": [{"type": "tool_result", "content": "x" * 6000}]}}) + "\n")


async def page(h):
    first = ("/", "/app.js", "/xterm.mjs", "/fit.mjs", "/xterm.css")
    later = ("/panel.js", "/keys.js", "/sw.js", "/manifest.json")
    icons = ("/icon-180.png", "/icon-192.png", "/icon-tab.png", "/icon-512.png")
    sent = 0
    for path in first + later + icons:
        async with h.get(path, headers={"Accept-Encoding": "gzip"}, auto_decompress=False) as r:
            assert r.status == 200, path
            body = await r.read()
            etag, cache = r.headers["ETag"], r.headers["Cache-Control"]
            assert cache == ("private, max-age=86400" if path in first[2:] else "no-cache"), path
            if path not in icons:
                assert r.headers["Content-Encoding"] == "gzip", path
            if path in first:
                sent += len(body)
        # Includes a quoted comma, a weak match, and wildcard matching.
        for tags in (etag, f'"miss, still one tag", W/{etag}', "*"):
            async with h.get(path, headers={"If-None-Match": tags}, auto_decompress=False) as r:
                assert r.status == 304 and r.headers["ETag"] == etag, path
                assert r.headers["Cache-Control"] == cache and r.headers["Content-Security-Policy"], path
                length = len(await r.read())
                assert length == 0, path
    async with h.get("/", headers={"If-None-Match": '"different"'}) as r:
        assert r.status == 200
    async with aiohttp.request("GET", BASE + "/", headers={"If-None-Match": "*"}) as r:
        assert r.status == 401
    note("first page, compressed", sent / 1024, 150, "KB")


async def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--typing-load", choices=("baseline", "priority", "weight"),
                        help="compare process priority and synthetic Job Object weight under local CPU load")
    args = parser.parse_args()
    await sample_host("before budget")
    tmp = Path(tempfile.mkdtemp())
    records(tmp / "home", 100, 3 * MB)
    exe = ROOT / "target/release/utatane.exe"
    note("utatane.exe", exe.stat().st_size / MB, 4, "MB")
    env = {k: v for k, v in os.environ.items() if k.upper() != "CODEX_HOME" and not k.upper().startswith("UTATANE_")}
    env["USERPROFILE"] = str(tmp / "home")
    p = subprocess.Popen([exe, "--tray", "0", "--port", str(PORT), "--data", str(tmp / "data")], stdout=subprocess.PIPE, text=True, env=env)
    core = psutil.Process(p.pid)
    private = lambda: core.memory_info().private / MB
    try:
        link = p.stdout.readline().strip()
        print("started in", round((time.time() - core.create_time()) * 1000), "ms")
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            await page(h)
            await asyncio.sleep(3)
            note("core at rest", private(), 6, "MB")
            cpu = sum(core.cpu_times()[:2])
            await asyncio.sleep(10)
            note("CPU over 10 s at rest", sum(core.cpu_times()[:2]) - cpu, 0.02, "s")
            async with h.post("/api/s", json={"kind": "shell", "cwd": str(tmp)}) as r:
                sid = (await r.json())["id"]
            ws = await h.ws_connect(f"/ws/{sid}", max_msg_size=0)
            await asyncio.sleep(3)
            times, came = [], asyncio.Event()

            async def listen():
                async for m in ws:
                    if m.type == aiohttp.WSMsgType.BINARY:
                        came.set()

            ears = asyncio.create_task(listen())
            await asyncio.sleep(1)
            with typing_load(args.typing_load, core) as workers:
                if workers:
                    await asyncio.sleep(1)
                before = worker_time(workers)
                psutil.cpu_percent()
                start = time.perf_counter()
                for i in range(200):
                    await asyncio.sleep(0.04)
                    came.clear()
                    t = time.perf_counter()
                    await ws.send_bytes(b"a" if i % 2 == 0 else b"\x7f")
                    await asyncio.wait_for(came.wait(), 5)
                    times.append((time.perf_counter() - t) * 1000)
                pressure("during typing", psutil.cpu_percent())
                if workers:
                    print(f"typing load {args.typing_load}: {len(workers)} workers, "
                          f"{worker_time(workers) - before:.2f} CPU s over {time.perf_counter() - start:.2f} wall s")
            assert not ears.done()
            note("a key and back, p95", statistics.quantiles(times, n=20)[-1], 6, "ms")
            print("p50", round(statistics.median(times), 1), "ms")
            peak = [0]

            async def watch():
                while True:
                    peak[0] = max(peak[0], private())
                    await asyncio.sleep(0.02)

            w = asyncio.create_task(watch())
            for name, path, limit in (("estimate over 300 MB of records", "/api/spend?days=7", 6), ("the last page of a conversation", "/api/talk?kind=claude&id=00000000-0000-4000-8000-000000000001", 0.1)):
                t = time.perf_counter()
                async with h.get(path) as r:
                    assert r.status == 200 and len(await r.read()) > 1000, path
                note(name, time.perf_counter() - t, limit, "s")
            async with h.post("/api/do", json={"do": "add_project", "root": str(tmp / "home")}) as r:
                assert r.status == 204
            async with h.get("/api/s") as r:
                pass
            live = await h.ws_connect("/live")
            home = next(x["id"] for x in (await live.receive_json())["projects"] if x["root"] == str(tmp / "home"))
            t = time.perf_counter()
            async with h.get("/api/history", params={"words": "nowhere"}) as r:
                assert await r.json() == []
            note("search through 300 MB of records", time.perf_counter() - t, 6, "s")
            t = time.perf_counter()
            async with h.get("/api/history") as r:
                assert [x["project"] for x in await r.json()] == [home] * 100
            note("the list of 100 conversations", time.perf_counter() - t, 1, "s")
            w.cancel()
            note("core at its highest meanwhile", peak[0], 40, "MB")
            await asyncio.sleep(5)
            note("and afterwards", private(), 10, "MB")
            await ws.close()
            async with h.post(f"/api/s/{sid}/close", json={}) as r:
                assert r.status == 204
            # The page checks CLI quota when it asks for memory. Supply fresh
            # synthetic quota so this budget never starts an agent.
            quota = {k: {"at": int(time.time()), "windows": []} for k in ("agy", "codex")}
            async with h.post("/api/do", json={"do": "import", "sessions": [], "closed": [], "quota": quota}) as r:
                assert r.status == 204
            sizes = await measure_window(h, exe.with_name("utatane-window.exe"), PORT, tmp / "data", env, core)
            for (name, limit), size in zip((
                ("window resident", 100), ("window committed", 150),
                ("core + window resident", 110), ("core + window committed", 160),
            ), sizes):
                note(name, size / MB, limit, "MiB")
    finally:
        p.kill()
        p.wait()
        # 300 MB, which would stay after every run.
        shutil.rmtree(tmp, ignore_errors=True)
        await sample_host("after budget")
    print("| " + " | ".join([time.strftime("%Y-%m-%d")] + [f"{v:.3g}" for _, v, _, _ in got]) + " |")
    sys.exit(any(v > limit for _, v, limit, _ in got))


asyncio.run(main())
