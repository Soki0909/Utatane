"""Freeze the core and two made-up Claude sessions, as when the PC sleeps.

    python bench/suspend.py
"""
import asyncio
import ctypes
import os
import subprocess
import sys
import tempfile
from contextlib import ExitStack, contextmanager
from ctypes import wintypes
from pathlib import Path

import aiohttp
import psutil
from core import ROOT, check
import core

PORT = 18823
BASE = f"http://127.0.0.1:{PORT}"
FAKE = r"""
// Say Claude is ready and either finish its turn or keep working.
use std::io::{Read, Write};
fn hook(name: &str, id: &str) {
    let v = |k| std::env::var(k).unwrap_or_default();
    let at = v("UTATANE_URL").replace("http://", "");
    let b = format!("{{\"hook_event_name\":\"{name}\",\"session_id\":\"{id}\"}}");
    if let Ok(mut c) = std::net::TcpStream::connect(&at) {
        let _ = write!(c, "POST /event HTTP/1.1\r\nHost: {at}\r\nX-Utatane-Session: {}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", v("UTATANE_SESSION"), v("UTATANE_KEY"), b.len());
        let _ = c.read(&mut [0; 256]);
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let id = a.iter().position(|x| x == "--session-id" || x == "--resume").map(|i| a[i + 1].clone()).unwrap_or_default();
    let dir = std::env::current_dir().unwrap();
    let works = dir.join("working").exists();
    hook("SessionStart", &id);
    hook("UserPromptSubmit", &id);
    println!("ready");
    if !works { hook("Stop", &id); }
    loop { std::thread::sleep(std::time::Duration::from_secs(3600)); }
}
"""


@contextmanager
def suspended(pid):
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    nt = ctypes.WinDLL("ntdll")
    k.OpenProcess.restype = wintypes.HANDLE
    k.CloseHandle.argtypes = [wintypes.HANDLE]
    nt.NtSuspendProcess.argtypes = nt.NtResumeProcess.argtypes = [wintypes.HANDLE]
    handle = k.OpenProcess(0x0800, False, pid)  # PROCESS_SUSPEND_RESUME
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if status := nt.NtSuspendProcess(handle):
            raise OSError(f"NtSuspendProcess({pid}): {status:#x}")
        try:
            yield
        finally:
            if status := nt.NtResumeProcess(handle):
                raise OSError(f"NtResumeProcess({pid}): {status:#x}")
    finally:
        k.CloseHandle(handle)


async def main(tmp):
    for name in ("idle", "working", "home"):
        (tmp / name).mkdir()
    (tmp / "working/working").touch()
    (tmp / "fake.rs").write_text(FAKE)
    subprocess.run(["rustc", "--crate-name", "claude", "-o", tmp / "claude.exe", tmp / "fake.rs"], check=True)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("CLAUDE", "CODEX", "UTATANE"))}
    env.update(PATH=f"{tmp};{os.environ['PATH']}", USERPROFILE=str(tmp / "home"))
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT),
                          "--data", tmp / "data", "--idle-s", "61", "--low-mb", "0"],
                         stdout=subprocess.PIPE, text=True, env=env)
    proc = psutil.Process(p.pid)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True),
                                         headers={"Origin": BASE}) as h:
            async with h.get(link) as r:
                r.raise_for_status()
            ids = {}
            for name in ("idle", "working"):
                async with h.post("/api/s", json={"kind": "claude", "cwd": str(tmp / name)}) as r:
                    r.raise_for_status()
                    ids[name] = (await r.json())["id"]

            async def states():
                async with h.get("/api/s") as r:
                    return {s["id"]: (s["state"], s["doing"]) for s in await r.json()}

            for _ in range(40):
                before = await states()
                if all(before.get(i) == ("live", n) for n, i in ids.items()):
                    break
                await asyncio.sleep(0.25)
            else:
                check("both sessions live before suspend", False, before)
                return
            # Give the hibernation loop time to be in its first sleep.
            await asyncio.sleep(2)
            children = proc.children(recursive=True)
            assert sum(c.name().lower() == "claude.exe" for c in children) == 2
            with ExitStack() as stop:
                for child in (proc, *children):
                    stop.enter_context(suspended(child.pid))
                await asyncio.sleep(75)
            # At least one hibernation pass has run since the resume.
            await asyncio.sleep(20)
            after = await states()
            check("both sessions still live after resume", all(after.get(i) == ("live", n) for n, i in ids.items()), after)
            for _ in range(65):
                after = await states()
                if after[ids["idle"]][0] == "asleep":
                    break
                await asyncio.sleep(1)
            check("an idle session hibernates after being left alone again", after[ids["idle"]][0] == "asleep", after)
    finally:
        p.kill()
        p.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        asyncio.run(main(Path(tmp)))
    sys.exit(0 if core.OK else 1)
