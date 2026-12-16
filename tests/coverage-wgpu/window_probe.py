"""Raw wgpu behavior checks on an authenticated Xvfb created only for this test."""
from contextlib import contextmanager
import ctypes as C
import os
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "coverage-softbuffer"))
from private_x11 import X, until

TITLE = "Pong raw wgpu"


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
            raise AssertionError("Raw wgpu exited before its test window was ready")
        windows = [w for w in x.children() if x.title(w).startswith(TITLE)]
        assert len(windows) <= 1
        return windows[0] if windows else None

    window = until(find)
    until(lambda: paddle_position(x, window))
    return window


@contextmanager
def held(x, window, sym):
    focused, revert = C.c_ulong(), C.c_int()
    assert x.x.XGetInputFocus(x.handle, C.byref(focused), C.byref(revert))
    assert focused.value == window and x.title(window).startswith(TITLE)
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
    scale = min(width / 900, height / 500)
    ox, oy = (width - 900 * scale) / 2, (height - 500 * scale) / 2
    rows = min(int(500 * scale), height - int(oy))
    if rows < 1:
        return None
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
        # Readback may expose linear UNORM or converted sRGB channel values.
        palette = {0x59F2D9, 0xA0F9ED, 0xA0FAED}
        matches = [i for i in range(rows) if (lib.XGetPixel(image, 0, i) & 0xFFFFFF) in palette]
        return (sum(matches) / len(matches)) / scale if len(matches) >= int(20 * scale) else None
    finally:
        lib.XDestroyImage(image)


def resize(x, window, extent):
    x.x.XResizeWindow(x.handle, window, *extent)
    x.x.XSync(x.handle, 0)
    until(lambda: x.extent(window), lambda result: result == extent)


def live(binary, env, work):
    with connection(env) as x:
        assert not x.children(), "Expected a fresh display before launching Raw wgpu"
        with app(binary, env, work, "live") as (proc, _):
            window = find_window(x, proc)
            until(lambda: x.title(window), lambda title: " | Ready | " in title)
            initial = until(lambda: paddle_position(x, window))
            # Let the initial FocusIn/FocusOut events settle before the first
            # press so the startup action cannot share a focus-loss frame.
            x.focus(window)
            time.sleep(0.18)
            # XKB 248 maps to the pinned Winit's unidentified evdev 240.
            focused, revert = C.c_ulong(), C.c_int()
            assert x.x.XGetInputFocus(x.handle, C.byref(focused), C.byref(revert))
            assert focused.value == window
            assert x.fake_key(x.handle, 248, 1, 0) and x.fake_key(x.handle, 248, 0, 0)
            x.x.XSync(x.handle, 0)
            assert " | Ready | " in x.title(window)
            tap(x, window, 0xFF0D)  # Return starts.
            until(lambda: x.title(window), lambda title: " | Playing | " in title)
            with held(x, window, ord("w")):
                try:
                    until(lambda: paddle_position(x, window), lambda y: y is not None and y < initial - 20)
                except AssertionError:
                    raise AssertionError(f"Up did not move the paddle: {initial=}; observed={paddle_position(x, window)}") from None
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
            until(lambda: x.title(window), lambda title: " | Paused | " in title)
            tap(x, window, 0x20)  # Space resumes after focus loss.
            with held(x, window, ord("s")):
                until(lambda: paddle_position(x, window), lambda y: y is not None and y > stopped + 20)
            tap(x, window, ord("r"))
            until(lambda: paddle_position(x, window), lambda y: y is not None and abs(y - initial) < 3)
            for size in [(720, 400), (1080, 600)]:
                resize(x, window, size)
                until(lambda: paddle_position(x, window), lambda y: y is not None and abs(y - initial) < 5)
            with held(x, window, 0xFF1B):  # Focused Escape closes this client.
                assert proc.wait(timeout=5) == 0
        assert not x.children(), "First test window must be gone before checking WM close"
        quiet = {key: value for key, value in env.items() if key != "PONG_WGPU_REPORT_BACKEND"}
        with app(binary, quiet, work, "window-close") as (proc, log):
            window = find_window(x, proc)
            close_window(x, window)
            assert proc.wait(timeout=5) == 0
            assert "PONG_WGPU_LINUX_ADAPTER" not in log.read_text()
            assert "PONG_WGPU_DIAGNOSTIC" not in log.read_text()

    print("Raw wgpu private X11: movement/release, focus pause/resume, restart, both sizes, Escape and window close passed.")


def close_window(x, window):
    # Deliver the same WM_DELETE_WINDOW protocol a window manager uses, only
    # to the exact client we launched on the isolated, otherwise empty X server.
    P, U, I, L = C.c_void_p, C.c_ulong, C.c_int, C.c_long

    class Message(C.Structure):
        _fields_ = [("type", I), ("serial", U), ("send_event", I), ("display", P),
                    ("window", U), ("message_type", U), ("format", I), ("data", L * 5)]

    class Event(C.Union):
        _fields_ = [("message", Message), ("padding", L * 24)]

    assert x.title(window).startswith(TITLE)
    x.x.XInternAtom.argtypes = [P, C.c_char_p, I]
    x.x.XInternAtom.restype = U
    protocols = x.x.XInternAtom(x.handle, b"WM_PROTOCOLS", 1)
    delete_window = x.x.XInternAtom(x.handle, b"WM_DELETE_WINDOW", 1)
    assert protocols and delete_window
    event = Event()
    event.message = Message(33, 0, 1, x.handle, window, protocols, 32, (L * 5)(delete_window))
    x.x.XSendEvent.argtypes = [P, U, I, L, C.POINTER(Event)]
    x.x.XSendEvent.restype = I
    assert x.x.XSendEvent(x.handle, window, 0, 0, C.byref(event))
    x.x.XSync(x.handle, 0)


def scripted_with_ignored_keys(binary, env, work, frames):
    with connection(env) as x:
        assert not x.children(), "Expected an empty private display before replay"
        with app(binary, env, work, "scripted", "--scripted-test", "--scripted-captures", frames) as (proc, log):
            window = find_window(x, proc)
            x.focus(window)
            time.sleep(0.12)
            for key in (0xFF1B, 0xFF0D, ord("r"), 0x20):
                tap(x, window, key)
            assert proc.wait(timeout=44) == 0, "Replay did not finish after native action keys"
        return log.read_text()


def guarded_timer(binary, env, work):
    # The timing mode has no user-facing performance assertion. Check its
    # action guards and its report's resized flag, without saving figures.
    with connection(env) as x:
        assert not x.children(), "Expected an empty display"
        with app(binary, env, work, "timer", "--benchmark") as (proc, log):
            window = find_window(x, proc)
            x.focus(window)
            tap(x, window, 0xFF1B)  # Would close the ordinary window.
            tap(x, window, ord("r"))
            x.focus(x.root)
            time.sleep(0.15)
            x.focus(window)
            time.sleep(5.2)  # Resize after the sampler establishes its measured baseline.
            resize(x, window, (720, 400))
            time.sleep(0.40)
            resize(x, window, (1080, 600))
            assert proc.wait(timeout=40) == 0
        return log.read_text()
