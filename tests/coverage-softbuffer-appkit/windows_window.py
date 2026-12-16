"""Resize and close only the exact Softbuffer window on disposable Windows CI."""
import ctypes as C
from ctypes import wintypes as W
import subprocess
import time

WM_CLOSE = 0x0010
WM_PAINT = 0x000F
SWP_NOZORDER = 0x0004
SWP_NOMOVE = 0x0002
SWP_NOACTIVATE = 0x0010


def until(action, label):
    deadline = time.monotonic() + 6
    while time.monotonic() < deadline:
        value = action()
        if value:
            return value
        time.sleep(0.035)
    raise AssertionError(f"Did not observe {label} on the test window")


def verify_window(binary, env, cwd):
    user = C.WinDLL("user32", use_last_error=True)
    enum_proc = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    signatures = {
        "EnumWindows": ([enum_proc, W.LPARAM], W.BOOL),
        "GetWindowTextW": ([W.HWND, W.LPWSTR, C.c_int], C.c_int),
        "GetWindowThreadProcessId": ([W.HWND, C.POINTER(W.DWORD)], W.DWORD),
        "GetClientRect": ([W.HWND, C.POINTER(W.RECT)], W.BOOL),
        "SetWindowPos": ([W.HWND, W.HWND, C.c_int, C.c_int, C.c_int, C.c_int, W.UINT], W.BOOL),
        "PostMessageW": ([W.HWND, W.UINT, W.WPARAM, W.LPARAM], W.BOOL),
    }
    for name, (args, result) in signatures.items():
        fn = getattr(user, name)
        fn.argtypes, fn.restype = args, result

    def owned(hwnd):
        pid = W.DWORD()
        user.GetWindowThreadProcessId(hwnd, C.byref(pid))
        return pid.value == app.pid and app.poll() is None

    def find():
        matches = []
        @enum_proc
        def collect(hwnd, _):
            title = C.create_unicode_buffer(256)
            if owned(hwnd) and user.GetWindowTextW(hwnd, title, len(title)):
                if title.value.startswith("Pong softbuffer"):
                    matches.append(hwnd)
            return True
        if not user.EnumWindows(collect, 0):
            raise C.WinError(C.get_last_error())
        assert len(matches) <= 1, "Expected exactly one owned Softbuffer window"
        return matches[0] if matches else None

    def dimensions(hwnd):
        assert owned(hwnd)
        rect = W.RECT()
        if not user.GetClientRect(hwnd, C.byref(rect)):
            raise C.WinError(C.get_last_error())
        return rect.right - rect.left, rect.bottom - rect.top

    def resize(hwnd, width, height):
        assert owned(hwnd)
        if not user.SetWindowPos(hwnd, None, 0, 0, width, height,
                                 SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE):
            raise C.WinError(C.get_last_error())

    def post(hwnd, message):
        assert owned(hwnd)
        if not user.PostMessageW(hwnd, message, 0, 0):
            raise C.WinError(C.get_last_error())

    with subprocess.Popen([binary], env=env, cwd=cwd) as app:
        try:
            window = until(find, "the launched Softbuffer process window")
            initial = dimensions(window)
            resize(window, 1, 1)
            tiny = until(lambda: (size if (size := dimensions(window)) != initial else None),
                         "the smaller client rectangle")
            post(window, WM_PAINT)
            time.sleep(0.15)
            if 0 in tiny:
                print(f"Windows Softbuffer requested a redraw for a zero-size client rectangle: {tiny}")
            else:
                print(f"Windows kept the test client drawable at {tiny}; zero-size not exercised.")
            resize(window, 740, 470)
            until(lambda: all(n > 100 for n in dimensions(window)), "a restored client rectangle")
            post(window, WM_PAINT)
            time.sleep(0.15)
            post(window, WM_CLOSE)
            assert app.wait(timeout=6) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=6)
    print("Windows Softbuffer verified native resize, restore and window-manager close.")
