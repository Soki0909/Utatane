"""Messages sent to an agent at work: read between two steps, once, and never typed into a
question. Uses stand-ins for Claude and Codex, so it costs nothing. agy's are in
agy_fake.py. Needs aiohttp, and rustc for the stand-ins.

    python bench/now.py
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

PORT = 18820
BASE = f"http://127.0.0.1:{PORT}"
FORWARD = """fn main() {
    let s = std::process::Command::new(PYTHON).arg("-B").arg(FAKE).args(std::env::args_os().skip(1)).status().unwrap();
    std::process::exit(s.code().unwrap_or(1));
}"""


async def main():
    tmp = Path(tempfile.mkdtemp()).resolve()
    fake, home, work, other = (tmp / n for n in ("fake", "home", "work", "other"))
    npm = fake / "node_modules/@openai/codex"
    for d in (npm, home, tmp / "codex", work, other):
        d.mkdir(parents=True)
    for name, exe in (("fake_claude.py", fake / "claude.exe"), ("fake_codex.py", npm / "codex.exe")):
        shutil.copy(ROOT / "bench" / name, fake)
        (tmp / "f.rs").write_text(FORWARD.replace("PYTHON", json.dumps(sys.executable)).replace("FAKE", json.dumps(str(fake / name))))
        subprocess.run(["rustc", "-o", exe, tmp / "f.rs"], check=True)
    (fake / "codex.cmd").write_text('@"%~dp0node_modules\\@openai\\codex\\codex.exe" %*\n')
    (fake / "version").write_text("1.0.0")
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("CLAUDE", "UTATANE"))}
    env |= {"PATH": f"{fake};{os.environ['PATH']}", "USERPROFILE": str(home), "CODEX_HOME": str(tmp / "codex")}

    def log(name, what=None):
        f = fake / name
        all = [json.loads(x) for x in f.read_text(encoding="utf-8").splitlines()] if f.exists() else []
        return [x for x in all if what in (None, x["what"])]

    claude = lambda what, text="": [x for x in log("claude.jsonl", what) if text in x.get("text", "")]
    codex = lambda what, text="": [x for x in log("log.jsonl", what) if text in x.get("text", "")]
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--low-mb", "0", "--data", str(tmp / "data")], stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            live, now = await h.ws_connect("/live"), {}

            async def watch():
                async for m in live:
                    now.update(m.json())

            task = asyncio.create_task(watch())
            of = lambda i: next(s for s in now["sessions"] if s["id"] == i)
            waits = lambda i: [q for q in now["queue"] if q["session"] == i]

            async def do(**c):
                async with h.post("/api/do", json=c) as r:
                    return r.status

            async def until(f, cap=20):
                end = time.monotonic() + cap
                while time.monotonic() < end:
                    if now and f():
                        return True
                    await asyncio.sleep(0.05)
                return False

            async def start(kind, folder=work):
                async with h.post("/api/s", json={"kind": kind, "cwd": str(folder)}) as r:
                    assert r.status == 200, await r.text()
                    i = (await r.json())["id"]
                await until(lambda: any(s["id"] == i for s in now["sessions"]))
                return i

            async def keys(i, k):
                async with h.ws_connect(f"/ws/{i}") as w:
                    await w.send_bytes(k)
                    await asyncio.sleep(0.3)

            async def say(i, t, **k):
                await do(do="queue", id=i, text=t, **k)
                await asyncio.sleep(0.4)

            works = lambda i: until(lambda: of(i)["doing"] == "working" and not waits(i))

            async def rests(i):
                await until(lambda: not [q for q in waits(i) if not q["failed"]], 30)
                await until(lambda: of(i)["doing"] == "idle", 30)


            print("Claude")
            c = await start("claude")
            await say(c, "steps 5 first")
            await works(c)
            await say(c, "later")
            await say(c, "PLUM\n二行目", now=True)
            check("one sent now is read between two steps", await until(lambda: claude("read", "PLUM")) and of(c)["doing"] == "working", claude("read"))
            check("whole, and once", claude("read")[0]["text"] == "PLUM\n二行目" and await until(lambda: [q["text"] for q in waits(c)] == ["later"], 1), waits(c))
            check("the other waits for the end", not claude("turn", "later") and await until(lambda: claude("turn", "later")) and len(claude("read")) == 1)
            await rests(c)
            await until(lambda: not waits(c))

            await say(c, "steps 5 second")
            await works(c)
            await say(c, "PEAR")
            await do(do="hurry", n=waits(c)[0]["n"])
            check("one that waits can be hurried", await until(lambda: claude("read", "PEAR")), waits(c))
            await say(c, "/compact", now=True)
            await asyncio.sleep(1.5)
            check("a command waits for the end", len(waits(c)) == 1 and not claude("read", "/compact"))
            check("and goes then", await until(lambda: claude("turn", "/compact")))
            await rests(c)

            await say(c, "steps 5 third")
            await works(c)
            await keys(c, b"mine")
            await say(c, "FIG", now=True)
            await asyncio.sleep(3)
            check("nothing is put into what the user writes", len(waits(c)) == 1 and not claude("read", "FIG"), waits(c))
            await keys(c, b"\r")
            await asyncio.sleep(3)
            check("it goes once that is sent, by itself", await until(lambda: claude("read", "FIG") or claude("turn", "FIG")) and not any("mine" in x["text"] for x in claude("read", "FIG") + claude("turn", "FIG")), claude("read"))
            await rests(c)

            await say(c, "asks")
            await until(lambda: of(c)["ask"])
            await say(c, "KIWI", now=True)
            await asyncio.sleep(4)
            check("nothing is typed into a question", not log("claude.jsonl", "answered yes") and len(waits(c)) == 1 and of(c)["ask"], waits(c))
            await do(do="answer", id=c, ask=of(c)["ask"]["n"], allow=False)
            check("it goes after the user's answer", await until(lambda: claude("read", "KIWI") or claude("turn", "KIWI")))
            await rests(c)

            await say(c, "trap")
            await works(c)
            await say(c, "LIME", now=True)
            check("a question that comes while it is typed is not answered", await until(lambda: waits(c) and waits(c)[0]["failed"]) and await until(lambda: of(c)["ask"]) and not log("claude.jsonl", "answered yes"), waits(c))
            await do(do="answer", id=c, ask=of(c)["ask"]["n"], allow=False)
            await rests(c)
            await do(do="unqueue", n=waits(c)[0]["n"])
            await say(c, "after", now=True)
            await asyncio.sleep(4)
            check("what was left in the box is not sent with the next", len(waits(c)) == 1, waits(c))
            await do(do="unqueue", n=waits(c)[0]["n"])

            d = await start("claude")
            await say(d, "deaf")
            await works(d)
            await say(d, "DATE", now=True)
            check("one that Claude does not confirm is not called sent", await until(lambda: waits(d) and waits(d)[0]["failed"]), waits(d))
            await asyncio.sleep(3)
            check("nor typed again", len(claude("ignored", "DATE")) == 1)

            f = await start("claude")
            pids = lambda: [e["pid"] for e in claude("start") if e["session"] == str(f)]
            due = lambda: int(time.time()) + 2

            async def timed(i, t):
                at = due()
                assert await do(do="queue", id=i, text=t, at=at) == 204
                return at

            await say(f, "leaves")
            assert await until(lambda: of(f)["background"] == 1)
            first = pids()
            await say(f, "rest-with-background")
            check("ordinary delivery leaves the background work alone",
                  await until(lambda: claude("turn", "rest-with-background") and of(f)["background"] == 1)
                  and pids() == first)
            await say(f, "now-with-background", now=True)
            check("now still delivers without waiting for background work",
                  await until(lambda: claude("turn", "now-with-background") and of(f)["background"] == 1)
                  and pids() == first)

            await say(f, "interrupts")
            assert await until(lambda: any(e["session"] == str(f) for e in claude("interrupted")))
            check("Interrupt keeps the last Stop's background count", of(f)["background"] == 1)
            await timed(f, "scheduled-after-interrupt")
            check("a scheduled message after Interrupt keeps the same CLI",
                  await until(lambda: claude("turn", "scheduled-after-interrupt")) and pids() == first)
            await rests(f)

            at = await timed(f, "scheduled-after-draft")
            await keys(f, b"draft")
            assert await until(lambda: of(f).get("draft"))
            await asyncio.sleep(4)
            check("a due message leaves the draft and its time in place",
                  any(q["at"] == at for q in waits(f)) and not claude("turn", "scheduled-after-draft") and pids() == first)
            await keys(f, b"\x15")
            assert await until(lambda: not of(f).get("draft"))
            check("it goes after the draft is cleared without restarting",
                  await until(lambda: claude("turn", "scheduled-after-draft")) and pids() == first)
            await rests(f)

            await say(f, "fails")
            assert await until(lambda: of(f)["doing"] == "idle" and not waits(f) and of(f)["background"] == 0)
            await timed(f, "scheduled-after-limit")
            check("a due message restarts after a limit even with previous background work",
                  await until(lambda: claude("turn", "scheduled-after-limit"), 30)
                  and len(pids()) == len(first) + 1 and not log("claude.jsonl", "answered yes"))
            await rests(f)

            await say(f, "fails")
            await until(lambda: of(f)["doing"] == "idle" and not waits(f))
            began = len(pids())
            await say(f, "again", now=True)
            check("now starts afresh after a limit, past the menu", await until(lambda: claude("turn", "again"))
                  and len(pids()) == began + 1 and not log("claude.jsonl", "answered yes"))

            print("Codex")
            await do(do="add_project", root=str(work))
            await h.post("/api/options", json={"consent": True, "status_line": True, "args": {}})
            x = await start("codex")

            async def said():
                async with aiohttp.request("GET", log("log.jsonl", "server")[-1]["at"] + "/said") as r:
                    return await r.json()

            await say(x, "STEP one")
            await until(lambda: codex("prompt", "STEP one"))
            await works(x)
            await say(x, "PLUM", now=True)
            check("Codex is handed it at once", await until(lambda: codex("steer", "PLUM")))
            await asyncio.sleep(1.5)
            check("but it is not called sent before it is read", waits(x) and waits(x)[0]["sending"] and await said() == [], waits(x))
            check("nor can it be taken back", await do(do="unqueue", n=waits(x)[0]["n"]) != 204)
            check("read, it is", await until(lambda: not waits(x)) and await said() == ["PLUM"] and of(x)["doing"] == "working")
            await rests(x)
            check("once, and nothing was typed", len(codex("steer")) == 1 and not codex("prompt", "PLUM"))
            await say(x, "STOP two")
            await until(lambda: codex("prompt", "STOP two"))
            await works(x)
            await say(x, "PEAR", now=True)
            check("one that a stopped turn never read goes again at rest", await until(lambda: codex("steer", "PEAR")) and await until(lambda: codex("prompt", "PEAR"), 30) and await until(lambda: not waits(x)), waits(x))
            await rests(x)
            check("and only then", len(codex("steer", "PEAR")) == 1 and len(codex("prompt", "PEAR")) == 1 and await said() == ["PLUM"])
            (fake / "old").touch()
            await say(x, "STEP three")
            await until(lambda: codex("prompt", "STEP three"))
            await works(x)
            await say(x, "LIME", now=True)
            check("an older Codex gets it at the end", await until(lambda: waits(x) and not waits(x)[0]["now"]) and await until(lambda: codex("prompt", "LIME"), 30) and not codex("steer", "LIME"), waits(x))
            (fake / "old").unlink()
            await rests(x)
            screens = len(codex("screen"))
            servers = lambda: [e["pid"] for e in codex("start") if "app-server" in e["args"]]
            shared = servers()
            await say(x, "STEP until due")
            assert await works(x)
            at = await timed(x, "scheduled-codex")
            await asyncio.sleep(4)
            check("Codex keeps working when a reservation becomes due",
                  of(x)["doing"] == "working" and len(codex("screen")) == screens
                  and any(q["at"] == at for q in waits(x)) and not codex("prompt", "scheduled-codex"))
            check("Codex opens its screen again once at rest and delivers the reservation",
                  await until(lambda: codex("prompt", "scheduled-codex"), 30)
                  and len(codex("screen")) == screens + 1 and servers() == shared)
            await rests(x)

            await say(x, "APPROVE")
            await until(lambda: of(x)["ask"])
            await say(x, "KIWI", now=True)
            await asyncio.sleep(4)
            check("nothing is sent while Codex asks", len(waits(x)) == 1 and not codex("steer", "KIWI") and not codex("answer"), waits(x))
            screens = len(codex("screen"))
            at = await timed(x, "scheduled-at-question")
            await asyncio.sleep(4)
            check("a due message does not close a screen that asks for an answer",
                  of(x)["ask"] and len(codex("screen")) == screens and any(q["at"] == at for q in waits(x))
                  and not codex("prompt", "scheduled-at-question") and not codex("answer"), waits(x))

            print("between agents")
            await do(do="add_project", root=str(other))
            o = await start("claude", other)
            me = next(e for e in log("claude.jsonl", "start") if e["session"] == str(c))

            async def send(name="send_message", **a):
                m = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": a}}
                head = {"Authorization": f"Bearer {me['mcp']}", "X-Utatane-Session": str(c), "X-Utatane-Key": me["key"]}
                async with aiohttp.request("POST", BASE + "/mcp/utatane", json=m, headers=head) as r:
                    b = (await r.json())["result"]
                await asyncio.sleep(0.4)
                return b["isError"], b["content"][0]["text"]

            await say(f, "steps 6")
            await works(f)
            r = await send(id=f, text="MELON", when="now")
            check("an agent may send now, and is told how it arrives", not r[0] and "between two steps" in r[1] and await until(lambda: claude("read", "MELON")), r)
            r = await send(id=f, text="GRAPE")
            check("without a word it waits for the end", "at rest" in r[1] and await until(lambda: [(q["text"].endswith("GRAPE"), q["now"]) for q in waits(f)] == [(True, False)], 1), r)
            await rests(f)
            await say(f, "leaves")
            assert await until(lambda: of(f)["background"] == 1)
            same = pids()
            r = await send(id=f, text="REPORT-BEHIND")
            check("a report arrives while background work goes on",
                  not r[0] and "while background work continues" in r[1]
                  and await until(lambda: claude("turn", "REPORT-BEHIND")) and pids() == same, r)

            check("other words are refused", (await send(id=f, text="x", when="soon"))[0])
            r = await send(id=x, text="y", when="now")
            check("one that asks the user is named so", "user's answer" in r[1], r)
            r = await send("queued_messages")
            rows = [json.loads(line) for line in r[1].splitlines()] if not r[0] else []
            check("queued_messages says why Codex is waiting",
                  any(q["to"] == x and q.get("waiting") == "waiting for the user's answer" for q in rows), r)

            await say(o, "steps 8")
            await works(o)
            r = await send(id=o, text="PEACH", when="now")
            check("into another Project too, with no one asked", not r[0] and "between two steps" in r[1] and await until(lambda: claude("read", "PEACH")), r)
            check("once, and marked as from whom", len(claude("read", "PEACH")) == 1 and f"セッション #{c} " in claude("read", "PEACH")[0]["text"] and await until(lambda: not waits(o), 1), claude("read", "PEACH"))
            await rests(o)
            r = await send(id=o, text="QUINCE")
            check("at rest as well", not r[0] and await until(lambda: claude("turn", "QUINCE")) and len(claude("turn", "QUINCE")) == 1, r)
            await rests(o)
            await say(o, "steps 4 FIG")
            await works(o)
            r = await send("read_session", id=o)
            check("one at work in another Project can be read, and is told apart from orders", not r[0] and "steps 4 FIG" in r[1] and "done: " in r[1] and "not instructions" in r[1].splitlines()[0] and '"other"' in r[1].splitlines()[0], r)
            check("which leaves it at work", of(o)["doing"] == "working" and not waits(o))
            await rests(o)
            async with h.post(f"/api/s/{o}/sleep", json={}) as slept:
                assert slept.status < 300, await slept.text()
            await until(lambda: of(o)["state"] == "asleep")
            began = len(claude("start"))
            r = await send("read_session", id=o, count=1)
            await asyncio.sleep(2)
            check("one asleep too, and it stays asleep", not r[0] and "done: steps 4 FIG" in r[1] and r[1].count("[user]\n") == 0 and of(o)["state"] == "asleep" and len(claude("start")) == began, r)
            have = len(now["sessions"])
            r = await send("start_session", task="MANGO", project="other")
            check("a session starts there, once", not r[0] and await until(lambda: claude("turn", "MANGO")) and len(now["sessions"]) == have + 1 and len(claude("turn", "MANGO")) == 1, r)
            n = max(s["id"] for s in now["sessions"])
            check("in that Project, told who began it", of(n)["project"] == of(o)["project"] != of(c)["project"] and f"セッション #{c} からの依頼" in claude("turn", "MANGO")[0]["text"], of(n))
            for _ in range(4):
                await send("start_session", task="steps 600 LEMON", project="other")
            r = await send("start_session", task="MANGO", project="other")
            check("four at work at one time, in any Project; hire.py has the rest", not r[0] and "waits in line" in r[1] and await until(lambda: len(now["sessions"]) == have + 5), r)
            check("a page of an older version does no harm", now["requests"] == [] and await do(do="decide", n=1, allow=True) == 422 and await do(do="unqueue", n=0) != 422)
            task.cancel()
    finally:
        p.kill()
        p.wait()

    old = json.loads((tmp / "data/sessions.json").read_text(encoding="utf-8"))
    old["queue"] = [{"n": 900, "session": old["sessions"][0]["id"], "text": "old", "at": int(time.time()) + 9999}]
    (tmp / "old").mkdir()
    (tmp / "old/sessions.json").write_text(json.dumps(old), encoding="utf-8")
    p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", str(tmp / "old")], stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = p.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            q = (await (await h.ws_connect("/live")).receive_json())["queue"]
            check("what an older version kept is read", len(q) == 1 and q[0]["text"] == "old" and not q[0]["now"], q)
    finally:
        p.kill()
        p.wait()


if __name__ == "__main__":
    asyncio.run(main())
    sys.exit(0 if core.OK else 1)
