"""Two real apps without any server: pairing, sync, an absent device, the
monitor panel next to a busy terminal, and revocation.

Run inside scripts/with-openssh.sh, after building the desktop binary.
"""
import os
import time

from driver import App, wait_text

PORT = os.environ["ENODIA_TEST_SSH_PORT"]
MASTER = "fixture master"


def start(app):
    app.fill("Master password", MASTER)
    app.fill("Repeat master password", MASTER)
    app.button("Start in local mode")


def add_host(app, name, address="db.example.com", port="22"):
    app.button("New host")
    app.fill("Address", address)
    app.fill("Port", port)
    app.fill("Username", "tester")
    app.fill("Name", name)
    app.button("Save")


def value(app, label):
    return app.call("GET", f"/element/{app.find(f'//p[.=%r]/following-sibling::div/p' % label)}/text")


with App() as a, App(port=4456, display=":98") as b:
    start(a)
    start(b)
    add_host(a, "Fixture", "127.0.0.1", PORT)

    a.button("Sync & devices")
    a.button("Sync without a server…")
    a.fill("Name of this device", "Laptop")
    a.screenshot("05-direct")
    a.button("Turn on")
    a.find("//p[contains(.,'This device answers at')]")
    a.button("Add a device…")
    address, code = value(a, "Address"), value(a, "Pairing code")
    a.screenshot("05-invite")
    b.button("Sync & devices")
    b.button("Join my other device…")
    b.fill("Address", address)
    b.fill("Pairing code", code)
    b.fill("Name of this device", "Desktop")
    b.button("Continue")
    number = "//p[starts-with(@aria-label,'Number')]"
    left, right = (app.call("GET", f"/element/{app.find(number)}/text") for app in (a, b))
    assert left == right, (left, right)
    a.button("They match, accept")
    for app in (a, b):
        app.button("Done")
    connected = "//ul[@aria-label='Direct connections']//p[starts-with(.,'Connected')]"
    a.find(connected, 30)
    b.find(connected, 30)
    a.screenshot("05-connected")

    # Edits travel by themselves, also the ones made while the peer is away.
    b.button("Hosts")
    b.find("//*[.='Fixture']")
    a.button("Vault unlocked, lock now")
    b.button("Sync & devices")
    b.find("//p[contains(.,'Peer unreachable. Local changes are saved')]", 40)
    b.screenshot("05-unreachable")
    b.button("Hosts")
    add_host(b, "Offline edit")
    a.fill("Master password", MASTER)
    a.button("Unlock")
    a.button("Hosts")
    a.find("//*[.='Offline edit']", 60)

    # The monitor reads the host while its terminal is busy.
    a.button("Actions for Fixture")
    a.click("//*[@role='menuitem' and .='Connect']")
    a.button("Trust and connect")
    a.fill("Host password", "correct-horse")
    a.button("Connect")
    a.find("//section[contains(@aria-label,', Connected')]")
    wait_text(a, "$")
    a.button("Monitor")
    a.find("//section[@aria-label='Panel']//h3[.='CPU']/following-sibling::p[contains(.,'%')]")
    a.click("//*[contains(@class,'xterm-screen')]")
    a.keys("for i in $(seq 1 60); do seq 1 2000; sleep 0.1; done; echo do''ne")
    a.keys("", "ENTER")
    read = "//section[@aria-label='Panel']//*[@role='status']"
    first = a.call("GET", f"/element/{a.find(read)}/text")
    time.sleep(6)
    assert a.call("GET", f"/element/{a.find(read)}/text") != first, "metrics stopped"
    wait_text(a, "done", 40)
    a.screenshot("05-monitor")
    a.click("//*[@role='tab' and .='Logs']")
    a.screenshot("05-logs")
    a.button("Close panel")
    a.gone("//section[@aria-label='Panel']")

    a.button("Sync & devices")
    a.button("Revoke Desktop")
    a.click("//*[@role='alertdialog']//button[.='Revoke device']")
    a.find("//span[.='Revoked']")
    b.button("Sync & devices")
    b.button("Try all now")
    b.find("//p[contains(.,'does not accept this one')]", 40)
    b.screenshot("05-revoked")
print("native phase 05: ok")
