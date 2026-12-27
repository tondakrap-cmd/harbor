#!/usr/bin/env python3
"""Run the real TUI in a PTY and check terminal cleanup, signals and resize."""
import argparse
import fcntl
import os
import pathlib
import pty
import select
import signal
import struct
import subprocess
import tempfile
import termios
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
BINARY = pathlib.Path(os.environ.get("HARBOR_TUI_BINARY", ROOT / "target/debug/harbor-tui"))

def start_pty(command, slave, config):
    # Crossterm queries /dev/tty before stdout. Detach from the launcher's
    # controlling terminal so it measures the test PTY even inside tmux.
    return subprocess.Popen(
        command or [str(BINARY), "--demo", "--colors=16"],
        stdin=slave, stdout=slave, stderr=slave, start_new_session=True,
        env=dict(os.environ, TERM="xterm-256color", XDG_CONFIG_HOME=config),
    )

def run_case(ending, command=None, upgrade_settings=None):
    master, slave = pty.openpty()
    original = termios.tcgetattr(slave)
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
    with tempfile.TemporaryDirectory(prefix="harbor-pty-") as config:
        if upgrade_settings:
            # Load a private copy without --demo, never connect to either profile.
            settings = pathlib.Path(config) / "harbor/settings.json"
            settings.parent.mkdir()
            settings.write_bytes(upgrade_settings.read_bytes())
            command = [str(BINARY), "--colors=16"]
        process = start_pty(command, slave, config)
        output = bytearray()
        def collect(seconds):
            until = time.monotonic() + seconds
            while time.monotonic() < until:
                if select.select([master], [], [], 0.05)[0]:
                    output.extend(os.read(master, 65536))
        try:
            # SSH and tmux startup can take longer than a local exec.
            deadline = time.monotonic() + 5
            while b"HARBOR" not in output.upper() and process.poll() is None and time.monotonic() < deadline:
                collect(0.1)
            if upgrade_settings:
                collect(0.2)
                assert b"UpgradeDB" in output and b"LegacyDB" in output, "saved profiles not rendered"
                print("PASS PTY loaded current and legacy profiles")
            # F3 profiles, F10 menu, resize, Esc, F1 help, Esc.
            os.write(master, b"\x1bOR\x1b[21~")
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 35, 120, 0, 0))
            process.send_signal(signal.SIGWINCH)
            collect(0.15)
            os.write(master, b"\x1b")
            collect(0.1)
            os.write(master, b"\x1bOP")
            collect(0.15)
            if ending == "keyboard":
                os.write(master, b"\x03")
            else:
                process.send_signal(ending)
            process.wait(timeout=5)
            collect(0.1)
            assert process.returncode == 0, (ending, process.returncode, bytes(output[-2000:]))
            assert b"HARBOR" in output.upper(), "application screen was not rendered"
            assert termios.tcgetattr(slave) == original, f"termios not restored: {ending}"
            assert b"\x1b[?1049h" in output and b"\x1b[?1049l" in output, "alternate screen cleanup missing"
            assert b"\x1b[?25h" in output, "cursor not restored"
            print(f"PASS PTY resize and cleanup: {ending}")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            os.close(master)
            os.close(slave)

def menu_keys_case():
    """Real terminal bytes: F9 and Alt+M (ESC m) open the menu; Ctrl+M arrives as CR = Enter."""
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
    # The footer also says "Akce"; only the open command palette has this prompt.
    title = "pište pro hledání".encode()
    with tempfile.TemporaryDirectory(prefix="harbor-pty-") as config:
        process = start_pty(None, slave, config)
        output = bytearray()
        def collect(seconds):
            until = time.monotonic() + seconds
            while time.monotonic() < until:
                if select.select([master], [], [], 0.05)[0]:
                    output.extend(os.read(master, 65536))
        def after(keys):
            output.clear()
            os.write(master, keys)
            collect(0.4)
            return bytes(output)
        def resize(columns, rows, expected):
            output.clear()
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))
            process.send_signal(signal.SIGWINCH)
            deadline = time.monotonic() + 4
            while expected not in output and process.poll() is None and time.monotonic() < deadline:
                collect(0.1)
            assert expected in output, f"missing {expected!r} after resize to {columns} × {rows}"
            collect(0.1)
            return bytes(output)
        try:
            collect(0.5)
            assert title not in after(b"\r"), "CR (Ctrl+M) must not open the menu"
            assert title in after(b"\x1b[20~"), "F9 did not open the menu"
            after(b"\x1b")
            collect(0.2)
            assert title in after(b"\x1bm"), "Alt+M did not open the menu"
            after(b"\x1b")
            warning = "56 × 16".encode()
            resize(55, 16, warning)
            after(b"\x1b[20~")
            restored = resize(56, 16, b"HARBOR")
            assert title not in restored, "F9 accepted while undersized"
            resize(56, 15, warning)
            os.write(master, b"\x03")
            process.wait(timeout=5)
            assert process.returncode == 0
            print("PASS PTY menu keys F9 / Alt+M and undersized terminal guard")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            os.close(master)
            os.close(slave)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upgrade-settings", type=pathlib.Path)
    args = parser.parse_args()
    if args.upgrade_settings:
        run_case("keyboard", upgrade_settings=args.upgrade_settings)
    menu_keys_case()
    for ending in ["keyboard", signal.SIGINT, signal.SIGTERM, signal.SIGHUP]:
        run_case(ending)
    result = subprocess.run([str(BINARY)], input=b"", stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    assert result.returncode != 0 and b"PTY" in result.stderr
    print("PASS non-TTY rejection")
