"""Exercise only the Softbuffer processes on a fresh authenticated Xvfb display."""
from contextlib import contextmanager
import ctypes as C
import ctypes.util
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import time


def until(action, predicate=bool, seconds=8):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = action()
        if predicate(value):
            return value
        time.sleep(0.03)
    raise AssertionError("Timed out waiting for the private Softbuffer window")


@contextmanager
def display(work):
    xvfb = os.environ.get("PONG_TEST_XVFB") or shutil.which("Xvfb")
    if not xvfb:
        raise SystemExit("Xvfb is required for isolated Softbuffer window coverage")
    for _ in range(30):
        number = 170 + secrets.randbelow(400)
        socket = Path(f"/tmp/.X11-unix/X{number}")
        lock = Path(f"/tmp/.X{number}-lock")
        if not socket.exists() and not lock.exists():
            break
    else:
        raise RuntimeError("No unused local display")
    name = f":{number}"
    auth = work / "Xauthority"
    auth.touch(mode=0o600, exist_ok=False)
    subprocess.run(["xauth", "-q", "-f", str(auth), "add", name, "MIT-MAGIC-COOKIE-1",
                    secrets.token_hex(16)], check=True, timeout=4)
    with (work / "xvfb.log").open("wb") as log:
        server = subprocess.Popen([xvfb, name, "-screen", "0", "1280x1024x24",
                                   "-dpi", "96", "-nolisten", "tcp", "-auth", auth, "-noreset"],
                                  stdout=log, stderr=subprocess.STDOUT)
        try:
            def ready():
                if server.poll() is not None:
                    raise RuntimeError("Private Xvfb exited before startup")
                return socket.is_socket() and lock.exists() and lock.read_text().strip() == str(server.pid)
            until(ready, seconds=5)
            env = dict(os.environ, DISPLAY=name, XAUTHORITY=str(auth), XDG_SESSION_TYPE="x11", WINIT_X11_SCALE_FACTOR="1")
            for key in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "WINIT_UNIX_BACKEND"):
                env.pop(key, None)
            yield env, server
        finally:
            if server.poll() is None:
                server.terminate()
            try:
                server.wait(timeout=4)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait(timeout=4)


class X:
    def __init__(self, name):
        lib = C.CDLL(ctypes.util.find_library("X11"))
        fake = C.CDLL(ctypes.util.find_library("Xtst"))
        P, L, I, PP, PI = C.c_void_p, C.c_ulong, C.c_int, C.POINTER(C.c_void_p), C.POINTER(C.c_int)
        PL = C.POINTER(L)
        self.x = lib
        for host, function, args, result in [
            (lib, "XOpenDisplay", [C.c_char_p], P),
            (lib, "XDefaultRootWindow", [P], L),
            (lib, "XQueryTree", [P, L, PL, PL, C.POINTER(PL), C.POINTER(C.c_uint)], I),
            (lib, "XFetchName", [P, L, PP], I),
            (lib, "XFree", [P], I),
            (lib, "XSetInputFocus", [P, L, I, L], I),
            (lib, "XGetInputFocus", [P, PL, PI], I),
            (lib, "XKeysymToKeycode", [P, L], C.c_ubyte),
            (lib, "XResizeWindow", [P, L, C.c_uint, C.c_uint], I),
            (lib, "XGetGeometry", [P, L, PL, PI, PI, *([C.POINTER(C.c_uint)] * 4)], I),
            (lib, "XSync", [P, I], I),
            (lib, "XCloseDisplay", [P], I),
            (fake, "XTestFakeKeyEvent", [P, C.c_uint, I, L], I),
        ]:
            method = getattr(host, function)
            method.argtypes = args
            method.restype = result
        self.fake_key = fake.XTestFakeKeyEvent
        self.handle = self.x.XOpenDisplay(name.encode())
        if not self.handle:
            raise RuntimeError("Failed to open the isolated Xvfb display")
        self.root = self.x.XDefaultRootWindow(self.handle)

    def title(self, window):
        value = C.c_void_p()
        if not self.x.XFetchName(self.handle, window, C.byref(value)) or not value.value:
            return ""
        try:
            return C.string_at(value).decode("utf-8", errors="replace")
        finally:
            self.x.XFree(value)

    def children(self):
        root, parent = C.c_ulong(), C.c_ulong()
        count, result = C.c_uint(), C.POINTER(C.c_ulong)()
        assert self.x.XQueryTree(self.handle, self.root, C.byref(root), C.byref(parent),
                                 C.byref(result), C.byref(count))
        try:
            return [result[i] for i in range(count.value)]
        finally:
            if result:
                self.x.XFree(result)

    def focus(self, window):
        self.x.XSetInputFocus(self.handle, window, 2, 0)
        self.x.XSync(self.handle, 0)

    def press(self, window, symbol):
        self.press_code(window, self.x.XKeysymToKeycode(self.handle, symbol))

    def press_code(self, window, code):
        focused, revert = C.c_ulong(), C.c_int()
        assert self.x.XGetInputFocus(self.handle, C.byref(focused), C.byref(revert))
        assert focused.value == window and self.title(window).startswith("Pong softbuffer")
        assert code and self.fake_key(self.handle, code, 1, 0)
        assert self.fake_key(self.handle, code, 0, 0)
        self.x.XSync(self.handle, 0)

    def extent(self, window):
        r, x, y = C.c_ulong(), C.c_int(), C.c_int()
        out = [C.c_uint() for _ in range(4)]
        assert self.x.XGetGeometry(self.handle, window, C.byref(r), C.byref(x), C.byref(y),
                                   *(C.byref(v) for v in out))
        return out[0].value, out[1].value


def interactive(binary, env, server, work, captures=None, *, benchmark=False):
    # XOpenDisplay reads XAUTHORITY from the test process; leave no mutation behind.
    before = os.environ.get("XAUTHORITY")
    os.environ["XAUTHORITY"] = env["XAUTHORITY"]
    try:
        x = X(env["DISPLAY"])
    finally:
        if before is None:
            del os.environ["XAUTHORITY"]
        else:
            os.environ["XAUTHORITY"] = before
    try:
        assert not x.children(), "Xvfb must have no pre-existing windows before launch"
        if benchmark:
            assert captures is None
            log_path = work / "softbuffer-timer.log"
            args = [binary, "--benchmark"]
        elif captures is not None:
            log_path = work / "softbuffer-replay.log"
            args = [binary, "--scripted-test", "--scripted-captures", captures]
        else:
            log_path = work / "softbuffer-live.log"
            args = [binary]
        with log_path.open("wb") as log:
            app = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT, env=env)
            try:
                def find():
                    if app.poll() is not None or server.poll() is not None:
                        raise AssertionError("Softbuffer or the private display exited early")
                    windows = [w for w in x.children() if "Pong softbuffer" in x.title(w)]
                    assert len(windows) <= 1
                    return windows[0] if windows else None

                window = until(find)
                if benchmark:
                    until(lambda: x.title(window), lambda s: "BENCHMARK" in s)
                    x.focus(window)
                    x.press(window, 0xFF1B)  # The timer owns exit, not live input.
                    x.press(window, ord("r"))
                    x.focus(x.root)
                    time.sleep(0.12)
                    x.focus(window)
                    time.sleep(6)
                    dimensions = (760, 440)
                    x.x.XResizeWindow(x.handle, window, *dimensions)
                    x.x.XSync(x.handle, 0)
                    until(lambda: x.extent(window), lambda result: result == dimensions)
                    assert app.wait(timeout=18) == 0
                    return log_path.read_text()
                if captures is not None:
                    until(lambda: x.title(window), lambda s: "SCRIPTED" in s)
                    x.focus(window)
                    x.press(window, 0xFF1B)  # Escape must not stop scripted replay.
                    x.press(window, ord("r"))
                    assert app.wait(timeout=22) == 0
                    return log_path.read_text()
                until(lambda: x.title(window), lambda s: "Ready" in s)
                x.focus(window)
                x.press(window, 0x20)  # Space
                until(lambda: x.title(window), lambda s: "Playing" in s)
                # Winit 0.30.13 maps X11 keycode 248 (evdev 240) to
                # PhysicalKey::Unidentified. A real X11 key event still arrives.
                x.press_code(window, 248)
                assert "Playing" in x.title(window)
                x.press(window, ord("w"))
                x.focus(x.root)
                until(lambda: x.title(window), lambda s: "Paused" in s)
                x.focus(window)
                x.press(window, 0x20)
                until(lambda: x.title(window), lambda s: "Playing" in s)
                for size in ((640, 360), (920, 530)):
                    x.x.XResizeWindow(x.handle, window, *size)
                    x.x.XSync(x.handle, 0)
                    until(lambda: x.extent(window), lambda result: result == size)
                    x.press(window, 0x20)
                    until(lambda: x.title(window), lambda s: "Paused" in s)
                    x.press(window, ord("r"))
                    until(lambda: x.title(window), lambda s: "Playing" in s)
                x.press(window, 0xFF1B)  # Escape
                assert app.wait(timeout=5) == 0
            finally:
                if app.poll() is None:
                    app.terminate()
                    try:
                        app.wait(timeout=4)
                    except subprocess.TimeoutExpired:
                        app.kill()
                        app.wait(timeout=4)
        print("Softbuffer private X11: keyboard, focus pause/resume, both window sizes and Escape passed.")
    finally:
        x.x.XCloseDisplay(x.handle)
