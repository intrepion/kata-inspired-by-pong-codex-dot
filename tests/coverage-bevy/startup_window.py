"""Open and close only the new standalone game on the authenticated private X server."""
import ctypes as C
import os
import subprocess

from private_x11 import X, until


def check_normal_startup(binary, env, work):
    old = os.environ.get("XAUTHORITY")
    os.environ["XAUTHORITY"] = env["XAUTHORITY"]
    try:
        x = X(env["DISPLAY"])
    finally:
        if old is None:
            os.environ.pop("XAUTHORITY", None)
        else:
            os.environ["XAUTHORITY"] = old
    started = work / "ordinary-startup.log"
    try:
        assert not x.children(), "Expected an empty private X server"
        with started.open("wb") as stream:
            proc = subprocess.Popen([binary], env=env, stdout=stream, stderr=subprocess.STDOUT)
            try:
                def find():
                    assert proc.poll() is None, "Bevy exited before ordinary startup"
                    windows = [w for w in x.children() if x.title(w) == "Rallylight - Bevy / shared Rust core"]
                    assert len(windows) <= 1
                    return windows[0] if windows else None
                window = until(find, seconds=20)
                log = started.read_text()
                assert "backend: Vulkan" in log
                assert "Creating new window Rallylight - Bevy" in log
                close_exact_window(x, window)
                assert proc.wait(timeout=15) == 0
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait(timeout=5)
    finally:
        x.x.XCloseDisplay(x.handle)
    print("Bevy ordinary startup used Vulkan and closed the private app window cleanly.")


def close_exact_window(x, window):
    P, U, I, L = C.c_void_p, C.c_ulong, C.c_int, C.c_long

    class Message(C.Structure):
        _fields_ = [("type", I), ("serial", U), ("send_event", I), ("display", P),
                    ("window", U), ("message_type", U), ("format", I), ("data", L * 5)]

    class Event(C.Union):
        _fields_ = [("message", Message), ("padding", L * 24)]

    assert x.title(window) == "Rallylight - Bevy / shared Rust core"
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
