"""Hibernation of sessions that keep sending updates with nothing in them, as Codex does.

    python bench/quiet.py
"""
import asyncio
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import aiohttp
from core import ROOT, check
import core
import suspend

PORT = 18849
BASE = f"http://127.0.0.1:{PORT}"
LOOP = "    loop { std::thread::sleep(std::time::Duration::from_secs(3600)); }"
FAKE = suspend.FAKE.replace(LOOP, r"""
    let busy = dir.join("busy").exists();
    loop {
        print!("\x1b[?2026h{}\x1b[?2026l", if busy { "." } else { "" });
        std::io::stdout().flush().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
    }""")
assert FAKE != suspend.FAKE


async def main(tmp):
    for name in ("empty", "busy", "home"):
        (tmp / name).mkdir()
    (tmp / "busy/busy").touch()
    (tmp / "fake.rs").write_text(FAKE)
    subprocess.run(["rustc", "--crate-name", "claude", "-o", tmp / "claude.exe", tmp / "fake.rs"], check=True)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("CLAUDE", "CODEX", "UTATANE"))}
    env.update(PATH=f"{tmp};{os.environ['PATH']}", USERPROFILE=str(tmp / "home"))
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", tmp / "data", "--idle-s", "8", "--low-mb", "0"], stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            ids = {}
            for name in ("empty", "busy"):
                async with h.post("/api/s", json={"kind": "claude", "cwd": str(tmp / name)}) as r:
                    ids[name] = (await r.json())["id"]

            async def of(name):
                async with h.get("/api/s") as r:
                    return next(s for s in await r.json() if s["id"] == ids[name])

            # The updates do reach the terminal.
            came = b""
            async with h.ws_connect(f"/ws/{ids['empty']}") as ws:
                try:
                    async with asyncio.timeout(5):
                        async for m in ws:
                            came += m.data if m.type == aiohttp.WSMsgType.BINARY else b""
                except TimeoutError:
                    pass
            check("empty updates still reach the screen", came.count(b"\x1b[?2026h") >= 2, came[-80:])
            for _ in range(30):
                await asyncio.sleep(1)
                if (await of("empty"))["state"] == "asleep":
                    break
            check("one that only sends empty updates goes to sleep", (await of("empty"))["state"] == "asleep", await of("empty"))
            await asyncio.sleep(5)
            check("one that shows something does not", (await of("busy"))["state"] == "live", await of("busy"))
    finally:
        p.kill()
        p.wait()


if __name__ == "__main__":
    # The agent ends a moment after the core, and holds its files until then.
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        asyncio.run(main(Path(tmp)))
    sys.exit(0 if core.OK else 1)
