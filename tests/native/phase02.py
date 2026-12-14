"""Vault, hosts, host key review, SSH terminal, splits and layout restore.

Run inside scripts/with-openssh.sh, after building the desktop binary.
"""
import os
import tempfile
import time

from driver import App

PORT = os.environ["ENODIA_TEST_SSH_PORT"]
MASTER = "fixture master"


def screen_text(app):
    # xterm's DOM renderer keeps the visible rows as text.
    return app.js("return [...document.querySelectorAll('.xterm-rows')].filter(e=>e.offsetParent)"
                  ".map(e=>[...e.children].map(r=>r.textContent).join('\\n')).join('\\n---\\n')")


def wait_text(app, text, timeout=20):
    deadline = time.monotonic() + timeout
    while text not in screen_text(app).replace("\xa0", " "):
        if time.monotonic() > deadline:
            raise AssertionError(f"{text!r} not on screen:\n{screen_text(app)}\n{app.js('return document.body.innerText')}")
        time.sleep(0.1)


home = tempfile.mkdtemp(prefix="enodia-native-")
with App(home) as app:
    app.screenshot("02-onboarding")
    app.fill("Master password", MASTER)
    app.fill("Repeat master password", MASTER)
    app.button("Start in local mode")
    app.button("Add host")
    app.fill("Address", "127.0.0.1")
    app.fill("Port", PORT)
    app.fill("Username", "tester")
    app.fill("Name", "Fixture")
    app.button("Save")
    app.button("Actions for Fixture")
    app.screenshot("02-hosts")
    app.click("//*[@role='menuitem' and .='Connect']")
    app.find("//h2[contains(.,'Unknown host')]")
    app.screenshot("02-host-key")
    app.button("Trust and connect")
    app.fill("Host password", "correct-horse")
    app.screenshot("02-password")
    app.button("Connect")
    app.find("//section[contains(@aria-label,', Connected')]")
    wait_text(app, "$")
    app.keys("echo aO''Kb")
    app.keys("", "ENTER")
    wait_text(app, "aOKb")

    app.button("Split right")
    app.find("//h2 | //label[normalize-space()='Host password']")
    app.fill("Host password", "correct-horse")
    app.button("Connect")
    time.sleep(1)
    app.keys("echo se''cond; stty size")
    app.keys("", "ENTER")
    wait_text(app, "second")
    app.button("New local terminal")
    wait_text(app, "$")
    app.screenshot("02-local")
    app.click("//*[@role='tab'][1]")
    wait_text(app, "aOKb")
    app.screenshot("02-split")

    app.button("Vault unlocked, lock now")
    app.find("//h2[.='Vault locked']")
    app.keys("")
    app.screenshot("02-locked-live")
    app.fill("Master password", MASTER)
    app.button("Unlock")
    app.find("//*[@role='treeitem' and @aria-label='Fixture']")
    app.button("Settings")
    app.find("//h1[.='Settings']")
    app.screenshot("02-settings")
    time.sleep(1)

with App(home) as app:
    app.fill("Master password", MASTER)
    app.button("Unlock")
    app.find("//p[contains(.,'restored and is not connected')]")
    app.screenshot("02-restored")
    assert len(app.call("POST", "/elements", {"using": "xpath", "value": "//*[@role='tab']"})) == 2
print("native phase 02: ok")
