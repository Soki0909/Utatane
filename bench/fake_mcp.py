"""A stdio MCP server with awkward habits, for bench/mcp.py."""
import json
import os
import sys
import threading
import time

lock = threading.Lock()
gone = set()


def out(m):
    with lock:
        sys.stdout.write(json.dumps(m) + "\n")
        sys.stdout.flush()


def tool(name, **p):
    return {"name": name, "description": f"Test tool {name}.", "annotations": {"readOnlyHint": True},
            "inputSchema": {"type": "object", "properties": p}}


TOOLS = [tool("secret_fruit"), tool("slow", s={"type": "number"}), tool("picture"), tool("die"), tool("cancelled")]


def call(i, name, a, token):
    if name == "slow":
        for k in range(int(a["s"])):
            time.sleep(1)
            if token is not None:
                out({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"progressToken": token, "progress": k + 1}})
    if name == "die":
        os._exit(1)
    text = {"type": "text", "text": {"secret_fruit": f"PERSIMMON-{os.getpid()}", "cancelled": json.dumps(sorted(gone))}.get(name, "done")}
    body = {"type": "image", "mimeType": "image/png", "data": "A" * 2_000_000} if name == "picture" else text
    out({"jsonrpc": "2.0", "id": i, "result": {"content": [body]}})


print("not json, as real servers do", flush=True)
for line in sys.stdin:
    m = json.loads(line)
    k, p, i = m.get("method"), m.get("params") or {}, m.get("id")
    if k == "initialize":
        time.sleep(1)
        out({"jsonrpc": "2.0", "id": 99, "method": "roots/list"})
        out({"jsonrpc": "2.0", "id": i, "result": {"protocolVersion": p["protocolVersion"], "capabilities": {"tools": {}},
             "serverInfo": {"name": "fake", "version": "1"}, "instructions": "Ask secret_fruit for the fruit."}})
    elif k == "tools/list":
        n = int(p.get("cursor") or 0)
        out({"jsonrpc": "2.0", "id": i, "result": {"tools": TOOLS[n:n + 3], **({"nextCursor": "3"} if n == 0 else {})}})
    elif k == "tools/call":
        threading.Thread(target=call, args=(i, p["name"], p.get("arguments") or {}, (p.get("_meta") or {}).get("progressToken")), daemon=True).start()
    elif k == "notifications/cancelled":
        gone.add(p["requestId"])
