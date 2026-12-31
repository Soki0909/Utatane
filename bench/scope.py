"""Which checks a change needs, from the files it touches: names on stdin, one a line.
What several parts rest on brings every check, and so does a file nobody has placed
here. Prints a line for GitHub, and why on stderr.

    git diff --name-only origin/main | python bench/scope.py [--main]
"""
import json
import re
import sys

CHECKS = {
    "page": "node bench/ui.cjs pictures",
    "core": "python bench/core.py",
    "free-output": "python bench/free_output.py",
    "suspend": "python bench/suspend.py",
    "quiet": "python bench/quiet.py",
    "mcp": "python bench/mcp.py",
    "antigravity": "python bench/agy_fake.py",
    "startup": "python bench/startup.py",
    "now": "python bench/now.py",
    "ci-wait": "python bench/ci_wait.py",
    "repeat": "python bench/repeat.py",
    "hire": "python bench/hire.py",
    "installer": "pwsh -NoProfile -File bench/install.ps1",
    "budget": "python bench/budget.py",
}
ALL = set(CHECKS)
# Any change to the program may break its start or make it heavier.
ANY = {"core", "budget"}
# The first that fits counts. Narrow only what others hardly use: session, store, web,
# queue, quota, tools and the like are left out on purpose, and so bring them all.
PLACES = [
    (r"(docs|licenses|tools)/.*|[^/]+\.md|LICENSE|github-readme-svg\.config\.json|\.gitignore", set()),
    (r"\.github/(pull_request_template\.md|ISSUE_TEMPLATE/.*|workflows/release\.yml)", set()),
    # These need the real agents or a person, so they run on the PC.
    (r"bench/(across|agents|agy|asks|choose|lifecycle|look|now_live|past|places|push|resume|trust|window|work)\.py|bench/shots\.cjs", set()),
    (r"bench/ui\.cjs", {"page"}),
    (r"bench/free_output\.py", {"free-output"}),
    (r"bench/suspend\.py", {"suspend"}),
    (r"bench/quiet\.py", {"quiet"}),
    (r"bench/(mcp|fake_mcp)\.py", {"mcp"}),
    (r"bench/agy_fake\.py", {"antigravity"}),
    (r"bench/ci_wait\.py", {"ci-wait", "repeat"}),
    (r"src/ci\.rs", {"ci-wait"} | ANY),
    (r"bench/repeat\.py|src/repeat\.rs", {"repeat"} | ANY),
    (r"bench/startup\.py", {"startup"}),
    (r"bench/(now|fake_claude)\.py", {"now", "hire"}),
    (r"bench/hire\.py", {"hire"}),
    (r"bench/fake_codex\.py", {"startup", "now"}),
    (r"bench/(budget|window_budget)\.py", {"budget"}),
    (r"install\.(ps1|cmd)|bench/install\.ps1", {"installer"}),
    (r"assets/.*", {"page"} | ANY),
    (r"src/agy\.rs", {"antigravity"} | ANY),
    (r"src/codex\.rs", {"startup", "now", "page"} | ANY),
    # Codex is found with its `resolve`.
    (r"src/mcp\.rs", {"mcp", "startup", "now"} | ANY),
    # agy's own records are read here too.
    (r"src/(talk|sqlite)\.rs", {"page", "antigravity"} | ANY),
    (r"src/(https|keep|push|tray|view|window_memory)\.rs", {"page"} | ANY),
    (r"src/(window_class|bin/utatane-window)\.rs", ANY),
]


def needs(file):
    return next((c for p, c in PLACES if re.fullmatch(p, file)), ALL)


def chosen(files, main=False):
    got = set().union(*map(needs, files)) if files else ALL
    # What was merged one by one is checked together once it is on main.
    return ALL if main and got else got


def test():
    assert chosen(["README.md", "docs/DESIGN.md", "docs/images/pc.png", "tools/readme/kit.py"]) == set()
    assert chosen(["README.md"], main=True) == set() and chosen(["assets/app.js"], main=True) == ALL
    assert chosen(["assets/app.js", "docs/BUDGET.md"]) == {"page", "core", "budget"}
    assert chosen(["src/agy.rs", "src/mcp.rs"]) == {"antigravity", "mcp", "startup", "now", "core", "budget"}
    for f in ("src/session.rs", "src/queue.rs", "src/new.rs", "Cargo.lock", "build.rs", "bench/core.py", "bench/scope.py", ".github/workflows/ci.yml", "src/docs/x.rs", "new.txt"):
        assert chosen([f]) == ALL, f
    assert chosen([]) == ALL


if __name__ == "__main__":
    test()
    files = [f for f in sys.stdin.read().splitlines() if f]
    got = chosen(files, "--main" in sys.argv)
    for f in files:
        print(f"{f}: {', '.join(sorted(needs(f))) or 'nothing'}", file=sys.stderr)
    print("checks=" + json.dumps([{"name": n, "run": r} for n, r in CHECKS.items() if n in got]))
