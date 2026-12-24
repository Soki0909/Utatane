"""Asks each push service what it thinks of our message, with made-up addresses.

A refusal of the address means that the signature, headers and size were accepted.
"""
import json
import subprocess
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

exe = Path(__file__).resolve().parent.parent / "target/release/utatane.exe"
KEYS = {"p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4", "auth": "BTBZMqHH6r4Tts7J_aSIgg"}
p = subprocess.Popen([exe, "--tray", "0", "--port", "18815", "--data", tempfile.mkdtemp()], stdout=subprocess.PIPE, text=True)
try:
    base, token = p.stdout.readline().strip().split("/?t=")

    def post(path, body):
        r = urllib.request.Request(base + path, json.dumps(body).encode(), {"Content-Type": "application/json", "Origin": base, "Cookie": f"utatane18815={token}"})
        try:
            return urllib.request.urlopen(r).status, ""
        except urllib.error.HTTPError as e:
            return e.code, e.read().decode()

    print("elsewhere:", post("/api/push", {"endpoint": "https://example.com/x", **KEYS}))
    for host in ("web.push.apple.com/QGuQyavXutnMH", "fcm.googleapis.com/fcm/send/nobody"):
        print(host, post("/api/push", {"endpoint": f"https://{host}", **KEYS}), post("/api/push/test", {}))
finally:
    p.kill()
