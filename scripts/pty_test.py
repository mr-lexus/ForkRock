"""Unix PTY regression test, Python 3.11+. No SSH, tmux or user configuration."""
import argparse
import codecs
import errno
import json
import os
from pathlib import Path
import pty
import re
import runpy
import select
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

    def contains(self, *words):
        self.wait(" / ".join(words), lambda rows: all(word in "\n".join(rows) for word in words))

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
    require(all(label in tabs for label in ("1 Changes", "2 History", "3 Worktrees"))
            and "Bisect" not in tabs and "4 " not in tabs, f"Unexpected tab strip: {tabs}")
    item = "Find a regression · Bisect"
    screen = ("Bisect", "good", "bad", "skip", "cleanup", "Back")
    pane.click("Actions", 3)
    pane.contains("Type to filter", item)
    _, y = pane.locate(item)
    require("4" in pane.grid[y - 1], "Missing Bisect shortcut in Actions")
    pane.click(item)
    pane.contains(*screen)
    pane.click("Back", 3)
    pane.contains("For commit", "alpha.txt", "disk-change")

    for shortcut in (";", "\x1b[21~"):  # ; or F10
        pane.send(shortcut)
        pane.contains("Type to filter", item)
        pane.send("\x1b")
        pane.wait("close Actions", lambda rows: "Type to filter" not in "\n".join(rows))
    pane.send("4")
    pane.contains(*screen)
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

    # Real SGR mouse events on the tab strip and the Actions menu.
    for tab, label in (("History", "Commits"), ("Worktrees", "Checkouts"), ("Changes", "alpha.txt")):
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
            pane.send(f":open {repo}\r")
            pane.contains("Open and trust")
            pane.send("\r")
            pane.contains("alpha.txt", "disk-change")
        pane.quit()

    session(repo, env, pane_type, switch_projects)
    require(before == snapshot(), "HEAD, index or files changed")
    print("OK termios, exit status, HEAD, index and file")
    line_commit_smoke(home, env, pane_type)
    commit_smoke(home, env, pane_type)
    commit_smoke(home, env, pane_type, mouse=True)
    resolve_smoke(home, env, pane_type)


def session(repo, env, pane_type, scenario, *, trusted=True):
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

    checked, empty = "\uf14a", "\uf096"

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
                pane.contains(title, "Type to filter")
                pane.send("\x1b")
                pane.wait(f"close {command}", lambda lines: "Type to filter" not in "\n".join(lines))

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
        pane.contains("Review & apply", "A Abort")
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
