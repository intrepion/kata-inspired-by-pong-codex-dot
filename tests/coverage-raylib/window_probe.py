"""Raylib behavior checks on an authenticated Xvfb created only for this test."""
from contextlib import contextmanager
import ctypes as C
import json
import os
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "coverage-softbuffer"))
from private_x11 import X, display, until

TITLE = "Pong / raylib-rs"
PADDLE = 0x59F2D9


@contextmanager
def connection(env):
    previous = os.environ.get("XAUTHORITY")
    os.environ["XAUTHORITY"] = env["XAUTHORITY"]
    try:
        x = X(env["DISPLAY"])
    finally:
        if previous is None:
            del os.environ["XAUTHORITY"]
        else:
            os.environ["XAUTHORITY"] = previous
    try:
        yield x
    finally:
        x.x.XCloseDisplay(x.handle)


@contextmanager
def app(binary, env, work, label, *args):
    log = work / f"{label}.log"
    with log.open("wb") as stream:
        proc = subprocess.Popen([binary, *args], env=env, stdout=stream, stderr=subprocess.STDOUT)
        try:
            yield proc, log
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=4)


def find_window(x, proc):
    def find():
        if proc.poll() is not None:
            raise AssertionError("Raylib exited before its test window was ready")
        windows = [w for w in x.children() if x.title(w) == TITLE]
        assert len(windows) <= 1
        return windows[0] if windows else None

    window = until(find)
    until(lambda: paddle_position(x, window))
    return window


@contextmanager
def held(x, window, sym):
    focused, revert = C.c_ulong(), C.c_int()
    assert x.x.XGetInputFocus(x.handle, C.byref(focused), C.byref(revert))
    assert focused.value == window and x.title(window) == TITLE
    code = x.x.XKeysymToKeycode(x.handle, sym)
    assert code and x.fake_key(x.handle, code, 1, 0)
    x.x.XSync(x.handle, 0)
    try:
        yield
    finally:
        assert x.fake_key(x.handle, code, 0, 0)
        x.x.XSync(x.handle, 0)


def tap(x, window, symbol):
    with held(x, window, symbol):
        time.sleep(0.085)
    time.sleep(0.07)


def paddle_position(x, window):
    # Read a single vertical paddle column from this exact test-owned drawable.
    # No snapshot or pixels are retained; a geometry assertion uses its centroid.
    lib = x.x
    P, U, I, W = C.c_void_p, C.c_uint, C.c_int, C.c_ulong
    lib.XGetImage.argtypes = [P, W, I, I, U, U, W, I]
    lib.XGetImage.restype = P
    lib.XGetPixel.argtypes = [P, I, I]
    lib.XGetPixel.restype = W
    lib.XDestroyImage.argtypes = [P]
    lib.XDestroyImage.restype = I
    width, height = x.extent(window)
    scale = min(width / 900, height / 536)
    ox, oy = (width - 900 * scale) / 2, (height - 536 * scale) / 2
    rows = int(500 * scale)
    # The window can have its title before X maps it, and a resize is
    # asynchronous. Handle that transient BadMatch instead of letting Xlib
    # exit the test process (which would bypass its child cleanup).
    class Error(C.Structure):
        _fields_ = [("type", I), ("display", P), ("resource", W), ("serial", W),
                    ("code", C.c_ubyte), ("request", C.c_ubyte), ("minor", C.c_ubyte)]
    failures = []
    callback_type = C.CFUNCTYPE(I, P, C.POINTER(Error))
    @callback_type
    def collect(_display, error):
        failures.append((error.contents.code, error.contents.request))
        return 0

    lib.XSetErrorHandler.argtypes = [P]
    lib.XSetErrorHandler.restype = P
    previous = lib.XSetErrorHandler(C.cast(collect, P))
    try:
        image = lib.XGetImage(x.handle, window, int(ox + 38 * scale), max(0, int(oy)),
                              1, rows, W(-1), 2)
        lib.XSync(x.handle, 0)
    finally:
        lib.XSetErrorHandler(previous)
    if any(failure != (8, 73) for failure in failures):
        raise AssertionError(f"Unexpected X11 error sampling the test drawable: {failures}")
    if not image:
        return None
    try:
        matches = [i for i in range(rows) if (lib.XGetPixel(image, 0, i) & 0xFFFFFF) == PADDLE]
        return (sum(matches) / len(matches)) / scale if len(matches) >= int(20 * scale) else None
    finally:
        lib.XDestroyImage(image)


def resize(x, window, extent):
    x.x.XResizeWindow(x.handle, window, *extent)
    x.x.XSync(x.handle, 0)
    until(lambda: x.extent(window), lambda result: result == extent)


def live(binary, env, work):
    with connection(env) as x:
        assert not x.children(), "Expected a fresh display before launching Raylib"
        with app(binary, env, work, "live") as (proc, _):
            window = find_window(x, proc)
            initial = until(lambda: paddle_position(x, window))
            x.focus(window)
            tap(x, window, 0x20)  # Space starts.
            with held(x, window, ord("w")):
                until(lambda: paddle_position(x, window), lambda y: y is not None and y < initial - 20)
            time.sleep(0.08)
            stopped = until(lambda: paddle_position(x, window))
            time.sleep(0.09)
            assert abs(until(lambda: paddle_position(x, window)) - stopped) < 2
            x.focus(x.root)
            time.sleep(0.08)
            x.focus(window)
            with held(x, window, ord("s")):
                time.sleep(0.15)
                assert abs(until(lambda: paddle_position(x, window)) - stopped) < 2
            tap(x, window, 0x20)  # Focus loss paused; Space explicitly resumes.
            with held(x, window, ord("s")):
                until(lambda: paddle_position(x, window), lambda y: y is not None and y > stopped + 20)
            tap(x, window, ord("r"))
            until(lambda: paddle_position(x, window), lambda y: y is not None and abs(y - initial) < 3)
            for size in [(650, 380), (1000, 590)]:
                resize(x, window, size)
                until(lambda: paddle_position(x, window), lambda y: y is not None and abs(y - initial) < 5)
            resize(x, window, (84, 60))
            time.sleep(0.12)
            assert proc.poll() is None, "unusually small viewport closed the game"
            # Send the press while the verified test window exists; release follows
            # automatically on this disposable display even when the app exits.
            with held(x, window, 0xFF1B):
                assert proc.wait(timeout=4) == 0
    print("Raylib private X11: movement/release, focus pause/resume, restart, resize and Escape passed.")


def benchmark_contract(binary, env, work):
    """Exercise the opt-in timing-mode control flow, not performance comparisons."""
    with connection(env) as x:
        assert not x.children()
        with app(binary, env, work, "timing-contract", "--benchmark") as (proc, log):
            window = find_window(x, proc)
            x.focus(window)
            time.sleep(6)
            resize(x, window, (760, 440))
            assert proc.wait(timeout=18) == 0
    rows = [json.loads(line.removeprefix("PONG_BENCHMARK "))
            for line in log.read_text().splitlines() if line.startswith("PONG_BENCHMARK ")]
    entry, = rows
    assert entry["metric"] == "frame_callback_interval_ms"
    assert entry["samples"] > 0 and entry["resized"] is True
    print("Raylib callback timer contract passed (no performance figures reported).")


def replay_abort(binary, env, work):
    with connection(env) as x:
        assert not x.children()
        with app(binary, env, work, "replay-abort", "--scripted-test") as (proc, log):
            window = find_window(x, proc)
            x.focus(window)
            until(lambda: paddle_position(x, window))
            with held(x, window, 0xFF1B):
                assert proc.wait(timeout=4) == 0
    assert not any('"finished":true' in line for line in log.read_text().splitlines()
                   if line.startswith("{"))
    print("Raylib scripted mode exits cleanly on focused Escape.")
