"""What a CLI asks before it takes messages: left to the user, shown as waiting, and the
message goes once after the answer. The user's consent covers Codex updates. Uses
a stand-in for Codex and its own homes,
so it costs nothing and touches no settings. Needs aiohttp, and rustc for the stand-in.

    python bench/startup.py
"""
import asyncio
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
from core import ROOT, check
import core

PORT = 18819
BASE = f"http://127.0.0.1:{PORT}"
FORWARD = """fn main() {
    let here = std::env::current_exe().unwrap().ancestors().nth(4).unwrap().join("fake_codex.py");
    let s = std::process::Command::new(PYTHON).arg("-B").arg(here).args(std::env::args_os().skip(1)).status().unwrap();
    std::process::exit(s.code().unwrap_or(1));
}"""


async def main():
    tmp = Path(tempfile.mkdtemp()).resolve()
    fake, home = tmp / "fake", tmp / "home"
    exe = fake / "node_modules/@openai/codex/codex.exe"
    for d in (exe.parent, home, tmp / "codex", *(tmp / n for n in "abn")):
        d.mkdir(parents=True)
    shutil.copy(ROOT / "bench/fake_codex.py", fake)
    (tmp / "f.rs").write_text(FORWARD.replace("PYTHON", json.dumps(sys.executable)))
    subprocess.run(["rustc", "-o", exe, tmp / "f.rs"], check=True)
    (fake / "codex.cmd").write_text('@"%~dp0node_modules\\@openai\\codex\\codex.exe" %*\n')
    (fake / "version").write_text("1.0.0")
    config = f"[projects.'{tmp / 'n'}']\ntrust_level = \"untrusted\"\n"
    (tmp / "codex/config.toml").write_text(config)
    env = os.environ | {"PATH": f"{fake};{os.environ['PATH']}", "USERPROFILE": str(home), "CODEX_HOME": str(tmp / "codex")}

    def log(what=None):
        f = fake / "log.jsonl"
        all = [json.loads(x) for x in f.read_text(encoding="utf-8").splitlines()] if f.exists() else []
        return [x for x in all if what in (None, x["what"])]

    def prompts(word):
        return sum(word in x["text"] for x in log("prompt"))

    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", tmp / "data"], stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()

            async def do(**c):
                async with h.post("/api/do", json=c) as r:
                    assert r.status < 300, await r.text()

            async def start(folder):
                async with h.post("/api/s", json={"kind": "codex", "cwd": str(folder)}) as r:
                    assert r.status == 200, await r.text()
                    return (await r.json())["id"]

            async def info(sid):
                async with h.get("/api/s") as r:
                    return next(s for s in await r.json() if s["id"] == sid)

            async def until(f, cap):
                end = time.monotonic() + cap
                while time.monotonic() < end:
                    v = f()
                    if v := await v if asyncio.iscoroutine(v) else v:
                        return v
                    await asyncio.sleep(0.3)

            async def asked(sid):
                i = await info(sid)
                return i["doing"] == "waiting" and i["ask"]

            async def queue():
                ws = await h.ws_connect("/live")
                q = (await ws.receive_json())["queue"]
                await ws.close()
                return q

            async def type_(sid, keys):
                ws = await h.ws_connect(f"/ws/{sid}")
                await ws.send_str("[120,40]")
                await ws.send_bytes(keys)
                await asyncio.sleep(0.5)
                await ws.close()

            async def listed(sid):
                me = next(x for x in log("screen") if x["session"] == str(sid))
                m = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "list_sessions", "arguments": {"all": True}}}
                head = {"Authorization": f"Bearer {me['mcp']}", "X-Utatane-Session": str(sid), "X-Utatane-Key": me["key"]}
                # Not `h`: a browser's Origin is refused at this door.
                async with aiohttp.request("POST", BASE + "/mcp/utatane", json=m, headers=head) as r:
                    body = await r.json()
                return next(x["doing"] for x in map(json.loads, body["result"]["content"][0]["text"].splitlines()) if x["id"] == sid)

            print("without consent")
            await do(do="add_project", root=str(tmp / "a"))
            a = await start(tmp / "a")
            await do(do="queue", id=a, text="PLUM")
            check("a session that asks first is shown as waiting", await until(lambda: asked(a), 30))
            check("and no button can answer it", not (await info(a))["ask"]["plain"])
            check("list_sessions says so", await listed(a) == "waiting for the user", await listed(a))
            await asyncio.sleep(8)
            check("nothing answered it", not log("trust"))
            q = await queue()
            check("its message waits and has not failed", len(q) == 1 and not q[0]["failed"], q)
            await type_(a, b"1\r")
            check("the message goes once the user has answered", await until(lambda: prompts("PLUM"), 30))
            await asyncio.sleep(10)
            check("and only once", prompts("PLUM") == 1 and not await queue())
            i = await info(a)
            check("it waits no longer", i["doing"] == "idle" and not i["ask"], i["doing"])

            b = await start(tmp / "b")
            for w in ("ONE", "TWO"):
                await do(do="queue", id=b, text=w)
            await until(lambda: asked(b), 30)
            await type_(b, b"2\r")
            await asyncio.sleep(8)
            q = await queue()
            check("a no fails the messages and is not asked again", len(q) == 2 and all(x["failed"] for x in q) and sum(x["cwd"] == str(tmp / "b") for x in log("screen")) == 1, q)
            check("Codex was told nothing about trust or updates", not any("projects=" in s or "check_for_update" in s for x in log("start") for s in x["args"]))
            c = await start(tmp / "b")
            await until(lambda: asked(c), 30)
            await type_(c, b"2\r")
            async def ended():
                return (await info(c))["state"] == "exited"
            check("it ends at a no, with nothing waiting", await until(ended, 20))
            await do(do="queue", id=c, text="LATER")
            again = await until(lambda: asked(c), 30)
            q = [x for x in await queue() if x["session"] == c]
            check("a message from after that no starts it again, and waits at the question", again and len(q) == 1 and not q[0]["failed"], q)
            for s in (a, b, c):
                await h.post(f"/api/s/{s}/close")

            print("with consent")
            async with h.get("/api/options") as r:
                o = await r.json()
            check("it is off until the user agrees", o["consent"] is False)
            for f in (home, tmp / "n", Path(tmp.anchor)):
                await do(do="add_project", root=str(f))
            await h.post("/api/options", json={"consent": True, "status_line": True, "args": {}})
            before = len(log("trust"))
            a = await start(tmp / "a")
            check("an added folder still asks with updates on", await until(lambda: asked(a), 30))
            check("no policy was sent to the shared server", not any(s.startswith("projects=") for x in log("start") for s in x["args"]))
            check("update consent sends no input to the question", not (await info(a))["ask"]["plain"] and len(log("trust")) == before)
            async with h.post(f"/api/s/{a}/close") as r:
                assert r.status == 204, await r.text()
            (fake / "trusted-folders.json").write_text(json.dumps([str(tmp / "a")]), encoding="utf-8")
            before = len(log("trust"))
            a = await start(tmp / "a")
            await do(do="queue", id=a, text="PEAR")
            check("a folder trusted in Codex starts without the question", await until(lambda: prompts("PEAR"), 30) and len(log("trust")) == before)
            check("and its screen does not offer updates", any("check_for_update_on_startup=false" in x["args"] for x in log("start")))
            async def idle():
                return (await info(a))["doing"] == "idle"

            native = (await info(a))["conversation"]
            assert await until(idle, 20)
            async with h.post(f"/api/s/{a}/sleep", json={}) as r:
                assert r.status == 204, await r.text()
            await do(do="queue", id=a, text="AFTER SLEEP")
            check("the resumed conversation receives the message", await until(lambda: prompts("AFTER SLEEP"), 30))
            resumed = log("resumed")
            check("resume preserves the conversation and sets its current directory", len(resumed) == 1
                  and resumed[0]["id"] == native and resumed[0]["cwd"] == str(tmp / "a")
                  and 'tui.resume_cwd="current"' in resumed[0]["args"], resumed)
            assert await until(idle, 20)
            check("one delivery after resume", prompts("AFTER SLEEP") == 1)

            b, n = await start(tmp / "b"), await start(tmp / "n")
            check("a folder not added still asks", await until(lambda: asked(b), 30))
            check("so does one the user told Codex not to trust", await until(lambda: asked(n), 30))
            await do(do="queue", id=a, text="APPROVE")
            check("a command is still for the user to allow", await until(lambda: asked(a), 30))
            await asyncio.sleep(6)
            check("and nothing allowed it", not log("answer") and (await info(a))["ask"]["plain"])
            check("no update while Codex runs", not any(x["args"] == ["update"] for x in log("start")))
            for s in (a, b, n):
                await h.post(f"/api/s/{s}/close")

            print("updates (a few minutes)")
            record, version = tmp / "data/codex.json", fake / "version"
            updates = lambda: sum(x["args"] == ["update"] for x in log("start"))
            last = lambda: json.loads(record.read_text()) if record.exists() else {}
            again = lambda **k: record.write_text(json.dumps(last() | {"at": 0} | k))
            check("Codex is updated once nobody uses it", await until(lambda: last().get("to") == "codex-cli 2.0.0", 240), last())
            async with h.get("/api/options") as r:
                check("and the settings say from what to what", (await r.json())["codex"]["from"] == "codex-cli 1.0.0")
            version.write_text("1.0.0")
            again()
            await asyncio.sleep(75)
            check("whoever went back stays there", updates() == 1 and version.read_text() == "1.0.0")
            (fake / "broken").touch()
            again(**{"from": "", "to": ""})
            check("a failure is told", await until(lambda: "no network" in last().get("failed", ""), 90), last())
            a = await start(tmp / "a")
            await do(do="queue", id=a, text="FIG")
            check("and the version there goes on", await until(lambda: prompts("FIG"), 30) and version.read_text() == "1.0.0")
            check("Codex's own settings are as they were", (tmp / "codex/config.toml").read_text() == config)
    finally:
        p.kill()
        p.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
