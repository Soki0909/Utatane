"""Sessions that agents ask for past the limit: they wait in line, start once by themselves,
outlive a restart, and who asked is told once. One that is done gives up its place. And the messages that wait: agents and the
user list them, cancel them and put them back. Uses a stand-in for Claude, so it costs
nothing. Needs aiohttp, and rustc for the stand-in.

    python bench/hire.py
"""
import asyncio
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import aiohttp
from core import ROOT, check
import core
from now import FORWARD

PORT = 18821
BASE = f"http://127.0.0.1:{PORT}"


async def main():
    tmp = Path(tempfile.mkdtemp()).resolve()
    fake, home, work, other, gone = (tmp / n for n in ("fake", "home", "work", "other", "gone"))
    for d in (fake, home, work, other, gone):
        d.mkdir()
    shutil.copy(ROOT / "bench/fake_claude.py", fake)
    (tmp / "f.rs").write_text(FORWARD.replace("PYTHON", json.dumps(sys.executable)).replace("FAKE", json.dumps(str(fake / "fake_claude.py"))))
    subprocess.run(["rustc", "-o", fake / "claude.exe", tmp / "f.rs"], check=True)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("CLAUDE", "UTATANE"))}
    env |= {"PATH": f"{fake};{os.environ['PATH']}", "USERPROFILE": str(home), "UTATANE_MCP_TOKEN": "t" * 40}

    def log(what, text=""):
        f = fake / "claude.jsonl"
        all = [json.loads(x) for x in f.read_text(encoding="utf-8").splitlines()] if f.exists() else []
        return [x for x in all if x["what"] == what and text in x.get("text", "")]

    now = {}

    class Core:
        """One run of the core, on the same data every time."""
        def __init__(self, *args):
            self.args = args

        async def __aenter__(self):
            self.p = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", str(tmp / "data"), *self.args], stdout=subprocess.PIPE, text=True, env=env)
            link = self.p.stdout.readline().strip()
            self.h = aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE})
            await (await self.h.get(link)).read()
            live = await self.h.ws_connect("/live")
            now.clear()

            async def watch():
                async for m in live:
                    now.update(m.json())

            self.task = asyncio.create_task(watch())
            await until(lambda: now)
            return self

        async def __aexit__(self, *_):
            self.task.cancel()
            await self.h.close()
            self.p.kill()
            self.p.wait()

        async def do(self, **c):
            async with self.h.post("/api/do", json=c) as r:
                return r.status

        async def start(self):
            async with self.h.post("/api/s", json={"kind": "claude", "cwd": str(work)}) as r:
                return (await r.json())["id"]

    async def until(f, cap=25):
        end = time.monotonic() + cap
        while time.monotonic() < end:
            if f():
                return True
            await asyncio.sleep(0.05)
        return False

    ask = lambda task, **more: call("start_session", task=task, **more)

    async def call(name, **given):
        me = [e for e in log("start") if e["session"] == str(boss)][-1]
        m = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": given}}
        head = {"Authorization": "Bearer " + "t" * 40, "X-Utatane-Session": str(boss), "X-Utatane-Key": me["key"]}
        async with aiohttp.request("POST", BASE + "/mcp/utatane", json=m, headers=head) as r:
            b = (await r.json())["result"]
        return b["isError"], b["content"][0]["text"]

    waiting = lambda: [w["task"] for w in now["wishes"]]
    n_of = lambda task: next(w["n"] for w in now["wishes"] if w["task"] == task)
    # The task itself, given to a new session; and what the one who asked was told of it.
    ran = lambda task: [x for x in log("turn", "\n" + task) if "からの依頼" in x["text"]]
    told = lambda task, what="": [x for x in log("turn", "依頼の内容: " + task) if x["session"] == str(boss) and what in x["text"]]
    ids = lambda: {s["id"] for s in now["sessions"]}

    async with Core("--low-mb", "0") as c:
        await c.do(do="add_project", root=str(other))
        await c.do(do="add_project", root=str(gone))
        boss = await c.start()
        await until(lambda: any(e["session"] == str(boss) for e in log("start")))
        # Asked for at the same moment, so that all look for a place at once.
        r = await asyncio.gather(*(ask(f"TASK{i} steps 600", **({"project": "other"} if i % 2 else {})) for i in range(6)))
        began, wait = [x for x in r if "Started as session" in x[1]], [x for x in r if "waits in line" in x[1]]
        check("of six at once four start and two wait, and the answers say which", len(began) == 4 and len(wait) == 2 and not any(x[0] for x in r) and await until(lambda: len(waiting()) == 2) and len(ids()) == 5, r)
        check("those four have their task", await until(lambda: len(ran("TASK")) == 4), ran("TASK"))
        for t in ("CANCEL", "LATER"):
            await ask(t)
        await ask("NOWHERE", project="gone")
        await ask("LAST", project="other")
        await until(lambda: len(waiting()) == 6)
        line = waiting()
        check("the oldest is first, whatever its Project", line[2:] == ["CANCEL", "LATER", "NOWHERE", "LAST"], line)
        check("a task too long is refused at once", (await ask("x" * (64 << 10)))[0] and len(waiting()) == 6)
        k = n_of("CANCEL")
        check("the user can cancel one", await c.do(do="dismiss", n=k) == 204 and await until(lambda: "CANCEL" not in waiting()))
        check("and who asked is told", await until(lambda: told("CANCEL", "取り消しました")))
        check("one that is gone cannot be cancelled again", await c.do(do="dismiss", n=k) == 409)
        await asyncio.sleep(3)
        check("without a place nothing starts", waiting() == [t for t in line if t != "CANCEL"] and len(ids()) == 5)
        one = next(iter(ids() - {boss}))
        n = n_of(line[0])
        async with c.h.post(f"/api/s/{one}/close", json={}) as r:
            assert r.status == 204
        check("one that ends makes room for the oldest", await until(lambda: len(ran(line[0])) == 1) and await until(lambda: waiting() == [line[1], "LATER", "NOWHERE", "LAST"]) and ran(line[0])[0]["session"] == str(n), waiting())
        check("who asked is told its number", await until(lambda: told(line[0], f"セッション #{n} として始めました")))
        await asyncio.sleep(3)
        check("only one starts", len(ran(line[0])) == 1 and len(waiting()) == 4 and len(ids()) == 5)

    # Every session is asleep now, so there is room, but no memory.
    async with Core("--low-mb", "99999999") as c:
        await asyncio.sleep(4)
        check("a restart keeps the line, and short of memory it waits too", waiting() == [line[1], "LATER", "NOWHERE", "LAST"] and len(ids()) == 5, waiting())
        gone.rmdir()

    async with Core("--low-mb", "0") as c:
        check("with memory they start, in order", await until(lambda: not now["wishes"], 40) and await until(lambda: ran("LAST")), waiting())
        order = [int(ran(t)[0]["session"]) for t in (line[1], "LATER", "LAST")]
        check("each once", order == sorted(order) and all(len(ran(t)) == 1 for t in (line[1], "LATER", "LAST")) and len(ids()) == 8, order)
        check("one that cannot start is told of, with the reason", await until(lambda: told("NOWHERE", "フォルダが見つかりません")) and not ran("NOWHERE"), told("NOWHERE"))
        await until(lambda: told("LAST"))
        await asyncio.sleep(3)
        check("and each is told of once", all(len(told(t)) == 1 for t in (line[0], line[1], "CANCEL", "LATER", "NOWHERE", "LAST")) and not ran("CANCEL"), [len(told(t)) for t in (*line[:2], "CANCEL", "LATER", "NOWHERE", "LAST")])
        await asyncio.sleep(1)

    # The core ended after the session was there, and before it had its task.
    file = tmp / "data/sessions.json"
    kept = json.loads(file.read_text(encoding="utf-8"))
    half = max(s["id"] for s in kept["sessions"])
    kept["queue"], kept["hired"] = [], []
    kept["wishes"] = [{"n": half, "project": kept["projects"][0]["id"], "kind": "claude", "task": "HALF", "by": boss, "starting": True}]
    file.write_text(json.dumps(kept), encoding="utf-8")
    async with Core("--low-mb", "0") as c:
        was = len(kept["sessions"])
        check("one begun before the end goes on as the same session", await until(lambda: len(ran("HALF")) == 1) and ran("HALF")[0]["session"] == str(half) and len(ids()) == was and not now["wishes"], ran("HALF"))
        check("and is told of", await until(lambda: len(told("HALF")) == 1))
    del kept["wishes"], kept["hired"], kept["gone"]
    file.write_text(json.dumps(kept), encoding="utf-8")
    async with Core("--low-mb", "0") as c:
        check("a list of an older version is read", len(ids()) == was and now["wishes"] == [])

    print("a place is free once the work is done")
    of = lambda i: next((s for s in now["sessions"] if s["id"] == i), dict.fromkeys(("state", "doing", "background", "ask")))
    live = lambda *ids: [i for i in ids if of(i)["state"] == "live"]

    async def wake(c):
        """Whoever calls the tools has to run, with the key of this run."""
        had = len(log("start"))
        async with c.h.post(f"/api/s/{boss}/wake", json={}) as r:
            assert r.status < 300, await r.text()
        await until(lambda: len(log("start")) > had)

    async def new(task):
        r = await ask(task)
        assert "Started as session" in r[1], r
        return int(re.search(r"session (\d+)", r[1])[1])

    async def still(task, secs=6):
        """It waits all that time."""
        await until(lambda: task in waiting(), 3)
        end = time.monotonic() + secs
        while time.monotonic() < end and task in waiting():
            await asyncio.sleep(0.1)
        return task in waiting() and not ran(task)

    # One that is done must not be put to sleep by its age here, only for the sake of others.
    async with Core("--low-mb", "0", "--idle-s", "0") as c:
        say = lambda i, t: c.do(do="queue", id=i, text=t)
        await wake(c)
        asks, leaves, steps = await new("asks A"), await new("leaves B"), await new("steps 600 C")
        await until(lambda: of(asks)["ask"] and of(leaves)["background"] and of(steps)["doing"] == "working")
        (fake / "hold").touch()
        fresh = await new("FIRST")
        await ask("NEXT")
        check("one that asks, one with work left behind, one at work and one that starts keep their places", await still("NEXT"), [(of(i)["doing"], of(i)["background"]) for i in (asks, leaves, steps, fresh)])
        await until(lambda: any(q["session"] == fresh for q in now["queue"]))
        assert await c.do(do="cancel", n=next(q["n"] for q in now["queue"] if q["session"] == fresh)) == 204
        await until(lambda: now["gone"])
        await c.do(do="forget", n=now["gone"][0]["n"])
        (fake / "hold").unlink()
        check("so does one at rest that never had its first message", await still("NEXT", 9) and live(fresh) and not ran("FIRST"), of(fresh))
        await say(fresh, "hello")
        check("one that is done gives way, long before its time to sleep", await until(lambda: ran("NEXT")) and not waiting() and of(fresh)["state"] == "asleep", of(fresh))
        await asyncio.sleep(5)
        after = int(ran("NEXT")[0]["session"])
        check("the next starts once", len(ran("NEXT")) == 1 and len(told("NEXT")) == 1)
        check("with none in line, one that is done stays awake", live(after) and of(after)["doing"] == "idle", of(after))
        # More work for one that is done: all four places are taken again.
        await say(fresh, "steps 600 more")
        check("more work for one that is done does not wait", await until(lambda: log("turn", "steps 600 more")))
        async with c.h.ws_connect(f"/ws/{after}") as w:
            await ask("WATCH")
            check("while it works no other starts, and one the user looks at stays awake", await still("WATCH") and live(after), of(after))
            await w.send_bytes(b"x")
            await asyncio.sleep(0.5)
        check("nor does one the user writes in go to sleep", await still("WATCH") and live(after), of(after))
        async with c.h.ws_connect(f"/ws/{after}") as w:
            await w.send_bytes(b"\x7f")
            await asyncio.sleep(0.5)
        check("left alone and empty it does", await until(lambda: not live(after)) and await still("WATCH", 1), of(after))
        await c.do(do="answer", id=asks, ask=of(asks)["ask"]["n"], allow=False)
        check("a place comes with the answer", await until(lambda: ran("WATCH")) and not waiting())
        await asyncio.sleep(5)
        last = int(ran("WATCH")[0]["session"])
        await say(asks, "hello again")
        await until(lambda: log("turn", "hello again") and of(asks)["doing"] == "idle")
        await asyncio.sleep(4)
        mine = (asks, leaves, steps, fresh, after, last)
        was = live(*mine)
        now5 = await new("steps 600 FIFTH")
        check("one that starts at once adds no process either", len(was) == 5 and await until(lambda: live(now5) and len(live(*mine, now5)) == 4) and not live(asks, last), (was, live(*mine, now5)))
        await until(lambda: ran("steps 600 FIFTH"))
        await asyncio.sleep(1)
    async with Core("--low-mb", "0", "--idle-s", "0") as c:
        await wake(c)
        for i, t in ((asks, "steps 600 I"), (leaves, "steps 600 II"), (steps, "steps 600 III"), (after, "fails IV")):
            await say(i, t)
        await until(lambda: all(log("turn", t) for t in ("steps 600 I", "steps 600 III", "fails IV")) and of(leaves)["doing"] == "working")
        r = await ask("AFTER")
        check("after a restart the same are counted, and one that an error stopped too", "waits in line" in r[1] and await still("AFTER"), r)
        async with c.h.post(f"/api/s/{steps}/close", json={}) as r:
            assert r.status == 204
        check("and it starts when there is a place", await until(lambda: len(ran("AFTER")) == 1), (waiting(), [(s["id"], s["state"], s["doing"], s["ask"]) for s in now["sessions"]], now["queue"]))
        await asyncio.sleep(1)

    print("messages that wait")
    waits, undone = (lambda: [q["text"] for q in now["queue"]]), (lambda: [(g["text"], g["who"]) for g in now["gone"]])
    num = lambda text: next(q["n"] for q in now["queue"] + now["gone"] if q["text"] == text)
    came = lambda text: [x for x in log("turn", text) if x["text"] == text]
    async with Core("--low-mb", "0") as c:
        far = next(s["id"] for s in now["sessions"] if s["project"] != next(b["project"] for b in now["sessions"] if b["id"] == boss))
        day = int(time.time()) + 86400
        async def later(i, t, at=day):
            assert await c.do(do="queue", id=i, text=t, at=at) == 204
            await until(lambda: t in waits())
        await wake(c)
        await later(boss, "MINE")
        await later(far, "THEIRS " + "z" * 600)
        n = num("THEIRS " + "z" * 600)
        r = await call("resume_later", text="OWN", minutes=600)
        await until(lambda: "OWN" in waits())
        check("its own reminder names its number", f"message {num('OWN')}" in r[1], r)
        r = await call("queued_messages")
        seen = {x["message"]: x for x in map(json.loads, r[1].splitlines())}
        check("an agent sees what waits for every session", len(seen) == 3 and (seen[n]["to"], seen[n]["project"], seen[n]["from"], seen[n]["failed"]) == (far, "other", "the user", None) and seen[num("OWN")]["from"] == "you" and seen[n]["when"] in ("in 1440 minutes", "in 1439 minutes"), r)
        check("a long text is cut, and said to be", len(seen[n]["text"]) == 500 and seen[n]["cut"] and not seen[num("MINE")]["cut"])
        r = await call("queued_messages", cancel=n)
        check("it can cancel one of the user's", not r[0] and await until(lambda: len(waits()) == 2 and len(undone()) == 1) and undone()[0][1].startswith(f"#{boss} "), (r, undone()))
        own = num("OWN")
        r = await call("queued_messages", cancel=own)
        check("its own needs no way back", not r[0] and await until(lambda: "OWN" not in waits()) and len(undone()) == 1, undone())
        check("one that is gone, or no number, is refused", (await call("queued_messages", cancel=own))[0] and (await call("queued_messages", cancel="all"))[0] and waits() == ["MINE"])
        await c.do(do="cancel", n=num("MINE"))
        check("the user cancels one without editing it", await until(lambda: waits() == [] and ("MINE", None) in undone()))
        check("the list says so when it is empty", (await call("queued_messages"))[1] == "No message waits.")
        await asyncio.sleep(1)
    async with Core("--low-mb", "0") as c:
        check("both can still be put back after a restart", len(undone()) == 2 and waits() == [])
        check("one is, as it was", await c.do(do="restore", n=n) == 204 and await until(lambda: len(waits()) == 1) and (now["queue"][0]["n"], now["queue"][0]["at"], now["queue"][0]["session"]) == (n, day, far), now["queue"])
        check("and only once", await c.do(do="restore", n=n) == 409 and len(waits()) == 1)
        await c.do(do="cancel", n=n)
        await until(lambda: len(undone()) == 2)
        check("the user can clear it away", await c.do(do="forget", n=n) == 204 and await until(lambda: len(undone()) == 1) and await c.do(do="restore", n=n) == 409)
        await later(boss, "SOON", int(time.time()) + 5)
        await c.do(do="cancel", n=num("SOON"))
        await asyncio.sleep(9)
        check("what is cancelled is not sent", not came("SOON"))
        await c.do(do="restore", n=num("SOON"))
        check("put back it is sent", await until(lambda: came("SOON")) and await until(lambda: "SOON" not in waits()))
        await asyncio.sleep(3)
        check("once", len(came("SOON")) == 1 and all(t != "SOON" for t, _ in undone()))
        await until(lambda: next(s["doing"] for s in now["sessions"] if s["id"] == boss) == "idle")
        await c.do(do="queue", id=boss, text="deaf work")
        await until(lambda: came("deaf work"))
        await c.do(do="queue", id=boss, text="HANDED", now=True)
        ok = await until(lambda: any(q["sending"] and q["text"] == "HANDED" for q in now["queue"]))
        k = num("HANDED")
        r = await call("queued_messages", cancel=k)
        check("one that is being handed over cannot be cancelled, by either", ok and r[0] and "渡し始めた" in r[1] and await c.do(do="cancel", n=k) == 409 and "HANDED" in waits(), r)
        await later(far, "LEFT")
        await c.do(do="cancel", n=num("LEFT"))
        async with c.h.post(f"/api/s/{far}/close", json={}) as r:
            assert r.status == 204
        check("a closed session leaves none behind", await until(lambda: all(t != "LEFT" for t, _ in undone())))
    print("startup questions")
    async with Core("--low-mb", "0", "--idle-s", "0") as c:
        boss = await c.start()
        await until(lambda: any(x["session"] == str(boss) for x in log("start")))
        question = other / ".fake-startup-question"
        question.write_text("Do you trust the contents of this directory?", encoding="utf-8")
        failed, reply = await ask("STARTUP TASK", project="other")
        assert not failed and "Started as session" in reply, reply
        dest = int(re.search(r"Started as session (\d+)", reply)[1])

        def ask_state():
            return next((s for s in now["sessions"] if s["id"] == dest), {})

        def notices():
            return [x for x in log("turn", f"セッション #{dest} の起動時の質問") if x["session"] == str(boss)]

        def intact():
            return not log("startup input") and any(q["session"] == dest and not q["sending"] and not q["failed"] for q in now["queue"])

        check("an agent's task waits at startup and its sender is told",
              await until(lambda: ask_state().get("doing") == "waiting" and not ask_state()["ask"]["plain"])
              and await until(lambda: len(notices()) == 1) and intact())
        await asyncio.sleep(3)
        check("no input and no second notice while waiting", len(notices()) == 1 and intact())
        question.unlink()
        check("once the startup question clears the task goes once",
              await until(lambda: len(ran("STARTUP TASK")) == 1 and ask_state().get("doing") == "idle"))

        for title, task in (("Folder trust wording changed", "CHANGED AFTER SLEEP"),
                            ("Unknown selection prompt", "UNKNOWN AFTER SLEEP")):
            async with c.h.post(f"/api/s/{dest}/sleep", json={}) as r:
                assert r.status == 204, await r.text()
            question.write_text(title, encoding="utf-8")
            count = len(notices()) + 1
            assert not (await call("send_message", id=dest, text=task))[0]
            check(f"{task}: the waking agent waits and its sender is told",
                  await until(lambda: ask_state().get("doing") == "waiting")
                  and await until(lambda: len(notices()) == count) and intact())
            await asyncio.sleep(3)
            check(f"{task}: no input and no second notice", len(notices()) == count and intact())
            question.unlink()
            check(f"{task}: exactly one delivery once ready",
                  await until(lambda: len(log("turn", task)) == 1 and ask_state().get("doing") == "idle"))
    shutil.rmtree(tmp, ignore_errors=True)


asyncio.run(main())
sys.exit(0 if core.OK else 1)
