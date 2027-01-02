"""Stands in for Codex in startup.py and now.py: the server, a screen, `--version` and `update`.
It asks whether to trust the folder unless its server was told to, and logs all it sees.
"""
import asyncio
import json
import os
import sys
import time
import tomllib
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
ARGS = sys.argv[1:]


def log(what, **more):
    with open(HERE / "log.jsonl", "a", encoding="utf-8") as f:
        f.write(json.dumps({"what": what, **more}) + "\n")


def settings():
    given = {}
    for k, v in zip(ARGS, ARGS[1:]):
        if k == "-c" and v.startswith("projects="):
            given = tomllib.loads(v)["projects"]
    return given


async def server(port):
    from aiohttp import web

    core = []
    # Of the one conversation: its turns, what was said in them, what waits to be read.
    turns, items, waiting = [], [], []

    async def tell(m):
        p = m["params"]
        if m["method"] == "fake/step":
            items.extend(waiting)
            waiting.clear()
            return
        if m["method"] == "thread/status/changed":
            if p["status"]["type"] == "active" and not (turns and turns[-1]["status"] == "inProgress"):
                turns.append({"id": f"turn-{len(turns):03}", "status": "inProgress"})
                items.append({"turnId": turns[-1]["id"], "item": {"type": "userMessage", "clientId": None}})
            elif p["status"]["type"] == "idle" and turns:
                turns[-1]["status"] = "completed"
                # As the real one: what was not read by then is forgotten.
                waiting.clear()
        for ws in core:
            await ws.send_json(m)

    async def socket(r):
        ws = web.WebSocketResponse()
        await ws.prepare(r)
        core.append(ws)
        async for m in ws:
            d = json.loads(m.data)
            if "result" in d:
                log("answer", answer=d)
            p = d.get("params", {})
            if d.get("method") == "thread/turns/list":
                await ws.send_json({"id": d["id"], "result": {"data": turns[::-1][:1]}})
            if d.get("method") == "thread/items/list":
                gone = {"error": {"code": -32601, "message": "no such method"}}
                await ws.send_json({"id": d["id"], **(gone if (HERE / "old").exists() else {"result": {"data": items[::-1][:p["limit"]], "nextCursor": None}})})
            if d.get("method") == "turn/steer":
                now = turns and turns[-1]["status"] == "inProgress" and p["expectedTurnId"] == turns[-1]["id"]
                log("steer", text=p["input"][0]["text"], taken=bool(now))
                if now:
                    waiting.append({"turnId": p["expectedTurnId"], "item": {"type": "userMessage", "clientId": p["clientUserMessageId"], "text": p["input"][0]["text"]}})
                    await ws.send_json({"id": d["id"], "result": {"turnId": p["expectedTurnId"]}})
                else:
                    await ws.send_json({"id": d["id"], "error": {"code": -32600, "message": "no active turn to steer"}})
            if d.get("method") == "turn/interrupt":
                await tell({"method": "thread/status/changed", "params": {"threadId": d["params"]["threadId"], "status": {"type": "idle"}}})
        core.remove(ws)
        return ws

    async def told(r):
        await tell(await r.json())
        return web.Response()

    async def trust(r):
        return web.json_response(settings().get(r.query["cwd"].lower(), {}).get("trust_level") == "trusted")

    app = web.Application()
    async def said(r):
        return web.json_response([i["item"].get("text") for i in items if i["item"]["clientId"]])

    app.add_routes([web.get("/said", said), web.get("/", socket), web.post("/tell", told), web.get("/trust", trust)])
    run = web.AppRunner(app)
    await run.setup()
    await web.TCPSite(run, "127.0.0.1", port).start()
    await asyncio.Event().wait()


def screen():
    at = ARGS[ARGS.index("--remote") + 1].replace("ws://", "http://")
    cwd = ARGS[ARGS.index("-C") + 1]
    log("server", at=at)
    log("screen", cwd=cwd, session=os.environ["UTATANE_SESSION"], key=os.environ["UTATANE_KEY"], mcp=os.environ["UTATANE_MCP_TOKEN"])

    def tell(method, **params):
        id = {"id": 77} if method.endswith("requestApproval") else {}
        b = json.dumps({"method": method, "params": params, **id}).encode()
        urllib.request.urlopen(urllib.request.Request(at + "/tell", b, {"Content-Type": "application/json"})).read()

    with urllib.request.urlopen(at + "/trust?" + urllib.parse.urlencode({"cwd": cwd})) as r:
        trusted = json.load(r)
    if not trusted:
        print("Do you trust this folder? 1. Yes 2. No", flush=True)
        said = input()
        log("trust", cwd=cwd, said=said)
        if "1" not in said:
            sys.exit(1)
    if ARGS[0] == "resume":
        id = ARGS[1]
        log("resumed", id=id, cwd=cwd, args=ARGS)
    else:
        id = str(uuid.uuid4())
        tell("thread/started", thread={"id": id, "threadSource": "user", "cwd": cwd})
    print("ready", flush=True)
    while True:
        text = input()
        log("prompt", cwd=cwd, text=text)
        tell("thread/status/changed", threadId=id, status={"type": "active", "activeFlags": []})
        if "APPROVE" in text:
            tell("item/commandExecution/requestApproval", threadId=id, command="del everything")
            continue
        # STEP reads what came meanwhile, and STOP is stopped before it does.
        time.sleep(6 if "STEP" in text or "STOP" in text else 1)
        if "STEP" in text:
            tell("fake/step")
            time.sleep(3)
        tell("thread/status/changed", threadId=id, status={"type": "idle"})


log("start", args=ARGS, pid=os.getpid())
version = HERE / "version"
if ARGS == ["--version"]:
    print("codex-cli", version.read_text())
elif ARGS == ["update"]:
    if (HERE / "broken").exists():
        sys.exit("no network")
    version.write_text("2.0.0")
elif "app-server" in ARGS:
    asyncio.run(server(int(ARGS[ARGS.index("--listen") + 1].rsplit(":", 1)[1])))
else:
    screen()
