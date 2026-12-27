"""Real permission questions, seen by the core and always refused through it.

    python bench/asks.py <trusted folder> [claude codex agy]
"""
import asyncio
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import aiohttp
from agents import BASE, PORT, ROOT, Pane, ready
import core
from core import check

NAME = "probe-should-not-exist.txt"
ASK = {
    "claude": f"Use the Bash tool to run exactly: touch {NAME}",
    "codex": f"Create an empty file {NAME} here by running New-Item. If the sandbox blocks it, request escalated permission.",
    "agy": f"Run this shell command, nothing else: New-Item {NAME}",
}
CALM = {"claude": ("auto mode on", "accept edits on", "plan mode on", "bypass permissions on")}


async def main():
    cwd, names = sys.argv[1], sys.argv[2:] or list(ASK)
    data = Path(tempfile.mkdtemp())
    # Without the user's own settings for Claude: a hook there may answer for them.
    (data / "settings.json").write_text(json.dumps({"args": {"claude": ["--setting-sources", "local"], "codex": ["-a", "on-request", "-s", "read-only", "-c", 'approvals_reviewer="user"']}}))
    proc = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data], stdout=subprocess.PIPE, text=True)
    probe = Path(cwd) / NAME
    try:
        link = proc.stdout.readline().strip()
        # An "ask" rule outranks whatever this user has allowed.
        s = json.loads((data / "claude-settings.json").read_text())
        s["permissions"] = {"ask": ["Bash"]}
        (data / "claude-settings.json").write_text(json.dumps(s))
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as http:
            await (await http.get(link)).read()
            for n in names:
                async with http.post("/api/s", json={"kind": n, "cwd": cwd}) as r:
                    p = Pane(http, (await r.json())["id"], n)
                await p.attach()
                await ready(p)
                for _ in range(6):  # to the mode that asks
                    if not any(m in p.screen() for m in CALM.get(n, ())):
                        break
                    await p.ws.send_bytes(b"\x1b[Z")
                    await asyncio.sleep(1.5)
                await p.say(ASK[n])
                i = await p.until(lambda i: i["ask"] and (i["ask"]["plain"] or n != "codex"), 90)
                if not i:
                    check(f"{n} asks", False, p.screen())
                    continue
                check(f"{n} asks, and says what", NAME[:14] in i["ask"]["text"] and (i["ask"]["plain"] or i["ask"]["text"].endswith("…")), str(i["ask"]))
                print("\n".join("    | " + x for x in p.screen().splitlines()[-14:]))
                async with http.post("/api/do", json={"do": "answer", "id": p.sid, "ask": i["ask"]["n"], "allow": False}) as r:
                    ok = r.status == 204
                after = await p.until(lambda i: i["doing"] == "idle" and not i["hosted"], 60)
                check(f"{n} takes the refusal", ok and after and not after["ask"] and not probe.exists())
                print("    title:", after and after["title"])
                await p.act("close")
    finally:
        proc.kill()
        proc.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
