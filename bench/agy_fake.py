"""What the real agy does too rarely to wait for: it fails, dies, asks twice, leaves work
running, or asks whether to trust a folder. And that its limits are asked for once it is
at rest, not dropped. A script stands in for it, so this costs
nothing. Needs aiohttp, and rustc for the stand-in.

    python bench/agy_fake.py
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
from core import ROOT, check
import core

PORT = 18817
BASE = f"http://127.0.0.1:{PORT}"
UID = "00000000-0000-4000-8000-000000000001"
FORWARD = """fn main() {
    let s = std::process::Command::new(PYTHON).arg("-B").arg(FAKE).args(std::env::args_os().skip(1)).status().unwrap();
    std::process::exit(s.code().unwrap_or(1));
}"""
# Its screen, as agy 1.6.4 reports it, and then its side of `agy acp`.
FAKE = r'''
import base64, json, os, sys, threading, time, urllib.request
def note(t): open("heard.txt", "a").write(t + "\n")
if sys.argv[1] == "usage":
    note("usage"); time.sleep(2)
    print(f"Gemini Models\tWeekly Limit Remaining\t{90 - len(open('heard.txt').readlines())}%\t"); sys.exit(0)
if sys.argv[1] != "acp":
    osc = lambda s: print(f"\x1b]7501;{s}\x07", end="", flush=True)
    note("screen")
    if not os.path.exists("yes"):
        osc("state=blocked:kind=permission:app=antigravity:msg=" + base64.b64encode(b"Trust this folder?").decode())
        if input("Do you trust the contents of this project? ").strip() != "1": sys.exit(0)
        open("yes", "w").close()
    osc("state=idle:app=antigravity")
    while True: input("> ")
def send(m): print(json.dumps({"jsonrpc": "2.0", **m}), flush=True)
def say(t): send({"method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "messageId": t, "content": {"type": "text", "text": t}}}})
def stop(idle):
    e = os.environ
    r = urllib.request.Request(e["UTATANE_URL"] + "/event", json.dumps({"hookEventName": "Stop", "conversationId": sid, "fullyIdle": idle}).encode(), {"content-type": "application/json", "x-utatane-session": e["UTATANE_SESSION"], "authorization": "Bearer " + e["UTATANE_KEY"]})
    urllib.request.urlopen(r).read()
def ask(i, options=("allow_once", "reject_once")): send({"id": i, "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": {"title": "short", "rawInput": {"CommandLine": "do " + i}}, "options": [{"optionId": k, "name": k, "kind": k} for k in options]}})
answers = []; turn = None
def end(i): send({"id": i, "result": {"stopReason": "end_turn"}})
for l in sys.stdin:
    m = json.loads(l); k = m.get("method"); i = m.get("id")
    note(l.strip())
    if k == "initialize": send({"id": i, "result": {"protocolVersion": 1}})
    elif k in ("session/resume", "session/new"):
        sid = m["params"].get("sessionId", "new"); send({"id": i, "result": {}})
    elif k == "session/cancel": say("cancelled"); time.sleep(1); send({"id": turn, "result": {"stopReason": "cancelled"}})
    elif k == "session/prompt":
        t = m["params"]["prompt"][0]["text"]
        # As agy 1.6.4: a second one goes into the work under way, and the first is answered.
        if t.startswith("more") and turn: say("read " + t); end(turn); turn = i; continue
        if t == "nope": send({"id": i, "error": {"code": -32600, "message": "busy"}}); continue
        if t == "enough" and turn: end(turn); time.sleep(.5); say("bye"); stop(True); end(i); turn = None; continue
        turn = i
        if t == "refuse": send({"id": i, "error": {"code": -32603, "message": "no quota"}})
        elif t == "die": say("half"); time.sleep(1); os._exit(1)
        elif t == "ask": ask("one"); ask("two")
        elif t == "odd": ask("odd", ("allow_always",))
        elif t == "long": say("working")
        elif t == "think": say("hm"); time.sleep(16); say("done think"); send({"id": i, "result": {"stopReason": "end_turn"}})
        elif t == "left":
            say("started it"); stop(False); send({"id": i, "result": {"stopReason": "end_turn"}})
            def later(): time.sleep(5); say("it is built"); stop(True)
            threading.Thread(target=later, daemon=True).start()
        else: say("done " + t); stop(True); end(i); turn = None
    elif k is None:
        answers.append(m["result"]["outcome"])
        if len(answers) == 2 or i == "odd": say("answers " + json.dumps(answers)); time.sleep(1); send({"id": turn, "result": {"stopReason": "end_turn"}})
'''


async def main():
    tmp = Path(tempfile.mkdtemp())
    known, new, no, late, bin, data = (tmp / n for n in ("known", "new", "no", "late", "bin", "data"))
    for d in (known, new, no, late, bin, data):
        d.mkdir()
    (known / "yes").touch()
    (tmp / "fake.py").write_text(FAKE)
    (tmp / "f.rs").write_text(FORWARD.replace("PYTHON", json.dumps(sys.executable)).replace("FAKE", json.dumps(str(tmp / "fake.py"))))
    subprocess.run(["rustc", "-o", bin / "agy.exe", tmp / "f.rs"], check=True)
    session = lambda i, d: {"id": i, "project": 1, "kind": "agy", "cwd": str(d), "title": "t", "conversation": UID[:-1] + str(i), "spoken": True}
    (data / "sessions.json").write_text(json.dumps({"next": 10, "projects": [{"id": 1, "name": "p", "root": str(tmp)}], "sessions": [session(2, known), session(3, new), session(4, known), session(5, no), session(6, late)], "trusted": [str(known)]}))
    env = os.environ | {"PATH": f"{bin};{os.environ['PATH']}"}
    core = subprocess.Popen([ROOT / "target/release/utatane.exe", "--tray", "0", "--port", str(PORT), "--data", data], stdout=subprocess.PIPE, text=True, env=env)
    try:
        link = core.stdout.readline().strip()
        async with aiohttp.ClientSession(BASE, cookie_jar=aiohttp.CookieJar(unsafe=True), headers={"Origin": BASE}) as h:
            await (await h.get(link)).read()
            live = await h.ws_connect("/live")
            now = {}

            async def watch():
                async for m in live:
                    now.update(m.json())

            task = asyncio.create_task(watch())
            of = lambda i=2: next(s for s in now["sessions"] if s["id"] == i)
            waits = lambda i=2: [q for q in now["queue"] if q["session"] == i]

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

            async def keys(i, *all):
                async with h.ws_connect(f"/ws/{i}") as w:
                    for k in all:
                        await w.send_bytes(k)
                        await asyncio.sleep(0.3)

            say = lambda t, i=2: do(do="queue", id=i, text=t)
            heard = lambda d=known: (d / "heard.txt").read_text() if (d / "heard.txt").exists() else ""
            rests = lambda: until(lambda: of()["state"] == "asleep" and not of()["hosted"])

            await say("hi")
            check("a message is worked on and the session sleeps on", await until(lambda: of()["hosted"]) and await rests() and not waits(), of())
            # Its limits, for which another agy has to start.
            asked, left = (lambda: heard(data).count("usage")), (lambda: [w["left"] for w in now["quota"].get("agy", {}).get("windows", [])])
            async def limits():
                async with h.post("/api/quota", json={}) as r:
                    await r.read()
            await say("long")
            await until(lambda: of()["hosted"] and not waits())
            async with h.get("/api/memory") as r:
                await r.read()
            await asyncio.sleep(2.5)
            check("its limits are not asked for while it works", asked() == 0 and not left())
            for _ in range(3):
                await limits()
            await do(do="queue", id=2, text="more", now=True)
            check("a message goes on past the question that waits", await until(lambda: '"more"' in heard() and not waits()) and of()["hosted"] and asked() == 0, waits())
            await do(do="queue", id=2, text="enough", now=True)
            check("they are once it is at rest", await until(lambda: left() == [89]) and not of()["hosted"], left())
            await asyncio.sleep(4)
            check("and only once, however often it was wished", asked() == 1, asked())
            had = heard().count('"soon"')
            await say("soon")
            await until(lambda: heard().count('"soon"') > had)
            await limits()
            check("asked just as its work ends, they come too", await until(lambda: left() == [88]) and asked() == 2, (left(), asked()))
            await rests()
            await say("refuse")
            check("one that never began is kept, with the reason", await until(lambda: waits() and waits()[0]["failed"]) and "no quota" in waits()[0]["failed"] and await rests(), waits())
            await do(do="unqueue", n=waits()[0]["n"])
            await say("die")
            check("one that broke off is not sent again", await until(lambda: of()["state"] == "exited") and not waits(), of())
            await say("ask")
            await until(lambda: of()["ask"])
            first = of()["ask"]
            await do(do="answer", id=2, ask=first["n"], allow=False)
            check("two questions come one after the other", first["text"] == "do one" and await until(lambda: of()["ask"] and of()["ask"]["text"] == "do two") and of()["ask"]["n"] != first["n"], of()["ask"])
            check("an old button does nothing", await do(do="answer", id=2, ask=first["n"], allow=True) == 409)
            await asyncio.sleep(1)
            await keys(2, b"2")
            check("a key in the terminal refuses too", await rests() and heard().count("reject_once") == 2 and "allow_once" not in heard())
            await say("odd")
            await until(lambda: of()["ask"])
            check("a question with other choices gets no buttons", of()["ask"] and not of()["ask"]["plain"], of()["ask"])
            await keys(2, b"1")
            check("and is never allowed for good", await rests() and "allow_always" not in heard())

            await say("left")
            ran = await until(lambda: of()["background"] == 1 and of()["doing"] == "idle")
            await say("wait", 4)
            await say("wait behind its own work")
            async with h.post("/api/s/2/sleep", json={}) as r:
                check("work left running keeps it awake", ran and r.status == 409 and of()["hosted"], of())
            await asyncio.sleep(2)
            check("and holds other agys back", of(4)["state"] == "asleep" and waits(4))
            check("an agy with background work holds its own message too",
                  any(q["text"] == "wait behind its own work" for q in waits()) and '"wait behind its own work"' not in heard())
            check("until it is over", await rests() and await until(lambda: of(4)["hosted"] or not waits(4)))
            await until(lambda: of(4)["state"] == "asleep" and not waits(4))
            soon = lambda t: do(do="queue", id=2, text=t, now=True)
            await say("long")
            await until(lambda: of()["hosted"] and not waits())
            await say("after")
            await soon("more")
            check("one sent now is read at work, past one that waits", await until(lambda: [q["text"] for q in waits()] == ["after"]) and '"more"' in heard() and of()["hosted"] and '"after"' not in heard(), waits())
            await soon("nope")
            check("one it refuses waits for the end instead", await until(lambda: any(q["text"] == "nope" and not q["now"] and not q["failed"] for q in waits())) and of()["hosted"], waits())
            for q in waits():
                await do(do="unqueue", n=q["n"])
            await soon("enough")
            check("the work ends with the last of them", await rests() and not waits() and heard().count('"more"') == 2, waits())
            await say("ask")
            await until(lambda: of()["ask"])
            await soon("held")
            await asyncio.sleep(3)
            check("nothing is sent while it asks", len(waits()) == 1 and '"held"' not in heard(), waits())
            for _ in range(2):
                await until(lambda: of()["ask"])
                await do(do="answer", id=2, ask=of()["ask"]["n"], allow=False)
                await asyncio.sleep(0.5)
            check("but after that", await until(lambda: '"held"' in heard()) and await rests() and heard().count('"held"') == 1)
            await say("long")
            await until(lambda: of()["hosted"] and not waits())
            await say("next")
            await asyncio.sleep(2)
            check("a second message waits its turn", len(waits()) == 1 and of()["hosted"], waits())
            await keys(2, b"abc", b"\x1b")
            check("Esc stops the first, and the second goes", await until(lambda: '"next"' in heard(), 15) and "session/cancel" in heard() and await rests())

            async def listed(i):
                conf = json.loads((data / f"agy/{i}/.agents/mcp_config.json").read_text())["mcpServers"]["utatane"]
                m = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "list_sessions", "arguments": {}}}
                async with aiohttp.request("POST", conf["serverUrl"], headers=conf["headers"], json=m) as r:
                    rows = (await r.json())["result"]["content"][0]["text"].splitlines()
                return next(x["doing"] for x in map(json.loads, rows) if x["id"] == i)

            # Quiet for long, in a session whose screen was never open: no question.
            await say("think", 4)
            await until(lambda: of(4)["hosted"] and not waits(4))
            seen = set()
            while of(4)["hosted"]:
                seen.add((of(4)["doing"], bool(of(4)["ask"]), await listed(4)))
                await asyncio.sleep(0.5)
            check("long thought is not taken for a question at the start", ("working", False, "working") in seen and not any(d == "waiting" or a or "waiting" in l for d, a, l in seen), seen)
            await say("ask", 4)
            await until(lambda: of(4)["ask"])
            check("a question at work is listed as one", await listed(4) == "waiting for the user" and of(4)["doing"] == "waiting", await listed(4))
            for _ in range(2):
                await until(lambda: of(4)["ask"])
                await do(do="answer", id=4, ask=of(4)["ask"]["n"], allow=False)
                await asyncio.sleep(0.5)
            await until(lambda: of(4)["state"] == "asleep")

            # A folder new to it: its own screen asks, and the message waits for the user.
            await say("first", 3)
            check("a folder new to it asks first, and is shown as waiting", await until(lambda: of(3)["ask"]) and of(3)["doing"] == "waiting", of(3))
            check("which no button answers", not of(3)["ask"]["plain"] and await do(do="answer", id=3, ask=of(3)["ask"]["n"], allow=True) == 409)
            check("list_sessions says so", await listed(3) == "waiting for the user", await listed(3))
            await asyncio.sleep(65)
            check("the message waits for over a minute, sent nowhere", waits(3) and not waits(3)[0]["failed"] and heard(new) == "screen\n", (waits(3), heard(new)))
            await say("beside", 4)
            check("meanwhile others get theirs", await until(lambda: '"beside"' in heard()))
            await until(lambda: of(4)["state"] == "asleep")
            await keys(3, b"1\r")
            check("answered, it goes", await until(lambda: '"first"' in heard(new)))
            await asyncio.sleep(8)
            check("and only once", heard(new).count('"first"') == 1 and not waits(3) and not of(3)["ask"], heard(new))
            check("then the screen is back, asking nothing", of(3)["state"] == "live" and not of(3)["hosted"] and of(3)["doing"] == "idle" and await listed(3) == "at rest", of(3))
            for t in ("one", "two"):
                await say(t, 5)
            await until(lambda: of(5)["ask"])
            await keys(5, b"2\r")
            check("a no fails them all", await until(lambda: len(waits(5)) == 2 and all(q["failed"] for q in waits(5))), waits(5))
            await asyncio.sleep(12)
            check("and does not bring the question back", heard(no) == "screen\n" and of(5)["state"] == "exited", heard(no))

            async def refuse(i):
                # 423 while another is still on its way out, as it should be.
                for _ in range(40):
                    async with h.post(f"/api/s/{i}/wake", json={}) as r:
                        assert r.status < 300 or r.status == 423, await r.text()
                        if r.status < 300:
                            break
                    await asyncio.sleep(0.5)
                else:
                    raise AssertionError("another agy never came to rest")
                await until(lambda: of(i)["ask"])
                await keys(i, b"2\r")
                return await until(lambda: of(i)["state"] == "exited")

            # Sent at once, so while its process may still be on its way out.
            check("it ends at a no with nothing waiting", await refuse(6))
            await say("later", 6)
            check("a message from after that asks again and waits", await until(lambda: of(6)["ask"]) and not waits(6)[0]["failed"], waits(6))
            await keys(6, b"1\r")
            check("and goes once it is answered", await until(lambda: '"later"' in heard(late)) and heard(late).count('"later"') == 1, heard(late))
            # While it is still at work, no other may be opened.
            await until(lambda: not of(6)["hosted"] and of(6)["doing"] == "idle")
            await refuse(5)
            await do(do="retry", n=waits(5)[0]["n"])
            check("so does one that is tried again", await until(lambda: of(5)["ask"]) and not waits(5)[0]["failed"], waits(5))
            task.cancel()
    finally:
        core.kill()
        core.wait()


asyncio.run(main())
sys.exit(0 if core.OK else 1)
