"""Exercise the pinned package in a fresh Terminal.app on an isolated GitHub macOS VM."""
import argparse
import contextlib
import os
from pathlib import Path
import re
import runpy
import select
import subprocess
import sys
import tempfile
import termios
import time
import traceback
import tty

test = runpy.run_path(str(Path(__file__).with_name("pty_test.py")))
require = test["require"]


def cursor_report():
    deadline = time.monotonic() + 4
    response = bytearray()
    while len(response) < 80 and time.monotonic() < deadline:
        if select.select([0], [], [], .1)[0]:
            response.extend(os.read(0, 64))
            found = re.search(rb"\x1b\[\d+;\d+R", response)
            if found:
                return found.group().decode("ascii")
    raise RuntimeError("No cursor position reply from Terminal.app")


class ApplePane(test["Pane"]):
    """Use Terminal.app for terminal replies, and mirror frames for the assertions."""
    def feed(self, chunk):
        view = memoryview(chunk)
        while view:
            view = view[os.write(1, view):]
        super().feed(chunk)

    def send(self, keys):
        if re.fullmatch(r"\x1b\[\d+;\d+R", keys):
            keys = cursor_report()
        super().send(keys)


def clipboard(pane):
    pane.contains("FORKROCK", "alpha.txt", "disk-change")
    sample = "ForkRock проверка"
    pane.send(f':project copy "{sample}"\r')
    pane.contains("Review action", "project copy")
    pane.send("Y")
    pane.contains("Completed clipboard")
    result = subprocess.check_output(["/usr/bin/pbpaste"], timeout=5)
    require(result == sample.encode(), "Clipboard mismatch")
    print("OK pbcopy and pbpaste in disposable macOS session")
    # Completed commands open a result page. Return to Changes before the
    # shared mouse and keyboard tests inspect the list of working files.
    pane.send("1")
    pane.contains("alpha.txt", "disk-change")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive")
    parser.add_argument("--run", required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    require(sys.platform == "darwin" and os.getenv("FORKROCK_EPHEMERAL_MAC") == "1",
            "This test changes the system clipboard. Only run inside a disposable macOS VM.")
    with args.report.open("x", encoding="utf-8", buffering=1) as log, contextlib.redirect_stdout(log):
        try:
            require(os.getenv("TERM_PROGRAM") == "Apple_Terminal" and os.isatty(0) and os.isatty(1),
                    "A real Terminal.app window is required")
            saved = termios.tcgetattr(0)
            try:
                tty.setraw(0)
                os.write(1, b"\x1b[6n")
                cursor_report()
                print("OK Terminal.app TTY and cursor report", os.get_terminal_size(0))
                with tempfile.TemporaryDirectory(prefix="fr-terminal-") as home:
                    test["smoke"](args, Path(home), ApplePane, clipboard)
            finally:
                termios.tcsetattr(0, termios.TCSANOW, saved)
            require(termios.tcgetattr(0) == saved, "Outer terminal settings changed")
            print("PASS Terminal.app")
        except Exception:
            traceback.print_exc(file=log)
            print("FAIL Terminal.app")
            raise


if __name__ == "__main__":
    main()
