"""SFTP, snippets, command palette and tmux in the real app."""
import os
import tempfile
import time
from pathlib import Path

PORT = os.environ["ENODIA_TEST_SSH_PORT"]
MASTER = "fixture master"
folder = Path(tempfile.mkdtemp(prefix="enodia-files-"))
upload = folder / "hello.txt"
upload.write_text("hello from enodia\n")
os.environ["ENODIA_TEST_DIALOG"] = str(upload)

from driver import App, wait_text  # noqa: E402


def choose(app, current, option):
    app.click(f"//button[@role='combobox' and normalize-space()='{current}']")
    app.click(f"//*[@role='option' and normalize-space()='{option}']")
    app.gone("//*[@role='listbox']")


with App() as app:
    app.fill("Master password", MASTER)
    app.fill("Repeat master password", MASTER)
    app.button("Start in local mode")
    app.button("Add host")
    app.fill("Address", "127.0.0.1")
    app.fill("Port", PORT)
    app.fill("Username", "tester")
    app.fill("Name", "Fixture")
    app.click("//summary[.='More options']")
    choose(app, "Direct SSH", "Direct SSH with tmux")
    app.button("Save")

    app.button("Files")
    choose(app, "Choose a host…", "Fixture")
    app.button("Trust and connect")
    app.fill("Host password", "correct-horse")
    app.button("Connect")
    app.button("Upload…")
    app.find("//span[contains(.,'Completed')]")
    app.find("//td//span[.='hello.txt']")
    app.screenshot("03-sftp")
    app.button("Actions for hello.txt")
    app.click("//*[@role='menuitem' and .='Download…']")
    app.find("//*[@role='alert' and contains(.,'already exists')]")
    upload.write_text("changed locally\n")
    app.button("Replace")
    app.find("(//span[contains(.,'Completed')])[2]")
    assert upload.read_text() == "hello from enodia\n"

    app.button("Hosts")
    app.button("Actions for Fixture")
    app.click("//*[@role='menuitem' and .='Connect']")
    app.fill("Host password", "correct-horse")
    app.click("//label[contains(.,'Save in the vault')]")
    app.button("Connect")
    app.find("//section[contains(@aria-label,', Connected')]")
    wait_text(app, "[enodia-")

    app.button("Snippets")
    app.button("Add snippet")
    app.fill("Title", "Loop")
    app.fill("Command", "for i in 1 2; do")
    for line in ("echo snip-$i", "done"):
        app.keys("", "ENTER")
        app.keys(line)
    app.button("Save")
    app.button("Run Loop")
    app.find("//*[@role='alertdialog']//pre[contains(.,'snip-')]")
    app.screenshot("03-review")
    app.click("//*[@role='alertdialog']//button[.='Run']")
    wait_text(app, "snip-2")
    app.screenshot("03-tmux")

    app.button("Close pane")
    app.find("//*[@role='alertdialog' and contains(.,'keeps running on the host')]")
    app.click("//*[@role='alertdialog']//button[.='Close']")
    app.button("Hosts")
    app.button("Actions for Fixture")
    app.click("//*[@role='menuitem' and .='tmux sessions…']")
    app.button("Attach")
    wait_text(app, "snip-2")

    app.keys("p", "CTRL", "SHIFT")
    app.find("//input[@placeholder='Search hosts and actions']")
    app.screenshot("03-palette")
    app.keys("split right")
    app.keys("", "ENTER")
    app.find("(//section[contains(@aria-label,'127.0.0.1')])[2]")
    time.sleep(1)
    app.screenshot("03-split")
print("native phase 03: ok")
