"""Stands in for Codex in startup.py: the server, a screen, `--version` and `update`.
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

    async def tell(m):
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
    app.add_routes([web.get("/", socket), web.post("/tell", told), web.get("/trust", trust)])
    run = web.AppRunner(app)
    await run.setup()
    await web.TCPSite(run, "127.0.0.1", port).start()
    await asyncio.Event().wait()


def screen():
    at = ARGS[ARGS.index("--remote") + 1].replace("ws://", "http://")
    cwd = ARGS[ARGS.index("-C") + 1]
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
        time.sleep(1)
        tell("thread/status/changed", threadId=id, status={"type": "idle"})


log("start", args=ARGS)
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
