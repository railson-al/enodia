"""Minimal WebDriver client for the real Tauri binary (Linux, WebKitGTK).

Runs the app on a private Xvfb display with a throwaway HOME, so it never
touches the developer's desktop, profile or key store.

Needs `Xvfb` and `WebKitWebDriver`; override with ENODIA_XVFB / ENODIA_WEBDRIVER.
"""
import base64
import json
import os
import shutil
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ELEMENT = "element-6066-11e4-a52e-4f735466cecf"
KEYS = {"ENTER": "", "ESC": "", "CTRL": "", "SHIFT": "", "TAB": ""}


class App:
    def __init__(self, home=None, port=4455, display=":97"):
        self.binary = os.environ.get("ENODIA_BINARY", str(ROOT / "target/debug/enodia"))
        self.own_home = home is None
        self.home = Path(home or tempfile.mkdtemp(prefix="enodia-native-"))
        self.base = f"http://127.0.0.1:{port}"
        self.session = None
        env = {k: v for k, v in os.environ.items()
               if k not in ("WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS")}
        for name in ("config", "data", "cache", "run"):
            (self.home / name).mkdir(parents=True, exist_ok=True)
        (self.home / "run").chmod(0o700)
        env.update(
            HOME=str(self.home), DISPLAY=display, GDK_BACKEND="x11",
            XDG_CONFIG_HOME=str(self.home / "config"), XDG_DATA_HOME=str(self.home / "data"),
            XDG_CACHE_HOME=str(self.home / "cache"), XDG_RUNTIME_DIR=str(self.home / "run"),
            # No session bus: proves the app works without an OS key store.
            DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent",
            TAURI_AUTOMATION="true", TAURI_WEBVIEW_AUTOMATION="true",
            LIBGL_ALWAYS_SOFTWARE="1", WEBKIT_DISABLE_DMABUF_RENDERER="1",
        )
        self.log = open(self.home / "app.log", "ab")
        self.procs = []
        try:
            self._start(env, port, display)
        except BaseException:
            self.close()
            raise

    def _start(self, env, port, display):
        self.procs = [
            subprocess.Popen([os.environ.get("ENODIA_XVFB", "Xvfb"), display, "-screen", "0",
                              "1280x800x24", "-nolisten", "tcp"], stdout=self.log, stderr=self.log),
        ]
        time.sleep(1)
        self.procs.append(subprocess.Popen(
            [os.environ.get("ENODIA_WEBDRIVER", "WebKitWebDriver"), f"--port={port}"],
            env=env, stdout=self.log, stderr=self.log))
        for _ in range(50):
            try:
                self._call("GET", "/status")
                break
            except (urllib.error.URLError, ConnectionError):
                time.sleep(0.1)
        started = time.monotonic()
        caps = {"capabilities": {"alwaysMatch": {"webkitgtk:browserOptions": {"binary": self.binary}}}}
        self.session = self._call("POST", "/session", caps)["sessionId"]
        self.find("//nav | //*[@role='dialog'] | //h1")
        self.startup = time.monotonic() - started

    def _call(self, method, path, body=None):
        request = urllib.request.Request(
            self.base + path, method=method,
            data=None if body is None else json.dumps(body).encode(),
            headers={"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=60) as response:
                return json.load(response)["value"]
        except urllib.error.HTTPError as error:
            raise RuntimeError(error.read().decode()) from None

    def call(self, method, path, body=None):
        return self._call(method, f"/session/{self.session}{path}", body)

    def js(self, script, *args):
        return self.call("POST", "/execute/sync", {"script": script, "args": list(args)})

    def find(self, xpath, timeout=15):
        deadline = time.monotonic() + timeout
        while True:
            found = self.call("POST", "/elements", {"using": "xpath", "value": xpath})
            if found:
                return found[0][ELEMENT]
            if time.monotonic() > deadline:
                raise AssertionError(f"not found: {xpath}\n{self.js('return document.body.innerText')}")
            time.sleep(0.1)

    def _present(self, xpath):
        try:
            return bool(self.call("POST", "/elements", {"using": "xpath", "value": xpath}))
        except RuntimeError as error:
            # Removed while the driver was answering; look again.
            if "stale element reference" in str(error):
                return True
            raise

    def gone(self, xpath, timeout=15):
        deadline = time.monotonic() + timeout
        while self._present(xpath):
            if time.monotonic() > deadline:
                raise AssertionError(f"still present: {xpath}")
            time.sleep(0.1)

    def click(self, xpath, timeout=15):
        self.call("POST", f"/element/{self.find(xpath, timeout)}/click", {})

    def button(self, name, timeout=15):
        self.click(f"//button[normalize-space()='{name}' or @aria-label='{name}']", timeout)

    def fill(self, label, text):
        xpath = f"//*[@id=//label[normalize-space()='{label}']/@for]"
        element = self.find(xpath)
        self.call("POST", f"/element/{element}/clear", {})
        self.call("POST", f"/element/{element}/value", {"text": text})

    def keys(self, text, *modifiers):
        actions = [{"type": "keyDown", "value": KEYS[m]} for m in modifiers]
        for char in text:
            actions += [{"type": "keyDown", "value": char}, {"type": "keyUp", "value": char}]
        actions += [{"type": "keyUp", "value": KEYS[m]} for m in reversed(modifiers)]
        self.call("POST", "/actions", {"actions": [{"type": "key", "id": "kb", "actions": actions}]})

    def screenshot(self, name):
        target = Path(os.environ.get("ENODIA_SHOTS", self.home)) / f"{name}.png"
        target.write_bytes(base64.b64decode(self.call("GET", "/screenshot")))
        return target

    def close(self):
        try:
            if self.session:
                self.call("DELETE", "")
        except Exception:  # noqa: BLE001 - teardown must continue
            pass
        for proc in reversed(self.procs):
            proc.terminate()
            proc.wait(timeout=10)
        self.log.close()
        if self.own_home:
            shutil.rmtree(self.home, ignore_errors=True)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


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
