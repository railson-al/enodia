"""Right-click menus, terminal paste and dragging hosts. Needs no SSH server.

Also needs `xdotool`; override with ENODIA_XDOTOOL.
"""
import os
import subprocess
import time

from driver import App, wait_text


# The X11 mouse: WebDriver input starts neither native drags nor context menus.
def mouse(*args):
    subprocess.run([XDOTOOL, *map(str, args)], env={**os.environ, "DISPLAY": ":97"}, check=True)


def rect(app, xpath):
    box = app.call("GET", f"/element/{app.find(xpath)}/rect")
    return box["x"], box["y"], box["width"], box["height"]


def click(app, xpath, button=1):
    x, y, width, height = rect(app, xpath)
    mouse("mousemove", int(x + width / 2), int(y + height / 2))
    time.sleep(0.1)
    mouse("click", button)


def right_click(app, xpath):
    click(app, xpath, 3)
    app.find("//*[@role='menu']")
    time.sleep(0.2)


def choose(app, xpath, item):
    right_click(app, xpath)
    click(app, f"//*[@role='menuitem'][normalize-space()='{item}']")
    app.gone("//*[@role='menu']")
    time.sleep(0.2)


def drag(app, source, target, height=0.5):
    (x, top, _, size), (_, to, _, span) = rect(app, source), rect(app, target)
    x, start, end = x + 60, top + size / 2, to + span * height
    mouse("mousemove", int(x), int(start), "mousedown", 1)
    time.sleep(0.2)
    for step in range(1, 11):
        mouse("mousemove", int(x + step * 2), int(start + (end - start) * step / 10))
        time.sleep(0.05)
    time.sleep(0.2)
    mouse("mouseup", 1)


def row(name):
    return f"//*[@role='treeitem'][@aria-label='{name}']"


def rows(app):
    return app.js("return [...document.querySelectorAll('[role=treeitem]')]"
                  ".map(e => e.ariaLevel + ':' + e.ariaLabel)")


def expect_rows(app, *wanted):
    deadline = time.monotonic() + 5
    while rows(app) != list(wanted):
        if time.monotonic() > deadline:
            raise AssertionError(f"{rows(app)} is not {list(wanted)}")
        time.sleep(0.1)


XDOTOOL = os.environ.get("ENODIA_XDOTOOL", "xdotool")
TERMINAL = "//section[contains(@aria-label, 'Local terminal')]//*[contains(@class, 'xterm-screen')]"
TAB = "//*[@role='tab']"

with App() as app:
    app.fill("Master password", "fixture master")
    app.fill("Repeat master password", "fixture master")
    app.button("Start in local mode")
    for name in ("one", "two", "three"):
        app.button("New host")
        app.fill("Address", "127.0.0.1")
        app.fill("Username", "tester")
        app.fill("Name", name)
        app.button("Save")
        app.gone("//*[@role='dialog']")
    app.button("New group")
    app.fill("Group name", "Servers")
    app.button("Save")
    app.gone("//*[@role='dialog']")
    app.button("Terminal")
    expect_rows(app, "1:Servers", "1:one", "1:two", "1:three")

    drag(app, row("three"), row("one"), 0.2)
    expect_rows(app, "1:Servers", "1:three", "1:one", "1:two")
    drag(app, row("one"), row("Servers"))
    expect_rows(app, "1:Servers", "2:one", "1:three", "1:two")
    drag(app, row("two"), row("one"), 0.8)
    expect_rows(app, "1:Servers", "2:one", "2:two", "1:three")
    drag(app, row("one"), row("three"), 3)
    expect_rows(app, "1:Servers", "2:two", "1:three", "1:one")
    print("drag ok")

    app.button("New local terminal")
    app.find(TERMINAL)
    time.sleep(1)
    app.keys("echo first-$((40+2))")
    wait_text(app, "first-42")
    choose(app, TERMINAL, "Select all")
    choose(app, TERMINAL, "Copy")
    app.keys("clear")
    time.sleep(0.5)
    choose(app, TERMINAL, "Paste")
    app.find("//*[@role='alertdialog'][contains(., 'first-42')]")
    app.screenshot("menus-paste")
    app.button("Cancel")
    app.gone("//*[@role='alertdialog']")
    print("copy and paste ok")

    right_click(app, TERMINAL)
    app.find("//*[@role='menuitem'][normalize-space()='Split right']")
    app.screenshot("menus-terminal")
    app.click("//*[@role='menuitem'][normalize-space()='Split right']")
    app.find(f"({TERMINAL})[2]")
    time.sleep(1)
    app.keys("echo second-$((40+3))")
    wait_text(app, "second-43")
    assert app.js("return [...document.querySelectorAll('section')].findIndex(s => s.contains(document.activeElement))") == 1
    print("split focus ok")

    app.button("New local terminal")
    choose(app, f"({TAB})[1]", "Rename")
    app.find("//input[@aria-label='Tab name']")
    time.sleep(0.2)
    app.keys("work")
    app.find(f"{TAB}[contains(., 'work')]")
    right_click(app, f"({TAB})[1]")
    app.find("//*[@role='menuitem'][normalize-space()='Close others']")
    app.screenshot("menus-tab")
    app.click("//*[@role='menuitem'][normalize-space()='Close others']")
    app.click("//*[@role='alertdialog']//button[normalize-space()='Close']")
    app.gone(f"({TAB})[2]")
    print("tab menu ok")

    # A program that tracks the mouse gets the right click; Shift still opens the menu.
    click(app, TERMINAL)
    app.keys("printf '\\033[?1000h'\ue007")
    time.sleep(0.5)
    x, y, width, height = rect(app, TERMINAL)
    mouse("mousemove", int(x + width / 2), int(y + height / 2), "click", 3)
    time.sleep(0.5)
    app.gone("//*[@role='menu']", 1)
    mouse("keydown", "shift", "click", 3, "keyup", "shift")
    app.find("//*[@role='menu']")
    print("mouse tracking ok")
