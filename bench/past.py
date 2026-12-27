"""Conversations started outside Utatane: they are listed under their Project, open
with what was said, and one open elsewhere is not opened twice by accident.
Needs aiohttp, psutil and pyte.

    python bench/past.py <trusted folder> [claude codex agy]

Sends two short prompts to each.
"""
import asyncio
import subprocess
import sys
import tempfile

import aiohttp
from agents import Pane, ready
import core
from core import ROOT, check

PORT = 18815
BASE = f"http://127.0.0.1:{PORT}"
SAY = "Remember the word APRICOT. Without tools reply only: ok"
ALONE = {
    "claude": ["claude.exe", "-p", SAY],
    "codex": ["codex", "exec", "--skip-git-repo-check", SAY],
    "agy": ["agy.exe", "-p", SAY],
}


async def one(http, name, cwd, before):
    r = subprocess.run(ALONE[name], cwd=cwd, capture_output=True, stdin=subprocess.DEVNULL, timeout=180, shell=name == "codex")
    async with http.get("/api/history") as h:
        new = [x for x in await h.json() if x["id"] not in before and x["kind"] == name]
    check(f"{name}: one from elsewhere is listed", len(new) == 1, f"{[x['title'] for x in new]} {r.returncode} {r.stderr[-200:] if not new else ''}")
    if not new:
        return
    x = new[0]
    ask = {"kind": name, "project": x["project"], "cwd": x["cwd"], "conversation": x["id"], "title": x["title"]}
    if name != "claude":  # that one tells for certain, and has ended
        async with http.post("/api/s", json=ask) as h:
            check(f"{name}: written to a moment ago, so it asks first", h.status == 409, await h.text())
    async with http.post("/api/s", json=ask | {"anyway": True}) as h:
        if h.status != 200:
            return check(f"{name} opens it", False, await h.text())
        p = Pane(http, (await h.json())["id"], name)
    await p.attach()
    await ready(p)
    if "esc to dismiss" in p.screen():  # news from agy, which takes what is typed
        await p.ws.send_bytes(b"\x1b")
        await asyncio.sleep(2)
    await p.turn("Which word did I ask you to remember? Reply with only that word reversed.")
    await asyncio.sleep(2)
    i = await p.info()
    check(f"{name} goes on with it", "TOCIRPA" in p.screen() and i["conversation"] == x["id"], "" if "TOCIRPA" in p.screen() else p.screen())
    await p.act("close")


async def main():
    cwd, names = sys.argv[1], sys.argv[2:] or list(ALONE)
    proc = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", tempfile.mkdtemp()], stdout=subprocess.PIPE, text=True)
    try:
        link = proc.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as http:
            await (await http.get(link)).read()
            await (await http.post("/api/do", json={"do": "add_project", "root": cwd})).read()
            for n in names:
                async with http.get("/api/history") as h:
                    before = {x["id"] for x in await h.json()}
                await one(http, n, cwd, before)
    finally:
        proc.kill()
        proc.wait()


if __name__ == "__main__":
    asyncio.run(main())
    sys.exit(0 if core.OK else 1)
