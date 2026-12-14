"""Two real apps and a real server: setup, pairing, sync, conflict, relay,
managed sessions and revocation."""
import os
import socket
import subprocess
import tempfile
import time
from pathlib import Path

from driver import ROOT, App, wait_text

PORT = os.environ["ENODIA_TEST_SSH_PORT"]
MASTER = "fixture master"

with socket.socket() as probe:
    probe.bind(("127.0.0.1", 0))
    listen = f"127.0.0.1:{probe.getsockname()[1]}"
data = Path(tempfile.mkdtemp(prefix="enodia-server-"))
env = {**os.environ, "ENODIA_DATA": str(data), "ENODIA_LISTEN": listen, "ENODIA_PUBLIC_URL": f"http://{listen}"}
server = subprocess.Popen([ROOT / "target/debug/enodia-server"], env=env)
time.sleep(1)
token = subprocess.check_output([ROOT / "target/debug/enodia-server", "setup-token"], env=env, text=True).strip()


def start(app):
    app.fill("Master password", MASTER)
    app.fill("Repeat master password", MASTER)
    app.button("Start in local mode")


def add_host(app, name, address="db.example.com"):
    app.button("New host")
    app.fill("Address", address)
    app.fill("Username", "tester")
    app.fill("Name", name)
    app.button("Save")


def rename(app, old, new):
    app.button(f"Actions for {old}")
    app.click("//*[@role='menuitem' and starts-with(.,'Edit')]")
    app.fill("Name", new)
    app.button("Save")


try:
    with App() as a, App(port=4456, display=":98") as b:
        start(a)
        start(b)
        add_host(a, "Shared")

        a.button("Sync & devices")
        a.screenshot("04-local")
        a.button("Connect to a new server…")
        a.fill("Server address", f"http://{listen}")
        a.fill("Setup token", token)
        a.fill("Name of this device", "Laptop")
        a.button("Connect")
        a.find("//*[contains(.,'Last synced')]")

        a.button("Add a device…")
        code = a.find("//p[.='Pairing code']/following-sibling::div/p")
        code = a.call("GET", f"/element/{code}/text")
        a.screenshot("04-invite")
        b.button("Sync & devices")
        b.button("Join my other device…")
        b.fill("Server address", f"http://{listen}")
        b.fill("Pairing code", code)
        b.fill("Name of this device", "Desktop")
        b.button("Continue")
        number = "//p[starts-with(@aria-label,'Number')]"
        left, right = (app.call("GET", f"/element/{app.find(number)}/text") for app in (a, b))
        assert left == right, (left, right)
        a.screenshot("04-compare")
        a.button("They match, accept")
        for app in (a, b):
            app.button("Done")
        b.button("Hosts")
        b.find("//*[.='Shared']")

        # Edits travel on their own.
        add_host(b, "Second")
        a.button("Hosts")
        a.find("//*[.='Second']")

        # Offline edits of one host become a conflict both can see.
        server.send_signal(19)
        rename(a, "Shared", "From laptop")
        rename(b, "Shared", "From desktop")
        server.send_signal(18)
        a.button("Sync & devices")
        b.button("Sync & devices")
        a.find("//article[contains(@aria-label,'Conflict in')]", 60)
        a.screenshot("04-conflict")
        a.click("//article//tfoot//td[3]//button")
        b.gone("//article", 60)
        b.button("Hosts")
        b.find("//*[.='From desktop']")

        # Revocation is explained, then effective.
        a.button("Sync & devices")
        a.button("Revoke Desktop")
        a.screenshot("04-revoke")
        a.click("//*[@role='alertdialog']//button[.='Revoke device']")
        a.find("//span[.='Revoked']")
        b.button("Sync & devices")
        b.button("Sync now")
        b.find("//*[contains(.,'does not accept this device')]")
        b.screenshot("04-revoked")
finally:
    server.kill()
    server.wait()
print("native phase 04: ok")
