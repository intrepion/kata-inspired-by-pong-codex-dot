"""Send inputs to only the SDL3 test window on a fresh private X server."""
from contextlib import contextmanager
import ctypes as C
import os
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "coverage-softbuffer"))
from private_x11 import X, display, until


@contextmanager
def io(env):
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
        yield x
    finally:
        x.x.XCloseDisplay(x.handle)


def run_mode(binary, env, work, label, prefix, args):
    path = work / f"{label}.log"
    with io(env) as x, path.open("wb") as log:
        assert not x.children(), "Test display must not contain unrelated windows"
        child = subprocess.Popen([binary, *args], env=env, cwd=work, stdout=log, stderr=subprocess.STDOUT)
        try:
            def window_ready():
                if child.poll() is not None:
                    raise AssertionError(f"SDL3 {label} exited before displaying the test window")
                owned = [w for w in x.children() if x.title(w).startswith(prefix)]
                assert len(owned) <= 1
                return owned[0] if owned else None

            window = until(window_ready)
            x.focus(window)
            for sym in [0x20, ord("r")]:
                focused, revert = C.c_ulong(), C.c_int()
                assert x.x.XGetInputFocus(x.handle, C.byref(focused), C.byref(revert))
                assert focused.value == window and x.title(window).startswith(prefix)
                keycode = x.x.XKeysymToKeycode(x.handle, sym)
                assert keycode and x.fake_key(x.handle, keycode, 1, 0)
                assert x.fake_key(x.handle, keycode, 0, 0)
                x.x.XSync(x.handle, 0)
                time.sleep(0.07)
            x.focus(x.root)
            time.sleep(0.09)
            x.focus(window)
            assert child.wait(timeout=24) == 0
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=4)
    return path.read_text()


def scripted_and_timed(binary, env, work):
    with display(work) as (xenv, _server):
        xenv.update(SDL_VIDEODRIVER="x11", SDL_RENDER_DRIVER="software",
                    LLVM_PROFILE_FILE=env["LLVM_PROFILE_FILE"])
        replay = run_mode(binary, xenv, work, "replay-input", "Pong SDL3 SCRIPTED", ["--scripted-test"])
        timing = run_mode(binary, xenv, work, "timing-input", "Pong SDL3 BENCHMARK", ["--benchmark"])
    return replay, timing
