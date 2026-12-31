"""Exercise persisted repeating reservations without starting a real CLI.

    python bench/repeat.py
"""
import asyncio
from datetime import datetime, timedelta
import json
import os
import tempfile
import time
from contextlib import asynccontextmanager
from pathlib import Path

import ci_wait


@asynccontextmanager
async def watch(tmp, env):
    ci_wait.PORT, ci_wait.BASE = 18848, "http://127.0.0.1:18848"
    async with ci_wait.run(tmp, env) as h:
        async with h.ws_connect("/live") as live:
            state = {}
            async def receive():
                async for message in live:
                    state.update(message.json())
            reader = asyncio.create_task(receive())
            try:
                await ci_wait.until(lambda: state)
                yield h, state
            finally:
                reader.cancel()


async def action(h, **body):
    async with h.post("/api/do", json=body) as r:
        assert r.status == 204, await r.text()


async def main(tmp):
    data = tmp / "data"
    data.mkdir()
    home = tmp / "home"
    home.mkdir()
    path = data / "sessions.json"
    now = int(time.time())
    old = now - 3 * 86400
    draft = lambda n: {"n": n, "session": 2, "at": old, "text": f"reservation {n}"}
    parent = lambda n, count=0: dict(draft(n), repeat={"rule": "daily", "failures": count})
    child = lambda n, root, **kw: dict(draft(n), repeat_of=root, **kw)
    kept = {
        "next": 50, "projects": [{"id":1, "name":"p", "root":str(tmp)}],
        "sessions": [{"id":2, "project":1, "kind":"claude", "cwd":str(tmp), "title":"fixture",
                      "conversation":"00000000-0000-4000-8000-000000000001", "spoken":True}],
        "queue": [parent(10), parent(11), child(21, 11), parent(12, 2), child(22, 12, failed="failed")],
        # Keep occurrences in the queue, including the undelivered one already present.
        "quota": {"claude": {"at": now, "windows": [{"name":"週", "left":0, "reset":now+3600}]}},
    }
    path.write_text(json.dumps(kept))
    env = {k:v for k,v in os.environ.items() if not k.upper().startswith(("UTATANE", "CLAUDE", "CODEX"))}
    env["USERPROFILE"] = str(home)
    async with watch(tmp, env) as (h, state):
        def rows():
            return {x["n"]: x for x in state["queue"]}
        await ci_wait.until(lambda: rows()[12]["failed"])
        assert sum(q.get("repeat_of") == 10 for q in rows().values()) == 1
        assert [q["n"] for q in rows().values() if q.get("repeat_of") == 11] == [21]
        assert rows()[10]["at"] > now and rows()[11]["at"] > now
        assert rows()[12]["repeat"]["failures"] == 3 and 22 not in rows()
        await asyncio.sleep(2)
        assert sum(q.get("repeat_of") == 10 for q in rows().values()) == 1
        await action(h, do="cancel", n=10)
        await ci_wait.until(lambda: 10 not in rows() and all(x.get("repeat_of") != 10 for x in rows().values()))
        assert any(g["n"] == 10 for g in state["gone"])
        wall = (datetime.now() + timedelta(days=7)).strftime("%Y-%m-%dT%H:%M")
        await action(h, do="queue", id=2, repeat="weekly", repeat_at=wall, text="new weekly")
        await ci_wait.until(lambda: any(x["text"] == "new weekly" and x["repeat"]["local_at"] == wall for x in rows().values()))
        await ci_wait.until(lambda: any(g["n"] == 10 for g in json.loads(path.read_text(encoding="utf-8"))["gone"]))

    # The machine was off past another occurrence before the user restored it.
    kept = json.loads(path.read_text(encoding="utf-8"))
    removed = next(g for g in kept["gone"] if g["n"] == 10)
    removed["at"] = old
    removed["repeat"]["local_at"] = ""
    path.write_text(json.dumps(kept))
    async with watch(tmp, env) as (h, state):
        assert any(x["n"] == 21 for x in state["queue"])
        assert any(x["n"] == 12 and x["failed"] for x in state["queue"])
        await action(h, do="restore", n=10)
        q = await ci_wait.until(lambda: next((x for x in state["queue"] if x["n"] == 10), None))
        assert q["at"] > time.time() and q["repeat"]["rule"] == "daily"
        assert all(x.get("repeat_of") != 10 for x in state["queue"])
    print("passed missed occurrences, overlap, three failures, cancellation, creation, restart and restore")


if __name__ == "__main__":
    # The agents end a moment after the core, and hold their files until then.
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
        asyncio.run(main(Path(d)))
