"""Drive input and timing modes in Softbuffer's authenticated test display."""
from contextlib import contextmanager
import ctypes as C
import json
import os
import subprocess
import time

from private_x11 import X, until


@contextmanager
def app_window(binary, env, server, work, mode):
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
        assert not x.children(), "Expected an empty isolated display"
        args = [binary] if mode == "unknown-key" else [binary, "--benchmark"]
        log = work / f"{mode}.log"
        with log.open("wb") as stream:
            app = subprocess.Popen(args, env=env, stdout=stream, stderr=subprocess.STDOUT)
            try:
                def find():
                    assert app.poll() is None and server.poll() is None
                    windows = [w for w in x.children() if x.title(w).startswith("Pong softbuffer")]
                    assert len(windows) <= 1
                    return windows[0] if windows else None

                window = until(find)
                yield x, window, app, log
            finally:
                if app.poll() is None:
                    app.terminate()
                    try:
                        app.wait(timeout=4)
                    except subprocess.TimeoutExpired:
                        app.kill()
                        app.wait(timeout=4)
    finally:
        x.x.XCloseDisplay(x.handle)


def unidentified_key(binary, env, server, work):
    with app_window(binary, env, server, work, "unknown-key") as (x, window, app, _):
        until(lambda: x.title(window), lambda s: "Ready" in s)
        x.focus(window)
        focused, revert = C.c_ulong(), C.c_int()
        assert x.x.XGetInputFocus(x.handle, C.byref(focused), C.byref(revert))
        assert focused.value == window
        # Winit 0.30.13 maps X11 keycode 248 (evdev 240) to
        # PhysicalKey::Unidentified. Deliver its press and release on this display.
        code = 248
        assert x.fake_key(x.handle, code, 1, 0)
        assert x.fake_key(x.handle, code, 0, 0)
        x.x.XSync(x.handle, 0)
        x.press(window, 0x20)
        until(lambda: x.title(window), lambda s: "Playing" in s)
        x.press(window, 0xFF1B)
        assert app.wait(timeout=5) == 0
    print("Softbuffer private X11 ignored an unidentified key and accepted fresh controls.")


def benchmark_contract(binary, env, server, work):
    with app_window(binary, env, server, work, "timer") as (x, window, app, log):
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
    entry, = [json.loads(line.removeprefix("PONG_BENCHMARK "))
              for line in log.read_text().splitlines() if line.startswith("PONG_BENCHMARK ")]
    assert entry["metric"] == "frame_callback_interval_ms"
    assert entry["samples"] > 0 and entry["resized"] is True
    print("Softbuffer callback timer contract passed (no performance figures reported).")
