"""Unix PTY regression test, Python 3.11+. No SSH, tmux or user configuration."""
import argparse
import codecs
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import runpy
import select
import shutil
import struct
import subprocess
import sys
import tempfile
import termios
import time

# Use the same digest, target and metadata checks as the tmux scenario under -I.
common = runpy.run_path(str(Path(__file__).with_name("terminal_test.py")))
install, require = common["install"], common["require"]


class Pane:
    """Track only cursor addressing and clears used in our single-cell test data."""
    sequence = re.compile(r"\x1b\[([?0-9;]*)([a-zA-Z])")

    def __init__(self, master):
        self.fd = master
        self.decoder = codecs.getincrementaldecoder("utf-8")()
        self.pending = ""
        self.modes = {}
        self.screen_exits = 0
        self.resize(132, 35)

    def resize(self, cols, rows):
        self.cols, self.rows = cols, rows
        self.row, self.col = 0, 0
        self.grid = [[" "] * cols for _ in range(rows)]
        termios.tcsetwinsize(self.fd, (rows, cols))

    def feed(self, chunk):
        data = self.pending + self.decoder.decode(chunk)
        self.pending = ""
        i = 0
        while i < len(data):
            if data[i] == "\x1b":
                match = self.sequence.match(data, i)
                if not match:
                    self.pending = data[i:]
                    return
                parameter, action = match.groups()
                if action == "n" and parameter == "6":
                    self.send(f"\x1b[{self.row + 1};{self.col + 1}R")
                elif action in ("H", "f"):
                    row, col = (parameter or "1;1").split(";")
                    self.row, self.col = int(row) - 1, int(col) - 1
                elif action == "J" and parameter == "2":
                    self.grid = [[" "] * self.cols for _ in range(self.rows)]
                elif parameter.startswith("?") and action in ("h", "l"):
                    self.modes[parameter[1:]] = action == "h"
                    if parameter == "?1049" and action == "l":
                        self.screen_exits += 1
                i = match.end()
            else:
                if self.row < self.rows and self.col < self.cols:
                    self.grid[self.row][self.col] = data[i]
                self.col += 1
                i += 1

    def send(self, keys):
        data = keys.encode()
        require(os.write(self.fd, data) == len(data), "Partial PTY input")

    def wait(self, label, check):
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            eof = False
            if select.select([self.fd], [], [], 0.06)[0]:
                # After the controlling process exits the master can stay
                # readable at EOF on Darwin, or report EIO on Linux.
                try:
                    chunk = os.read(self.fd, 65536)
                except OSError as exc:
                    if exc.errno != errno.EIO:
                        raise
                    chunk = b""
                if chunk:
                    self.feed(chunk)
                    continue
                eof = True
            rows = ["".join(row) for row in self.grid]
            if check(rows):
                print("OK", label)
                return
            if eof:
                break
        raise RuntimeError(f"{label}: modes={self.modes}, rows={[''.join(row).strip() for row in self.grid]!r}")

    def contains(self, *words, absent=None):
        def check(rows):
            text = "\n".join(rows)
            return all(word in text for word in words) and (absent is None or absent not in text)

        self.wait(" / ".join(words), check)

    def split(self, percent):
        col = self.cols * percent // 100
        self.wait(f"divider {percent}% at column {col + 1}", lambda rows: rows[3][col - 1:col + 1] == "┐┌")

    def locate(self, label, y=None):
        rows = [(i, "".join(row)) for i, row in enumerate(self.grid, 1) if y is None or i == y]
        require(sum(row.count(label) for _, row in rows) == 1, f"Expected a single {label!r}")
        return next((row.index(label) + 1, i) for i, row in rows if label in row)

    def click(self, label, y=None, *, double=False):
        x, y = self.locate(label, y)
        self.send(f"\x1b[<0;{x};{y}M\x1b[<0;{x};{y}m" * (2 if double else 1))

    def quit(self):
        self.send("q")
        self.wait("terminal controls restored", lambda rows: self.modes.get("25") and
                  all(self.modes.get(flag) is False for flag in ("1049", "1006", "1004", "2004")))


def bisect_navigation(pane):
    """Keep regression search accessible without making it a primary tab."""
    pane.contains("alpha.txt", "disk-change", "Actions")
    tabs = "".join(pane.grid[2])
    require(all(label in tabs for label in ("1 Changes", "2 History", "3 Branches", "4 Worktrees"))
            and "Bisect" not in tabs and "5 Stashes" in tabs, f"Unexpected tab strip: {tabs}")
    item = "Find a regression · Bisect"
    screen = ("Bisect", "good", "bad", "skip", "cleanup", "Back")
    pane.click("Actions", 3)
    pane.contains("Type to filter", item)
    _, y = pane.locate(item)
    require("5" not in pane.grid[y - 1], "Obsolete Bisect shortcut in Actions")
    pane.click(item)
    pane.contains(*screen)
    pane.click("Back", 3)
    pane.contains("For commit", "alpha.txt", "disk-change")

    for shortcut in (";", "\x1b[21~"):  # ; or F10
        pane.send(shortcut)
        pane.contains("Type to filter", item)
        pane.send("\x1b")
        pane.wait("close Actions", lambda rows: "Type to filter" not in "\n".join(rows))
    pane.send("5")
    pane.contains("New stash", "Apply, Pop")
    pane.send("\x0f")  # Ctrl+O
    pane.contains("For commit", "alpha.txt", "disk-change")


def exercise(pane, state):
    def width(expected):
        profiles = [p for p in state.glob("*.json") if len(p.stem) == 64]
        require(len(profiles) == 1, "Missing or ambiguous project profile")
        require(json.loads(profiles[0].read_text())["widths"]["Changes"] == expected,
                f"Expected saved Changes width {expected}%")

    def mouse(button, x, y, release=False):
        pane.send(f"\x1b[<{button};{x};{y}" + ("m" if release else "M"))

    pane.contains("FORKROCK", "alpha.txt", "disk-change")
    require(all(pane.modes.get(mode) for mode in ("1049", "1006", "1004", "2004")),
            "Missing alternate screen, SGR mouse, focus or paste mode")
    pane.split(38)
    for label, marker in (("Ctrl+P palette", "Search commands"), ("F9 menu", "Clone repository"),
                          ("F2 repos", "Open local repository"), ("F3 switch", "Search branches"),
                          ("F5 fetch", "Add remote…")):
        pane.click(label, pane.rows)
        pane.contains(marker)
        pane.click("Esc", next(n for n, line in enumerate(pane.grid, 1)
                               if n < pane.rows - 1 and "Esc" in "".join(line)))
        pane.wait("closed " + label, lambda rows: marker not in "\n".join(rows))
    pane.click("Repository", 1)
    pane.contains("New worktree", "Repository settings", "Fetch")
    pane.send("\x1b[C")
    pane.contains("Merge into current", "Discard all changes")
    pane.send("\x1b")
    pane.wait("close menu", lambda rows: "Type to filter" not in "\n".join(rows))
    pane.send("\x1b[20~")
    pane.contains("Clone repository", "Open repository")
    pane.send("\x1b")
    pane.wait("close File", lambda rows: "Type to filter" not in "\n".join(rows))
    pane.resize(40, 10)
    pane.contains("Menu ▾")
    pane.click("Menu ▾", 1)
    pane.contains("Repository", "View")
    pane.click("View")
    pane.contains("Repository list")
    pane.send("\x1b")
    pane.wait("close compact menu", lambda rows: "Type to filter" not in "\n".join(rows))
    pane.resize(132, 35)
    pane.split(38)
    for key, expected in ((">", 43), ("<", 38), ("<", 33), ("=", 38)):
        pane.send("\x17" + key)
        pane.split(expected)
        width(expected)

    # Drag to 50%. Releasing over another tab must not navigate.
    mouse(0, 51, 6)
    mouse(32, 67, 6)
    pane.split(50)
    mouse(0, 20, 3, release=True)
    pane.contains("alpha.txt", "disk-change")
    width(50)
    # Cancelling an unfinished drag must restore the last saved ratio.
    for action in ("focus loss", "escape", "resize"):
        mouse(0, 67, 6)
        mouse(32, 80, 6)
        pane.split(59)
        if action == "resize":
            pane.resize(120, 26)
        else:
            pane.send("\x1b[O" if action == "focus loss" else "\x1b")
        pane.split(50)
        mouse(0, 20, 3, release=True)
        if action == "resize":
            pane.resize(132, 35)
            pane.split(50)
        elif action == "focus loss":
            pane.send("\x1b[I")
        pane.contains("alpha.txt", "disk-change")
        width(50)
        print("OK drag cancelled on", action)

    # The two History borders resize independently. Grab either edge of the second one.
    pane.click("History", 3)
    pane.contains("Commits", "Changed files", "alpha.txt")

    def files_divider(col):
        pane.wait(f"History dividers at 50 and {col}", lambda rows:
                  rows[3][49] == "┐" and any("Changed files" in row and
                  row[col - 1:col + 1] == "┐┌" for row in rows))

    files_divider(76)
    mouse(0, 76, 10)
    mouse(32, 86, 10)
    files_divider(86)
    mouse(0, 86, 10, release=True)
    pane.click("Changes", 3)
    pane.split(50)
    pane.click("History", 3)
    files_divider(86)
    mouse(0, 87, 10)
    mouse(32, 82, 10)
    files_divider(81)
    pane.send("\x1b")
    files_divider(86)
    mouse(0, 82, 10, release=True)
    pane.send("\x17=")
    files_divider(76)

    # Real SGR mouse events on the tab strip and the Actions menu.
    for tab, label in (("Worktrees", "Checkouts"), ("Changes", "alpha.txt")):
        pane.click(tab, 3)
        pane.contains(label)
    pane.click("Branches", 3)
    pane.contains("Current", "develop", "New branch")
    pane.click("develop")
    pane.contains("Compare with current", "refs/heads/develop")
    pane.click("Compare with current")
    pane.contains("Only in main · 1", "Only in develop · 0", "Merge preview")
    pane.click("Only in main", 4)
    pane.contains("history-tip", "alpha.txt")
    pane.send("\x0f")
    pane.contains("Only in main · 1", "Only in develop · 0")
    pane.click("Changes", 3)
    bisect_navigation(pane)
    pane.split(50)
    pane.send(":mouse\r")
    pane.wait("mouse off", lambda rows: pane.modes.get("1006") is False)
    pane.send("\x17z")
    pane.wait("full list", lambda rows: "alpha.txt" in rows[4] and "┐┌" not in rows[3])
    pane.send("\x17z")
    pane.split(50)
    pane.send("\x17l\x17z")
    pane.wait("full diff", lambda rows: "disk-change" in "\n".join(rows) and "┐┌" not in rows[3])
    pane.send("\x17z\x17h")
    pane.split(50)
    pane.resize(86, 22)
    pane.wait("narrow list", lambda rows: "alpha.txt" in rows[4] and "┐┌" not in rows[3])
    pane.send("\x17l")
    pane.contains("disk-change")
    pane.send("\x17h")
    pane.wait("narrow list restored", lambda rows: "alpha.txt" in rows[4] and "disk-change" not in "\n".join(rows))
    pane.resize(132, 35)
    pane.split(50)
    # Pasted normal-mode keys are data. They cannot stage or exit.
    pane.send("\x1b[200~sq\x1b[201~")
    # A focus notification during digit disambiguation must not eat the key.
    pane.send("2\x1b[O\x1b[I")
    pane.contains("Commits", "history-tip")
    pane.send("1")
    pane.contains("alpha.txt", "disk-change")
    pane.send(":mouse\r")
    pane.wait("mouse on", lambda rows: pane.modes.get("1006") is True)
    pane.quit()


def smoke(args, home, pane_type=Pane, before_exercise=None):
    version = install(args, home)
    env = {
        "HOME": str(home), "PATH": f"{home}/bin:{os.environ['PATH']}",
        "FORKROCK_STATE_DIR": str(home / "state"), "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_ALLOW_PROTOCOL": "file",
        "GIT_TERMINAL_PROMPT": "0", "TERM": "xterm-256color",
        "LANG": "en_US.UTF-8" if sys.platform == "darwin" else "C.UTF-8",
    }
    repo = home / "repo"
    repo.mkdir()

    def run(*cmd):
        return subprocess.check_output(cmd, cwd=repo, env=env, timeout=15).strip()

    require(run("forkrock", "--version") == f"forkrock {version}".encode(), "Wrong package version")
    run("git", "init", "--template=", "-q", "-b", "main")
    run("git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
        "commit", "-qm", "root", "--allow-empty")
    run("git", "branch", "develop")
    tracked = repo / "alpha.txt"
    tracked.write_text("original\n")
    run("git", "add", "alpha.txt")
    run("git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
        "commit", "-qm", "history-tip")
    tracked.write_text("disk-change\n")

    def snapshot():
        return (run("git", "rev-parse", "HEAD"), (repo / ".git/index").read_bytes(), tracked.read_bytes())

    def original(pane):
        if before_exercise:
            before_exercise(pane)
        exercise(pane, home / "state")

    before = snapshot()
    session(repo, env, pane_type, original)
    other = home / "other-project"
    run("git", "init", "--template=", "-q", "-b", "main", str(other))
    (other / "other-file.txt").write_text("another project\n")

    def switch_projects(pane):
        pane.contains("Trust and open")
        pane.send("н")
        pane.contains("alpha.txt", "disk-change")
        for key in ("Y", "y", "Н", "н", "\r", None):
            pane.send(f":open {other}\r")
            pane.contains("Open and trust", "Enter/Y Open")
            pane.send("\x1b[200~Y\r\x1b[201~")
            pane.send("\x1b")
            pane.wait("cancel open", lambda rows: "disk-change" in "\n".join(rows)
                      and "Open and trust" not in "\n".join(rows))
            pane.send(f":open {other}\r")
            pane.contains("Open and trust", "Enter/Y Open")
            if key:
                pane.send(key)
            else:
                pane.click("Enter/Y Open")
            pane.contains("other-file.txt", "another project")
            if key is not None:
                # Exercise every confirmation method against an untrusted target.
                pane.send(":revoke-trust\r")
                pane.contains("Trust removed")
            pane.send(f":open {repo}\r")
            pane.contains("alpha.txt", "disk-change")

        # A registered, trusted checkout switches with a single click or Enter.
        pane.send("\x1bOQ")
        pane.contains("Repositories", "other-project")
        pane.click("other-project")
        pane.contains("other-file.txt", "another project")
        pane.send("\x1bOQ")
        pane.contains("Repositories", "Open local repository")
        pane.send("/repo\r")
        pane.contains("alpha.txt", "disk-change")

        # The path picker filters locally, completes a name and opens the result.
        pane.click("F2 repos", pane.rows)
        pane.contains("Repositories", "Open local repository")
        pane.click("Open local repository")
        pane.contains("F6 Find Git", "Filter folders or paste a path")
        pane.send("othprj")
        pane.contains("Folders · 1", "other-file.txt", "Enter Open")
        pane.send("\t")
        pane.wait("completed folder name", lambda rows: "other-project" in rows[2])
        pane.send("\r")
        pane.contains("other-file.txt", "another project")

        pane.send("\x1bOQ")
        pane.contains("Open local repository")
        pane.send("\t\r")
        pane.contains("F6 Find Git", "Preview")
        pane.click("F6 Find Git")
        pane.contains("Git repositories", "F6 Folders", "other-project")
        pane.send("\x1b")
        pane.contains("F6 Find Git", "Folders ·")
        pane.send("repo")
        pane.contains("Folders · 1", "alpha.txt", "Enter Open")
        pane.click(" git ")
        pane.contains("alpha.txt", "disk-change")
        pane.quit()

    session(repo, env, pane_type, switch_projects, trusted=False)

    def reopen(pane):
        pane.contains("alpha.txt", "disk-change")
        pane.quit()

    nested = repo / "subdirectory" / "deeper"
    nested.mkdir(parents=True)
    session(nested, env, pane_type, reopen, trusted=False)

    def outside(pane):
        pane.contains("ForkRock · Repositories", "Open local repository", "New project")
        pane.send("other-project\r")
        pane.contains("other-file.txt", "another project")
        pane.quit()

    session(home, env, pane_type, outside, trusted=False)
    spare = home / "spare checkout"
    run("git", "init", "--template=", "-q", "-b", "main", str(spare))
    (spare / "registered.txt").write_text("new checkout\n")

    def register_only(pane):
        pane.contains("alpha.txt", "disk-change")
        pane.send("\x1b[20~")
        pane.contains("Add local repository")
        pane.click("Add local repository")
        pane.contains("Add repository", "F6 Find Git")
        pane.send(f"\x1b[200~{spare}\x1b[201~")
        pane.contains("Enter Add", "registered.txt")
        pane.send("\r")
        pane.contains("Added ", "alpha.txt", "disk-change")
        pane.send("c")
        pane.contains("Commit message")
        pane.send("keep my draft")
        pane.contains("keep my draft")
        pane.send("\x1bOQ")
        pane.contains("Repositories", "spare checkout")
        pane.click("spare checkout")
        pane.contains("Open and trust", "Enter/Y Open")
        pane.send("\x1b")
        pane.wait("cancel untrusted project", lambda rows: "disk-change" in "\n".join(rows)
                  and "Open and trust" not in "\n".join(rows))
        pane.send("c")
        pane.contains("Commit message", "keep my draft")
        pane.send("\x1b")
        pane.contains("Draft saved")
        pane.quit()

    session(repo, env, pane_type, register_only, trusted=False)
    require(before == snapshot(), "HEAD, index or files changed")
    print("OK termios, exit status, HEAD, index and file")
    line_commit_smoke(home, env, pane_type)
    help_smoke(home, env, pane_type)
    code_scroll_smoke(home, env, pane_type)
    copy_path_smoke(home, env, pane_type)
    ignore_smoke(home, env, pane_type)
    graph_smoke(home, env, pane_type)
    cherry_pick_smoke(home, env, pane_type)
    commit_smoke(home, env, pane_type)
    commit_smoke(home, env, pane_type, mouse=True)
    resolve_smoke(home, env, pane_type)
    image_smoke(home, env)


def session(repo, env, pane_type, scenario, *, trusted=True, args=()):
    master, slave = pty.openpty()
    try:
        pane = pane_type(master)
        # Darwin revokes the slave when its session leader exits. Keep the
        # session alive until the exact termios comparison is complete.
        launch = """
import os, subprocess, sys, termios
os.login_tty(int(sys.argv[1]))
saved = termios.tcgetattr(0)
code = subprocess.call(["forkrock", *sys.argv[2:]])
if termios.tcgetattr(0) != saved:
    sys.exit(42)
sys.exit(0 if code == 0 else 1)
"""
        cmd = [sys.executable, "-I", "-c", launch, str(slave)]
        if trusted:
            cmd.append("--trust")
        cmd.extend(args)
        child = subprocess.Popen(cmd, pass_fds=(slave,), cwd=repo, env=env)
        try:
            scenario(pane)
            code = child.wait(timeout=5)
            require(code != 42, "TTY flags were not restored")
            require(code == 0, f"Nonzero exit from terminal session ({code})")
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
    finally:
        os.close(slave)
        os.close(master)


def image_smoke(home, env):
    """Capture graphics bytes in a private PTY with no kitten or chafa on PATH."""
    kitty = runpy.run_path(str(Path(__file__).with_name("kitty_test.py")))
    repo = home / "images"
    repo.mkdir()
    subprocess.check_call(["git", "init", "--template=", "-q", "-b", "main"],
                          cwd=repo, env=env, timeout=15)
    (repo / "test.png").write_bytes(kitty["fixture"]())
    tools = home / "bin"
    (tools / "git").symlink_to(shutil.which("git", path=env["PATH"]))

    class ImagePane(Pane):
        def __init__(self, master):
            super().__init__(master)
            self.output = bytearray()
            # Report a 10 by 20 pixel cell so Sixel can bound its raster.
            fcntl.ioctl(master, termios.TIOCSWINSZ,
                        struct.pack("HHHH", self.rows, self.cols, self.cols * 10, self.rows * 20))

        def feed(self, chunk):
            self.output.extend(chunk)
            if b"\x1b[6n" in chunk:
                self.send("\x1b[1;1R")

    def inspect(pane):
        pane.wait(f"opened {mode} viewer", lambda _: b"Press Enter" in pane.output)
        require(re.search(pattern, pane.output), f"Missing {mode} image data")
        if mode == "Pixels":
            require(not re.search(rb"\x1b(?:_G|\]1337;|P)", pane.output),
                    "Unexpected graphics in Apple Terminal")
        else:
            require("▀".encode() not in pane.output, f"{mode} fell back to blocks")
        pane.send("q")
        pane.wait(f"closed {mode} viewer", lambda _: b"\x1b[?1049l" in pane.output)

    for mode, settings, pattern in (
        ("Kitty", {"TERM": "xterm-kitty"}, rb"\x1b_G[^;]+;iVBORw0KGgo"),
        ("iTerm2", {"TERM_PROGRAM": "iTerm.app"}, rb"\x1b\]1337;File=[^:]+:iVBORw0KGgo"),
        ("Sixel", {"FORKROCK_IMAGE_PROTOCOL": "sixel"}, rb"\x1bP[0-9;]*q"),
        ("Pixels", {"TERM_PROGRAM": "Apple_Terminal"}, "▀".encode()),
    ):
        session(repo, dict(env, PATH=str(tools), **settings), ImagePane, inspect,
                args=("--yes", "image", "test.png"))

    def preview(pane):
        pane.wait("inline Kitty PNG", lambda _: re.search(rb"\x1b_G[^;]+;iVBORw0KGgo", pane.output))
        require("▀".encode() not in pane.output, "Inline preview used colour blocks")
        pane.send("q")
        pane.wait("cleared inline Kitty image", lambda _: b"\x1b_Ga=d,d=I," in pane.output
                  and b"\x1b[?1049l" in pane.output)

    session(repo, dict(env, PATH=str(tools), TERM_PROGRAM="ghostty"), ImagePane, preview)


def help_smoke(home, env, pane_type):
    repo = home / "guide"
    repo.mkdir()
    subprocess.check_call(["git", "init", "--template=", "-q", "-b", "main"],
                          cwd=repo, env=env, timeout=15)
    (repo / "return.txt").write_text("back to changes\n")

    def inspect(pane):
        pane.contains("return.txt")
        pane.send("?")
        pane.contains("Getting started", "MOVE AROUND", "Ctrl+O", "Files & diffs")
        pane.click("Files & diffs")
        pane.contains("READ A PATCH", "NUMBERING AND LAYOUT", "Copy the relative file path")
        pane.send("/cherry")
        pane.contains(":cherry-pick", "Cherry-pick")
        pane.send("\r")
        pane.contains("Esc Clear")
        pane.send("\x1b")
        pane.contains("READ A PATCH")
        pane.send("t")
        pane.contains("Help topics")
        pane.send("Browser links\r")
        pane.contains("OPEN A BROWSER LINK", ":link origin repo")
        pane.resize(40, 11)
        pane.contains("/ Find", "OPEN A BROWSER LINK")
        pane.send("\x1b[C")
        pane.contains("Git operations", "FILES AND HUNKS")
        pane.send("\x1b[<65;24;7M")
        pane.wait("scroll help", lambda rows: "FILES AND HUNKS" not in "\n".join(rows))
        pane.send("G")
        pane.contains("Compare file versions")
        pane.resize(132, 35)
        pane.contains("Search help", "Git operations")
        pane.send("\x1b")
        pane.contains("return.txt")
        pane.send(":project\r")
        pane.contains("OPEN A PROJECT")
        pane.send("/Shift+Y")
        pane.contains("Copy the relative file path")
        pane.send("\x0f")
        pane.contains("return.txt")
        pane.quit()

    session(repo, env, pane_type, inspect)
    print("OK help topics, search, wrapping and return")


def code_scroll_smoke(home, env, pane_type):
    repo = home / "scroll"
    repo.mkdir()

    def git(*args):
        subprocess.check_call(["git", *args], cwd=repo, env=env, timeout=15)

    git("init", "--template=", "-q", "-b", "main")
    path = repo / "lines.txt"
    path.write_text("".join(f"before_{n:03}\n" for n in range(1, 101)))
    git("add", path.name)
    git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "base")
    path.write_text("".join(f"after_{n:03}\n" for n in range(1, 101)))

    def inspect(pane):
        pane.contains("▐", "-before_001")
        pane.wait("focus-only gutter hidden", lambda rows: "1 -before_001" not in "".join(rows))
        pane.send("\t")
        pane.contains("1 -before_001")
        pane.send("L")
        pane.contains("Line numbers · Off")
        pane.wait("no gutter with focus", lambda rows: "1 -before_001" not in "".join(rows))
        pane.send("D")
        pane.contains("Before │ After", "- before_001", "+ after_001")
        pane.send("Д")  # Shift+L in a Russian layout
        pane.contains("Line numbers · Always", "1- before_001", "1+ after_001")
        pane.send("\t")
        pane.contains("x pick", "1+ after_001")
        # The right border is the scrollbar. The file list keeps focus.
        pane.send("\x1b[<0;132;5M\x1b[<32;132;32M\x1b[<0;132;32m")
        pane.contains("100- before_100", "100+ after_100", "x pick")
        pane.send("\x1b[<0;132;5M\x1b[<0;132;5m")
        pane.contains("1+ after_001")
        pane.send("\x1b[<65;120;12M")
        pane.wait("wheel scrolls code immediately", lambda rows:
                  "1+ after_001" in "".join(rows) and "diff --git" not in "".join(rows))
        pane.send("L")
        pane.contains("Line numbers · Focus only")
        pane.wait("split gutter hidden", lambda rows: "1+ after_001" not in "".join(rows))
        pane.send(":numbers always\r")
        pane.contains("Line numbers · Always", "1+ after_001")
        pane.quit()

    def reopen(pane):
        pane.contains("1 -before_001", "x pick")
        pane.quit()

    session(repo, env, pane_type, inspect)
    session(repo, env, pane_type, reopen)
    print("OK line number modes, persistence, split scrolling and focus")


def copy_path_smoke(home, env, pane_type):
    repo = home / "paths"
    repo.mkdir()
    # Capture WSL's UTF-16LE input without touching the desktop clipboard.
    clip = home / "clip.exe"
    clip.write_text('#!/bin/sh\ncat > "$HOME/path.bin"\n')
    clip.chmod(0o700)
    env = dict(env, WSL_DISTRO_NAME="test", PATH=f"{home}:{env['PATH']}",
               FORKROCK_STATE_DIR=str(home / "copy-state"))

    def git(*args):
        subprocess.check_call(["git", *args], cwd=repo, env=env, timeout=15)

    git("init", "--template=", "-q", "-b", "main")
    git("config", "user.email", "test@example.invalid")
    git("config", "user.name", "Test")
    path = "src/long folder/another folder/длинное имя файла.rs"
    new = repo / path
    new.parent.mkdir(parents=True)
    old = repo / "old.rs"
    old.write_text("first\nsecond\nthird\n")
    deleted = repo / "gone.txt"
    deleted.write_text("removed\n")
    git("add", ".")
    git("commit", "-qm", "base")
    deleted.unlink()
    old.rename(new)
    new.write_text("first\nsecond\nthird\nfourth\n")
    git("add", "-A")
    git("commit", "-qm", "rename and delete")
    new.write_text("local edit\n")

    def inspect(pane):
        def copied(expected):
            output = home / "path.bin"
            pane.contains("Copied path · " + expected)
            require(output.read_bytes() == expected.encode("utf-16-le"), "Wrong clipboard path")
            output.unlink()

        pane.contains("Changes", "local edit")
        pane.send(":icons nerd\r")
        pane.contains(" Y")
        pane.click(" Y", 4)
        copied(path)
        pane.click("Disk", 4)
        pane.contains("Index")
        pane.click("History", 3)
        pane.contains("Changed files", "gone.txt", "rename and delete")
        pane.send("\rY")
        copied("gone.txt")
        pane.send("/длинное\r")
        pane.contains("Split D", "+fourth")
        pane.send("Y")
        copied(path)
        pane.send("\rD")
        pane.contains("Unified D", "Before │ After")
        pane.send(":icons plain\r")
        pane.contains("Copy Y")
        pane.click("Copy Y")
        copied(path)
        exits = pane.screen_exits
        pane.send("y")
        pane.contains("Copy to clipboard", "Clipboard tool · system default", "Y Copy", "Esc Cancel")
        pane.send("\x1b")
        pane.contains("Unified D", absent="Copy to clipboard")
        output = home / "path.bin"
        require(not output.exists(), "Cancelling wrote to the clipboard")
        sample = "ForkRock проверка"
        pane.send(f':project copy "{sample}"\r')
        pane.contains("Copy to clipboard", sample, "Y Copy", "Esc Cancel")
        pane.click("Y Copy")
        pane.contains("Copied to clipboard", "Unified D", "Before │ After", absent="Copy to clipboard")
        require(pane.screen_exits == exits, "Copy left the alternate screen")
        require(output.read_bytes() == sample.encode("utf-16-le"), "Wrong clipboard text")
        output.unlink()
        pane.send("Н")  # Shift+Y with a Russian keyboard layout
        copied(path)
        clip.write_text("#!/bin/sh\ncat > /dev/null\nexit 1\n")
        pane.send("Y")
        pane.contains("clipboard failed", "Unified D")
        pane.send("\x1b")
        pane.contains("Enter patch")
        pane.send("/no-match\r")
        pane.contains("No matching files")
        pane.send("Y")
        pane.contains("Select a file first")
        require(not any("Copy Y" in "".join(row) for row in pane.grid), "Stale copy button")
        pane.quit()

    session(repo, env, pane_type, inspect)

    def copy_group(pane):
        pane.contains("Changes", "z.txt")
        pane.send("\x01")
        pane.contains("2 files selected")
        pane.send("Y")
        pane.contains("Copied 2 relative paths")
        paths = (home / "path.bin").read_bytes().decode("utf-16-le").splitlines()
        require(sorted(paths) == [path, "z.txt"], "Wrong clipboard paths")
        pane.quit()

    clip.write_text('#!/bin/sh\ncat > "$HOME/path.bin"\n')
    (repo / "z.txt").write_text("extra\n")
    session(repo, env, pane_type, copy_group)
    print("OK relative paths from Changes, filtered files and split patch")


def ignore_smoke(home, env, pane_type):
    repo = home / "ignore"
    repo.mkdir()
    subprocess.check_call(["git", "init", "--template=", "-q", "-b", "main"], cwd=repo, env=env)
    (repo / "debug.log").write_text("local\n")

    def inspect(pane):
        pane.contains("Changes", "debug.log")
        pane.send(";ignore\r")
        pane.contains("File · /debug.log")
        pane.send("\r")
        pane.contains("Local · .git/info/exclude")
        pane.send("local\r")
        pane.contains("Tracked files remain tracked", "+ /debug.log")
        pane.send("Y")
        pane.contains("Ignore rules · Local", "/debug.log")
        require((repo / ".git/info/exclude").read_text() == "/debug.log\n", "Missing local rule")
        require(not (repo / ".gitignore").exists(), "Changed project rules")
        pane.send("debug\r")
        pane.contains("Remove rule")
        pane.send("remove\r")
        pane.contains("- /debug.log")
        pane.send("Y")
        pane.contains("Ignore rules · Local", "debug.log")
        require((repo / ".git/info/exclude").read_text() == "", "Rule was not removed")
        pane.send("\x1b")
        pane.wait("restored file and diff after closing rules", lambda rows:
                  "Ignore rules" not in "\n".join(rows) and "debug.log" in "\n".join(rows)
                  and "+local" in "\n".join(rows) and "recovery" in "\n".join(rows))
        pane.quit()

    session(repo, env, pane_type, inspect)
    print("OK local ignore rule editor refreshes changed files after add and remove")


def graph_smoke(home, env, pane_type):
    repo = home / "graph"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env, timeout=15).strip()

    git("init", "--template=", "-q", "-b", "main")
    git("config", "user.email", "test@example.invalid")
    git("config", "user.name", "Test")
    git("commit", "--allow-empty", "-qm", "root commit")
    git("switch", "-qc", "feature")
    git("commit", "--allow-empty", "-qm", "side work")
    git("switch", "-q", "main")
    git("commit", "--allow-empty", "-qm", "main work")
    git("merge", "--no-ff", "-qm", "integrate", "feature")
    git("tag", "v1.0")
    git("switch", "-qc", "pending")
    git("commit", "--allow-empty", "-qm", "unmerged work")
    git("switch", "-q", "main")

    def inspect(pane):
        pane.contains("Changes")
        pane.click("History", 3)
        pane.contains("Graph g", "integrate")
        pane.click("Graph g", 4)
        pane.contains("Graph · HEAD · 4", "◉──╮", "◆──╯", "v1.0")
        pane.send("\x17z")  # Ctrl+W z
        pane.wait("zoom graph", lambda rows: "List g" in rows[3][-12:])
        pane.click("All refs", 4)
        pane.contains("Graph · All refs · 5", "unmerged work")
        pane.wait("keep selection and zoom", lambda rows:
                  "List g" in rows[3][-12:] and any("▌" in r and "integrate" in r for r in rows))
        pane.click("HEAD", 4)
        pane.contains("Graph · HEAD · 4", "◉──╮", "◆──╯")
        pane.send("g")
        pane.contains("Commits", "Graph g", "integrate")
        pane.quit()

    session(repo, env, pane_type, inspect)
    require(git("branch", "--show-current") == b"main", "Graph switched branches")
    print("OK graph joins, labels, scope, zoom and selection")


def cherry_pick_smoke(home, env, pane_type):
    repo = home / "picks"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env, timeout=15).strip()

    git("init", "--template=", "-q", "-b", "main")
    git("config", "user.email", "test@example.invalid")
    git("config", "user.name", "Test")
    path = repo / "topic.txt"

    def commit(value):
        path.write_text(value + "\n")
        git("add", path.name)
        git("commit", "-qm", value)

    commit("base")
    base = git("rev-parse", "HEAD")
    git("branch", "release")
    git("switch", "-qc", "conflicting")
    commit("incompatible")
    git("switch", "-q", "main")
    commit("first change")
    commit("second change")
    head = git("rev-parse", "HEAD")
    path.write_text("local work\n")

    def pick(pane):
        pane.contains("Changes", "local work")
        pane.click("History", 3)
        pane.contains("second change", "first change")
        pane.send("\x1b[1;2B")  # Shift+Down
        pane.contains("2 commits")
        pane.click("Actions", 3)
        pane.contains("Cherry-pick 2 commits")
        pane.click("Cherry-pick 2 commits")
        pane.contains("Target branch", "conflicting", "release")
        branch_row = next(i for i, row in enumerate(pane.grid, 1) if "conflicting" in "".join(row[:40]))
        pane.click("conflicting", branch_row)
        pane.contains("Conflicts predicted", "topic.txt", "<<<<<<<")
        pane.send("release")
        pane.contains("No conflicts predicted", "+second change")
        pane.click("Enter  OK")
        pane.contains("Apply to release?", "Y Confirm")
        pane.send("\x1b")
        pane.contains("Target branch", absent="Y Confirm")
        require(git("rev-parse", "release") == base, "Cancelling changed the target")
        pane.send("\r")
        pane.contains("Apply to release?", "Y Confirm")
        pane.send("Y")
        pane.contains("Cherry-picked 2", "Commits")
        pane.quit()

    session(repo, env, pane_type, pick)
    require(git("branch", "--show-current") == b"main" and git("rev-parse", "HEAD") == head
            and path.read_text() == "local work\n", "Cherry-pick changed the source checkout")
    require(git("log", "-2", "--format=%s", "release") == b"second change\nfirst change",
            "Cherry-pick changed commit order")
    print("OK cherry-pick conflict preview, cancellation and range")


def line_commit_smoke(home, env, pane_type):
    repo = home / "partial"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env, timeout=15)

    git("init", "--template=", "-q", "-b", "main")
    git("config", "user.email", "test@example.invalid")
    git("config", "user.name", "Test")
    path = repo / "fields.txt"
    path.write_text("id: 1946a7c\ntitle: Draft\n")
    git("add", "fields.txt")
    git("commit", "-qm", "base")
    path.write_text("id: 42b9031\ntitle: Ready\n")
    index = repo / ".git/index"
    before = index.read_bytes()

    def select(pane):
        pane.contains("1946a7c", "42b9031", "title: Ready")
        pane.send(":numbers always\r")
        pane.contains("Line numbers · Always", "2 -title: Draft")
        # Clear one side by clicking its line number, the other with p.
        _, y = pane.locate("-title: Draft")
        pane.click("2 -title: Draft", y)
        pane.wait("one removal excluded", lambda rows: "[ ]" in rows[y - 1])
        pane.send("jjp")
        _, added = pane.locate("+title: Ready")
        pane.wait("one addition excluded", lambda rows: "[ ]" in rows[added - 1])
        require(index.read_bytes() == before, "Line checkboxes modified the index")
        pane.send("c")
        pane.contains("Commit (1)", "1946a7c", "42b9031")
        require("title: Ready" not in "".join(map("".join, pane.grid)), "Excluded edit in preview")
        pane.send("update id\x13")
        pane.contains("Commit created")
        pane.quit()

    session(repo, env, pane_type, select)
    expected = b"id: 42b9031\ntitle: Draft\n"
    require(git("show", "HEAD:fields.txt") == git("show", ":fields.txt") == expected,
            "Wrong partial replacement")
    require(path.read_bytes() == b"id: 42b9031\ntitle: Ready\n", "Lost unselected edit")
    print("OK mouse and keyboard partial commit, preserved adjacent edit")


def commit_smoke(home, env, pane_type, *, mouse=False):
    """Use a separate repository and profile for the test that writes a commit."""
    mode = "mouse" if mouse else "keyboard"
    repo = home / f"{mode}-test"
    repo.mkdir()
    env = dict(env, FORKROCK_STATE_DIR=str(home / f"{mode}-state"))

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env, timeout=15).strip()

    git("init", "--template=", "-q", "-b", "main")
    git("config", "user.name", "Test")
    git("config", "user.email", "test@example.invalid")
    selected = repo / "alpha-long-filename-for-ui.rs"
    skipped = repo / "beta.txt"
    staged = repo / "side.txt"
    extra = repo / "untracked.md"
    selected.write_text("start\n")
    skipped.write_text("keep\n")
    staged.write_text("original\n")
    git("add", selected.name, skipped.name, staged.name)
    git("commit", "-qm", "base")
    selected.write_text("first-disk-edit\n")
    if mouse:
        remote = str(home / "origin.git")
        git("init", "--template=", "-q", "--bare", "-b", "main", remote)
        git("remote", "add", "origin", remote)
        git("push", "-q", "--set-upstream", "origin", "main")
        skipped.write_text("keep this edit on disk\n")
    staged.write_text("reserved-for-later\n")
    git("add", staged.name)
    extra.write_text("not selected\n")
    head = git("rev-parse", "HEAD")
    index = repo / ".git/index"
    before = index.read_bytes()

    checked, empty = "[x]", "[ ]"

    def keyboard_commit(pane):
        pane.contains("For commit", "1/3", "first-disk-edit")
        for cols, rows, label in ((180, 45, "Modified"), (120, 32, " M "), (80, 24, "Modified")):
            pane.resize(cols, rows)
            width = cols * 38 // 100 if cols >= 98 else cols
            pane.wait(f"adaptive statuses at {cols}x{rows}", lambda lines:
                      selected.name in lines[4][:width] and label in lines[4][:width]
                      and checked in lines[4] and empty in lines[5] and empty in lines[6])
        pane.resize(132, 35)
        pane.contains("For commit", "first-disk-edit")
        pane.send(":icons plain\r")
        pane.wait("plain markers", lambda lines: "[x]" in lines[4] and "[ ]" in lines[5])
        pane.send(":icons nerd\r")
        pane.wait("Nerd Font markers", lambda lines: checked in lines[4] and empty in lines[5])
        for key, command, title in (("\x1bOQ", "repos", "Repositories"),
                                    ("\x1bOR", "branches", "Branches"),
                                    ("\x1bOS", "sync", "Sync · main")):
            for shortcut in (key, f":{command}\r"):
                pane.send(shortcut)
                prompt = {"repos": "Search repositories", "branches": "Search branches"}.get(command, "Type to filter")
                pane.contains(title, prompt)
                pane.send("\x1b")
                pane.wait(f"close {command}", lambda lines: prompt not in "\n".join(lines))

        pane.click(checked, 5)
        pane.contains("0/3")
        pane.click("For commit", 4)
        pane.wait("Git index shows only the existing staged file", lambda lines:
                  "Git index" in lines[3] and "1/3" in lines[3] and checked in lines[5])
        pane.click("Git index", 4)
        pane.contains("For commit", "0/3")
        pane.send("x")
        pane.wait("restore private choice", lambda lines: "1/3" in lines[3] and checked in lines[4])
        require(index.read_bytes() == before, "Changing selection mode rewrote the Git index")

        pane.send("c")
        pane.contains("Commit message", "Commit (1)", "Remaining staged (1)", "first-disk-edit")
        pane.send("only selected work")
        pane.contains("only selected work")
        selected.write_text("updated-after-review\n")
        pane.send("\x13")
        pane.contains("Commit stopped", "draft saved")
        require(git("rev-parse", "HEAD") == head and index.read_bytes() == before,
                "Stale preview wrote HEAD or index")
        pane.send("1")
        pane.contains("For commit", "updated-after-review", "only selected work")
        pane.send("c")
        pane.contains("Commit message", "only selected work", "Remaining staged (1)", "updated-after-review")
        pane.send("\x13")
        pane.contains("Commit created")
        pane.quit()

    def mouse_commit(pane):
        pane.contains("Trust and open", repo.name)
        pane.click("Trust and open")
        pane.contains("For commit", "2/4", skipped.name, "Summary", "Fetch")
        pane.send("\x1b[15~")  # F5
        pane.contains("Fetch once", "Enable automatic Fetch", "Manual Fetch")
        pane.click("Enable automatic Fetch")
        pane.contains("Allow automatic Fetch", "every 5 minutes")
        pane.send("\x1b")
        pane.contains("For commit", "Fetch origin", "↑0 ↓0")
        pane.click("Fetch origin", 2)
        pane.contains("Fetch once", "Enable automatic Fetch")
        pane.click("Fetch once")
        pane.contains("Fetched origin", "Last fetch · now", "↑0 ↓0")
        require(index.read_bytes() == before and git("rev-parse", "HEAD") == head,
                "Fetch changed the checkout")
        # Releasing the divider on the commit button must finish only the drag.
        pane.split(38)
        pane.send("\x1b[<0;51;6M\x1b[<32;67;6M")
        pane.split(50)
        x, y = pane.locate("Commit to main")
        pane.send(f"\x1b[<0;{x};{y}m")
        pane.contains("NORMAL", "first-disk-edit")
        pane.click(checked, 6)
        pane.wait("unchecked disk edit", lambda lines: "1/4" in lines[3] and
                  skipped.name in lines[5] and empty in lines[5] and checked in lines[4])
        require(index.read_bytes() == before, "Mouse selection changed the index")
        pane.click("Summary")
        pane.contains("Commit message", "Commit (1)", "Remaining staged (1)", "first-disk-edit")
        pane.send("commit by mouse")
        pane.contains("commit by mouse", "Commit to main")
        pane.click("Commit to main", double=True)
        pane.contains("Commit created", "Push origin ↑1 ↓0", "NORMAL")
        # Fetch via the split button while a local commit is waiting to be pushed.
        arrow = pane.cols - 1
        require(pane.grid[1][arrow - 1] == "▾", "Missing Fetch dropdown")
        pane.send(f"\x1b[<0;{arrow};2M\x1b[<0;{arrow};2m")
        pane.contains("Fetch once · origin", "Sync options")
        pane.click("Fetch once · origin")
        pane.contains("Fetched origin", "Push origin ↑1 ↓0")
        pane.quit()

    session(repo, env, pane_type, mouse_commit if mouse else keyboard_commit, trusted=not mouse)
    expected = b"first-disk-edit" if mouse else b"updated-after-review"
    message = b"commit by mouse" if mouse else b"only selected work"
    require(git("rev-parse", "HEAD^") == head and git("log", "-1", "--format=%s") == message,
            f"Expected one {mode} commit with the exact message")
    require(git("diff", "--name-only", "HEAD^", "HEAD") == selected.name.encode() and
            git("show", f"HEAD:{selected.name}") == expected, "Wrong commit contents")
    require(git("diff", "--cached", "--name-only") == staged.name.encode() and
            git("show", f":{staged.name}") == b"reserved-for-later", "Existing staged edit was lost")
    require(git("diff", "--name-only") == (skipped.name.encode() if mouse else b""),
            "The commit left unexpected working-tree edits")
    if mouse:
        require(git("--git-dir", remote, "rev-parse", "refs/heads/main") == head, "Unexpected push")
        require(skipped.read_bytes() == b"keep this edit on disk\n", "Unchecked edit was lost")
        print("OK remote branch and unchecked edit unchanged")
    require(git("ls-files", "--others") == extra.name.encode() and
            extra.read_bytes() == b"not selected\n", "Untracked file was modified or added")
    print(f"OK one {mode} commit, preserved staged and untracked files, termios and exit")


def resolve_smoke(home, env, pane_type):
    """Reopen an interrupted merge and finish only after reviewing the index."""
    repo = home / "resolve-test"
    repo.mkdir()
    env = dict(env, FORKROCK_STATE_DIR=str(home / "resolve-state"), GIT_EDITOR="true")

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env, timeout=15).strip()

    git("init", "--template=", "-q", "-b", "main")
    git("config", "user.name", "Test")
    git("config", "user.email", "test@example.invalid")
    target = repo / "path with spaces"

    def commit(line):
        target.write_text(line + "\n")
        git("add", target.name)
        git("commit", "-qm", line)
        return git("rev-parse", "HEAD")

    commit("base")
    git("checkout", "-qb", "topic")
    other = commit("from-topic")
    git("checkout", "-q", "main")
    own = commit("from-main")
    merge = subprocess.run(["git", "merge", "--no-edit", "topic"], cwd=repo, env=env,
                           capture_output=True, timeout=15)
    require(merge.returncode == 1 and git("ls-files", "-u"), "No merge conflict")
    original = target.read_bytes()

    def resolve(pane):
        pane.contains("Resolve", "merge", target.name, "from-main", "from-topic", "3 Both")
        pane.click("3 Both")
        pane.contains("Result", "from-main", "from-topic")
        pane.click("Review & apply")
        pane.contains("Apply selected blocks", "Y Confirm")
        pane.send("\x1b")
        pane.contains("Review & apply", "A Abort", absent="Y Confirm")
        require(target.read_bytes() == original and git("ls-files", "-u"), "Preview wrote a file")
        pane.send("\r")
        pane.contains("Apply selected blocks", "Y Confirm")
        pane.click("Y Confirm")
        pane.contains("Conflicts cleared", "i Review index")
        require(not git("ls-files", "-u") and git("rev-parse", "HEAD") == own, "Premature merge")
        pane.quit()

    def finish(pane):
        pane.contains("Resolve", "merge", "i Review index")
        pane.send("c")
        pane.contains("review the current index first")
        pane.click("i Review index")
        pane.contains("Staged changes", "+from-topic", "c Continue")
        pane.click("c Continue")
        pane.contains("Continue with the entire reviewed index", "Y Confirm")
        pane.send("Y")
        pane.contains("Clean working tree", "For commit")
        pane.quit()

    session(repo, env, pane_type, resolve)
    session(repo, env, pane_type, finish)
    require(git("rev-parse", "HEAD^1") == own and git("rev-parse", "HEAD^2") == other,
            "The reviewed merge did not keep both parents")
    require(target.read_bytes() == b"from-main\nfrom-topic\n" and not git("status", "--porcelain"),
            "Wrong merge result")
    print("OK resolve preview, restart, index review and merge")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", help="Trusted tar.gz path or '-' for stdin")
    parser.add_argument("--sha256", required=True, help="Expected tar.gz digest")
    parser.add_argument("--revision", required=True, help="Expected full Git commit")
    parser.add_argument("--run", help="Expected Actions run ID")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="fr-pty-") as home:
        smoke(args, Path(home).resolve())


if __name__ == "__main__":
    main()
