"""A fake GitHub CLI and fake Claude; no live PR or login.

    python bench/ci_wait.py
"""
import asyncio
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from contextlib import asynccontextmanager
from pathlib import Path

import aiohttp
from core import ROOT
from now import FORWARD

PORT = 18847
BASE = f"http://127.0.0.1:{PORT}"
FAKE = """
import json
from pathlib import Path
import sys

root = Path(__file__).parent
assert sys.argv[1:3] == ["pr", "checks"] and sys.argv[4:] == ["--json", "name,bucket"]
pr = sys.argv[3]
with (root / "gh.log").open("a") as f:
    print(pr, file=f)
if pr == "99":
    sys.exit("PR not found")
state = json.loads((root / "checks.json").read_text())[pr]
if state == "empty":
    sys.exit("no checks reported on the 'test' branch")
rows = [{"name": "fixture check " + pr, "bucket": "pass" if state == "grown" else state}]
if state == "grown":
    rows.append({"name": "one that needed it", "bucket": "pending"})
if state == "fail":
    rows.append({"name": "still running", "bucket": "pending"})
print(json.dumps(rows))
sys.exit({"pending": 8, "grown": 8, "fail": 1}.get(state, 0))
"""


async def until(look, timeout=35):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if result := look():
            return result
        await asyncio.sleep(.1)
    raise AssertionError("expected condition did not arrive")


@asynccontextmanager
async def run(tmp, env):
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT),
                          "--data", tmp / "data", "--idle-s", "0", "--low-mb", "0"],
                         env=env, stdout=subprocess.PIPE, text=True)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            async with h.get(link) as r:
                r.raise_for_status()
            yield h
    finally:
        p.kill()
        p.wait()


def lines(file):
    return file.read_text(encoding="utf-8").splitlines() if file.exists() else []


async def main(tmp):
    fake, home, work = (tmp / n for n in ("bin", "home", "work"))
    for d in (fake, home, work):
        d.mkdir()
    subprocess.run(["git", "init", "-q", work], check=True)
    (fake / "checks.py").write_text(FAKE, encoding="utf-8")
    shutil.copy(ROOT / "bench/fake_claude.py", fake)
    for source, exe in (("checks.py", "gh.exe"), ("fake_claude.py", "claude.exe")):
        (fake / "forward.rs").write_text(FORWARD.replace("PYTHON", json.dumps(sys.executable))
                                         .replace("FAKE", json.dumps(str(fake / source))))
        subprocess.run(["rustc", "-o", fake / exe, fake / "forward.rs"], check=True)
    fixture = {"1": "pass", "2": "fail", "3": "pending", "4": "pending", "5": "pending"}
    states = fake / "checks.json"
    states.write_text(json.dumps(fixture))
    saved = tmp / "data/sessions.json"
    mcp = "t" * 40
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("UTATANE", "CLAUDE", "CODEX", "GH_"))}
    env.update(PATH=f"{fake};{os.environ['PATH']}", USERPROFILE=str(home), UTATANE_MCP_TOKEN=mcp)
    log = lambda: [json.loads(l) for l in lines(fake / "claude.jsonl")]

    async with run(tmp, env) as h:
        async def start():
            async with h.post("/api/s", json={"kind": "claude", "cwd": str(work)}) as r:
                r.raise_for_status()
                sid = (await r.json())["id"]
            return await until(lambda: next((x for x in log() if x["session"] == str(sid) and x["what"] == "start"), None))

        async def call(me, name, **args):
            data = {"jsonrpc":"2.0", "id":1, "method":"tools/call", "params":{"name":name, "arguments":args}}
            head = {"Authorization": f"Bearer {mcp}", "X-Utatane-Session": me["session"], "X-Utatane-Key": me["key"]}
            async with aiohttp.request("POST", BASE + "/mcp/utatane", json=data, headers=head) as r:
                reply = (await r.json())["result"]
                return reply["isError"], reply["content"][0]["text"]

        first = await start()
        assert (await call(first, "resume_later", pr=1, minutes=1, text="invalid"))[0]
        assert (await call(first, "resume_later", pr=99, text="unknown"))[0]
        assert not (await call(first, "resume_later", pr=2, text="report-2"))[0]
        await until(lambda: any(x["what"] == "turn" and "report-2" in x["text"] and "進行中" in x["text"] for x in log()))
        assert not (await call(first, "resume_later", pr=3, text="cancelled"))[0]
        error, listed = await call(first, "queued_messages")
        assert not error and "when the checks of PR #3 end" in listed
        cancelled = next(q["message"] for q in map(json.loads, listed.splitlines()) if q["text"] == "cancelled")
        async with h.post("/api/do", json={"do": "cancel", "n": cancelled}) as r:
            r.raise_for_status()

        for pr, label in ((1, "grows"), (4, "after-restart"), (5, "deadline")):
            me = await start()
            assert not (await call(me, "resume_later", pr=pr, text=label))[0]
        await until(lambda: saved.exists() and {q.get("ci") for q in json.loads(saved.read_text(encoding="utf-8"))["queue"]} >= {1, 4, 5})

    # Move the test clock's persisted deadlines, with the test core stopped.
    data = json.loads(saved.read_text(encoding="utf-8"))
    for q in data["queue"]:
        q["ci_checked"] = 0
        if q.get("ci") == 5:
            q["at"] = int(time.time()) - 1
    saved.write_text(json.dumps(data))
    fixture.update({"1":"grown", "3":"pass", "4":"pass"})
    states.write_text(json.dumps(fixture))
    async with run(tmp, env) as h:
        for phrase, status in (("after-restart", "成功"), ("deadline", "2 時間たっても終わっていません")):
            good = lambda: [x for x in log() if x["what"] == "turn" and phrase in x["text"] and status in x["text"]]
            assert len(await until(good, 80)) == 1
        calls = lines(fake / "gh.log")
        # Once when asked, and two that agree.
        assert calls.count("3") == 1 and calls.count("4") == 3 and calls.count("5") == 1, calls
        # Its first look saw one check, and that passed. Then came another.
        told = lambda: [x for x in log() if x["what"] == "turn" and "grows" in x["text"]]
        assert not told()
        fixture["1"] = "pass"
        states.write_text(json.dumps(fixture))
        assert "成功" in (await until(told, 150))[0]["text"]
        async with h.post("/api/do", json={"do": "restore", "n": cancelled}) as r:
            r.raise_for_status()
        await until(lambda: any(x["what"] == "turn" and "cancelled" in x["text"] and "成功" in x["text"] for x in log()), 150)
    print("passed fake CI success, a check that came later, failure, cancellation, restoration, restart and deadline")


if __name__ == "__main__":
    # The agents end a moment after the core, and hold their files until then.
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
        asyncio.run(main(Path(d)))
