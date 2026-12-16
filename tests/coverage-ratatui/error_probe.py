"""Fault-path checks against only fresh capture directories and private PTYs."""
import errno
import fcntl
import os
from pathlib import Path
import pty
import select
import shutil
import struct
import subprocess
import termios
import time


def terminal_probe(args, env, work):
    master, slave = pty.openpty()
    log = bytearray()
    negotiated = False
    try:
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        before = termios.tcgetattr(slave)
        with subprocess.Popen(args, env=dict(env, TERM="xterm-256color"), cwd=work,
                              stdin=slave, stdout=slave, stderr=slave,
                              start_new_session=True) as child:
            try:
                deadline = time.monotonic() + 9
                while time.monotonic() < deadline:
                    if not select.select([master], [], [], 0.05)[0]:
                        if child.poll() is not None:
                            break
                        continue
                    try:
                        data = os.read(master, 65536)
                    except OSError as exc:
                        if exc.errno == errno.EIO and child.poll() is not None:
                            break
                        raise
                    if not data:
                        break
                    log.extend(data)
                    if not negotiated and b"\x1b[?u\x1b[c" in log:
                        os.write(master, b"\x1b[?1u\x1b[?1;2c")
                        negotiated = True
                code = child.wait(timeout=2)
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=3)
        assert negotiated, bytes(log)[-1000:]
        assert termios.tcgetattr(slave) == before, "private PTY settings were not restored"
        assert b"\x1b[?1049h" in log and b"\x1b[?1049l" in log, bytes(log)[-1000:]
        assert b"\x1b[?25h" in log, "private PTY cursor was not restored"
        return code, bytes(log)
    finally:
        os.close(master)
        os.close(slave)


def verify_errors(unit, live, env, work):
    preload = work / "ratatui-write-fault.so"
    cc = shutil.which("cc")
    if not cc:
        raise SystemExit("cc is required for the Ratatui terminal write fixture")
    subprocess.run([cc, "-shared", "-fPIC", Path(__file__).with_name("terminal_write_failure.c"),
                    "-o", preload, "-ldl"], check=True, cwd=work, timeout=20)

    code, log = terminal_probe(
        [unit, "--ignored", "--exact", "cleanup_panic_test::restores_after_panic_with_active_terminal",
         "--nocapture"], env, work,
    )
    assert code == 0 and b"private Ratatui panic after screen switch" in log, log[-1000:]
    print("Ratatui panic restored the private terminal and cursor.")

    code, log = terminal_probe([live], dict(env, LD_PRELOAD=str(preload)), work)
    assert code == 1 and b"Ratatui fixture rejected keyboard-mode output" in log, log[-1000:]
    assert b"Input/output error" in log, log[-1000:]
    print("Ratatui propagated keyboard-mode output failure and restored its private terminal.")

    captures = work / "capture-fault"
    fault_file = captures / "tick-0120.json"
    failed = subprocess.run(
        [live, "--scripted-test", "--scripted-cells", captures], cwd=work,
        env=dict(env, LD_PRELOAD=str(preload), PONG_RATATUI_TEST_FAIL_CAPTURE=str(fault_file)),
        timeout=12, text=True, capture_output=True,
    )
    assert failed.returncode == 1 and "Ratatui fixture rejected cell file output" in failed.stderr, failed.stderr
    assert "Input/output error" in failed.stderr, failed.stderr
    assert fault_file.is_file() and fault_file.stat().st_size == 0
    assert not fault_file.with_suffix(".txt").exists()
    print("Ratatui propagated a scripted cell write failure without a companion frame.")
