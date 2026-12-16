"""Blue Engine behavior checks on an authenticated Xvfb created only for this test."""
from contextlib import contextmanager
import ctypes as C
import os
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "coverage-softbuffer"))
from private_x11 import X, until

TITLE = "Pong Blue Engine"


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
            raise AssertionError("Blue Engine exited before its test window was ready")
        windows = [w for w in x.children() if x.title(w).startswith(TITLE)]
        assert len(windows) <= 1
        return windows[0] if windows else None

    window = until(find)
    try:
        until(lambda: paddle_position(x, window))
    except AssertionError:
        raise AssertionError("Blue Engine paddle was not found in the private drawable") from None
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


def action_until(x, window, symbol, observed, failure):
    symbols = symbol if isinstance(symbol, tuple) else (symbol,)
    for attempt in range(4):
        if attempt and observed():
            return
        with held(x, window, symbols[attempt % len(symbols)]):
            try:
                until(observed, seconds=1.5)
                return
            except AssertionError:
                pass
        time.sleep(0.22)
    assert observed(), failure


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
    scale = width / max(930, 530 * (width / height))
    ox, oy = (width - 900 * scale) / 2, (height - 500 * scale) / 2
    rows = min(int(500 * scale), height - int(oy))
    center = int(ox + 38 * scale)
    left, right = max(0, center - 40), min(width // 4, center + 44)
    if right <= left:
        return None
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
        image = lib.XGetImage(x.handle, window, left, max(0, int(oy)),
                              right - left, rows, W(-1), 2)
        lib.XSync(x.handle, 0)
    finally:
        lib.XSetErrorHandler(previous)
    if any(failure != (8, 73) for failure in failures):
        raise AssertionError(f"Unexpected X11 error sampling the test drawable: {failures}")
    if not image:
        return None
    try:
        # Readback may expose linear UNORM or converted sRGB channel values.
        def is_paddle(pixel):
            red, green, blue = (pixel >> 16) & 255, (pixel >> 8) & 255, pixel & 255
            return green >= 252 and (
                (214 <= red <= 221 and 170 <= blue <= 178)
                or (233 <= red <= 241 and 211 <= blue <= 220)
            )
        strongest = []
        for x in range(1, right - left, 3):
            pixels = [lib.XGetPixel(image, x, y) & 0xFFFFFF for y in range(rows)]
            matches = [y for y, pixel in enumerate(pixels) if is_paddle(pixel)]
            if len(matches) > len(strongest):
                strongest = matches
        return (sum(strongest) / len(strongest)) / scale if len(strongest) >= int(20 * scale) else None
    finally:
        lib.XDestroyImage(image)


def resize(x, window, extent):
    x.x.XResizeWindow(x.handle, window, *extent)
    x.x.XSync(x.handle, 0)
    until(lambda: x.extent(window), lambda result: result == extent)


def start_match(x, window, target="Playing"):
    # Bound retries to verified focus and a still-Ready game. X11 can deliver a
    # press between redraws; use either native Return alias, not a state write.
    x.focus(window)
    time.sleep(0.50)
    for symbol in (0xFF0D, 0xFF8D, 0xFF0D, 0xFF8D):
        if f" | {target} | " in x.title(window):
            return
        assert " | Ready | " in x.title(window), x.title(window)
        with held(x, window, symbol):
            try:
                until(lambda: x.title(window), lambda title: f" | {target} | " in title, seconds=1)
                return
            except AssertionError:
                pass
        time.sleep(0.22)
    assert f" | {target} | " in x.title(window), x.title(window)


def check_winning_frame(binary, env, work):
    with connection(env) as x:
        assert not x.children(), "Expected a fresh display before launching the winning fixture"
        env = dict(env, PONG_BLUE_TEST_WINNER="1")
        with app(binary, env, work, "winning") as (proc, _):
            window = find_window(x, proc)
            until(lambda: x.title(window), lambda title: " | Ready | " in title)
            start_match(x, window, target="YOU WIN")
            assert "YOU 7 : 0 CPU" in x.title(window)
            # Wait for the next actual render after the title changed.
            assert until(lambda: paddle_position(x, window))
            close_window(x, window)
            assert proc.wait(timeout=8) == 0
    print("Blue Engine private X11: final rally rendered the winning state.")

def check_live_window(binary, env, work):
    with connection(env) as x:
        assert not x.children(), "Expected a fresh display before launching Blue Engine"
        with app(binary, env, work, "live") as (proc, _):
            window = find_window(x, proc)
            until(lambda: x.title(window), lambda title: " | Ready | " in title)
            initial = until(lambda: paddle_position(x, window))
            start_match(x, window)
            with held(x, window, ord("w")):
                try:
                    until(lambda: paddle_position(x, window), lambda y: y is not None and y < initial - 20)
                except AssertionError:
                    raise AssertionError(f"Up did not move the paddle: {initial=}; observed={paddle_position(x, window)}") from None
            # Software frames may be delayed. Require eight stable rendered
            # observations away from a wall, so clamping cannot fake release.
            samples = []
            def stopped_after_release():
                position = paddle_position(x, window)
                if position is None:
                    return None
                samples.append(position)
                if len(samples) >= 8 and min(samples[-8:]) > 60 and max(samples[-8:]) - min(samples[-8:]) < 2:
                    return position
                return None
            stopped = until(stopped_after_release, seconds=3)
            x.focus(x.root)
            # Observe an actual application frame with focus lost, even on a
            # slow hosted renderer. Refocusing after a fixed sleep can queue
            # both OS events before the app gets a chance to pause.
            until(lambda: x.title(window), lambda title: " | Paused | " in title, seconds=12)
            x.focus(window)
            with held(x, window, ord("s")):
                time.sleep(0.25)
                assert abs(until(lambda: paddle_position(x, window)) - stopped) < 2
                assert " | Paused | " in x.title(window)
            print("Blue Engine private X11: start, movement/release and pause on focus loss observed.", flush=True)
            for _ in range(5):
                if " | Playing | " in x.title(window):
                    break
                assert " | Paused | " in x.title(window)
                with held(x, window, 0x20):
                    try:
                        until(lambda: x.title(window), lambda title: " | Playing | " in title, seconds=1)
                    except AssertionError:
                        pass
                time.sleep(0.22)
            assert " | Playing | " in x.title(window), f"Space did not resume: {x.title(window)}"
            print("Blue Engine private X11: Space resumed after focus loss.", flush=True)
            # Confirm the resumed app still has its old paddle position before
            # submitting a new key. The prior pause test may have symmetrically
            # queued key release and the state change in one slow render batch.
            time.sleep(0.50)
            before_move = until(lambda: paddle_position(x, window))
            assert abs(before_move - stopped) < 3, "Paddle drifted before fresh movement"
            action_until(x, window, (ord("s"), 0xFF54),
                         lambda: (y := paddle_position(x, window)) is not None and y > before_move + 20,
                         "Neither fresh Down nor S moved the paddle after resume")
            action_until(x, window, ord("r"),
                         lambda: (y := paddle_position(x, window)) is not None and abs(y - initial) < 3,
                         "restart did not recenter the paddle")
            for size in [(720, 400), (1080, 600)]:
                resize(x, window, size)
                until(lambda: paddle_position(x, window), lambda y: y is not None and abs(y - initial) < 5)
            action_until(x, window, 0xFF1B, lambda: " | Paused | " in x.title(window),
                         "Escape did not pause the game")
            close_window(x, window)
            assert proc.wait(timeout=8) == 0
    print("Blue Engine private X11: movement/release, focus pause/resume, restart, resize, Escape pause and window close passed.")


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
