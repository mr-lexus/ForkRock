"""Exercise a verified Unix archive in a disposable tmux server and Git repository."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tarfile
import tempfile
import time
import uuid


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def install(args, home):
    data = sys.stdin.buffer.read() if args.archive == "-" else Path(args.archive).read_bytes()
    require(hashlib.sha256(data).hexdigest() == args.sha256, "Archive SHA-256 mismatch")
    cpu = {"arm64": "aarch64", "aarch64": "aarch64", "x86_64": "x86_64"}[platform.machine()]
    system = {"Darwin": "apple-darwin", "Linux": "unknown-linux-gnu"}[platform.system()]
    target = f"{cpu}-{system}"
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        names = archive.getnames()
        require(len(names) == len(set(names)) and all(f.isfile() for f in archive), "Invalid tar")
        require({"LICENSE", "BUILD.txt", "README.md", "forkrock"} <= set(names), "Incomplete archive")
        metadata = json.load(archive.extractfile("BUILD.txt"))
        require(metadata["target"] == target and metadata["revision"] == args.revision,
                "Archive does not match this host and revision")
        require(not args.run or args.run == metadata["run"], "Wrong workflow run")
        require(archive.getmember("forkrock").mode == 0o755, "Missing execution permission")
        binary = archive.extractfile("forkrock").read()
    # Never use extractall. Install only the executable in a temporary private prefix.
    exe = home / "bin" / "forkrock"
    exe.parent.mkdir()
    exe.write_bytes(binary)
    exe.chmod(0o755)
    print("Verified", target, metadata["revision"], "binary sha256", hashlib.sha256(binary).hexdigest())
    return metadata["version"]


# Run as the pane's foreground process. Compare all termios flags and control
# characters before and after the application, not just the visible prompt.
PANE = """
import subprocess, termios, time
saved = termios.tcgetattr(0)
print("ORIGINAL_SCREEN", flush=True)
code = subprocess.call(["forkrock", "--trust"])
print("FORKROCK_EXIT", code, flush=True)
print("TERMIOS_RESTORED", termios.tcgetattr(0) == saved, flush=True)
time.sleep(60)
"""

EDITOR = """
import json, os, sys, termios
flags = termios.tcgetattr(0)[3]
with open(os.path.join(os.environ["HOME"], "editor.json"), "w") as out:
    json.dump([sys.argv[1:], os.getcwd(), bool(flags & termios.ECHO), bool(flags & termios.ICANON)], out)
sys.exit(17)
"""


def smoke(args, home, repo_dir):
    version = install(args, home)
    env = {
        "HOME": str(home), "PATH": f"{home}/bin:{os.environ['PATH']}",
        "FORKROCK_STATE_DIR": str(home / "state"), "TMUX_TMPDIR": str(home),
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_TERMINAL_PROMPT": "0", "GIT_ALLOW_PROTOCOL": "file",
        "LANG": "en_US.UTF-8" if sys.platform == "darwin" else "C.UTF-8",
        "TERM": "xterm-256color", "SHELL": "/bin/sh",
    }

    def run(*cmd, cwd=home, check=True):
        return subprocess.run(cmd, check=check, cwd=cwd, env=env, encoding="utf-8",
                              stdout=subprocess.PIPE, timeout=15).stdout

    require(run("forkrock", "--version").strip() == f"forkrock {version}", "Version mismatch")
    require("bisect start" in run("forkrock", "--help"), "Missing bisect help")
    print(run("forkrock", "--diagnose").strip())
    print(run("tmux", "-V").strip())
    first, second = repo_dir / "Проект A", repo_dir / "Checkout B"
    first.mkdir()

    def git(*args, cwd=first):
        return run("git", *args, cwd=cwd).strip()

    git("init", "--template=", "-q", "-b", "main")
    git("config", "user.name", "Test")
    git("config", "user.email", "test@example.invalid")
    alpha = first / "alpha.txt"
    alpha.write_text("original\n")
    git("add", "alpha.txt")
    git("commit", "-qm", "history-tip")
    git("worktree", "add", "-q", "-b", "sibling", str(second))
    alpha.write_text("for index\n")
    git("add", "alpha.txt")
    alpha.write_text("on disk\n")
    (second / "untracked.txt").write_text("only in B\n")
    probe = home / "editor.py"
    probe.write_text(EDITOR)
    run("forkrock", "--trust", "project", "tool", "editor", sys.executable, "-I", str(probe), cwd=first)

    def snapshot():
        result = []
        for repo, filename in ((first, "alpha.txt"), (second, "untracked.txt")):
            admin = Path(git("rev-parse", "--absolute-git-dir", cwd=repo))
            result.append(tuple(p.read_bytes() for p in (admin / "HEAD", admin / "index", repo / filename)))
            result.append(git("rev-parse", "HEAD", cwd=repo))
        return result

    before = snapshot()
    socket = "forkrock-" + uuid.uuid4().hex

    def tmux(*cmd, check=True):
        return run("tmux", "-L", socket, "-f", "/dev/null", *cmd, check=check)

    def send(*keys):
        tmux("send-keys", "-t", "test", *keys)

    def wait_for(*markers):
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            screen = tmux("capture-pane", "-p", "-t", "test")
            if all(m in screen for m in markers):
                print("OK", *markers)
                return
            time.sleep(0.08)
        raise RuntimeError(f"Expected {markers} in the test pane, saw {screen!r}")

    tmux("new-session", "-d", "-s", "test", "-x", "132", "-y", "35",
         "-c", str(first), sys.executable, "-I", "-c", PANE)
    try:
        wait_for("FORKROCK", "Проект A", "main", "alpha.txt", "I 1", "D 1")
        wait_for("", " 1 Changes", " 5 Stashes", "[ ] ")
        send("C-l")
        wait_for("Prev change", "Next change")
        send("C-j", "C-k", "C-h")
        wait_for("x pick")
        send("d")
        wait_for("Index", "for index")
        send("2")
        wait_for("Commits", "history-tip")
        send("3")
        wait_for("Current", "New branch")
        send("4")
        wait_for("Checkouts", "Checkout B", "sibling")
        send("j", "Enter")
        wait_for("Checkout B", "untracked.txt", "sibling")
        send("Space", "W")
        wait_for("Проект A", "alpha.txt", "main")
        send("5")
        wait_for("5 Stashes", "New stash", "Apply, Pop")
        send("F10")
        wait_for("Find a regression · Bisect")
        send("bisect", "Enter")
        wait_for("Bisect", "good", "bad", "skip", "cleanup")
        tmux("resize-window", "-t", "test", "-x", "36", "-y", "9")
        wait_for("enlarge terminal")
        tmux("resize-window", "-t", "test", "-x", "86", "-y", "22")
        send("1")
        wait_for("alpha.txt", "Проект A")
        tmux("resize-window", "-t", "test", "-x", "132", "-y", "35")
        wait_for("alpha.txt", "s stage")
        tmux("send-keys", "-t", "test", "-l", "--", ":project edit alpha.txt")
        send("Enter")
        wait_for("Y Confirm", "Esc Cancel", "project edit alpha.txt")
        require(not (home / "editor.json").exists(), "Editor launched before confirmation")
        send("Y")
        wait_for("editor failed", "17", "alpha.txt")
        state = json.loads((home / "editor.json").read_text())
        require(state == [[str(alpha)], str(first), True, True], "Wrong editor arguments or terminal mode")
        send("2")
        wait_for("Commits", "history-tip")
        send("q")
        wait_for("ORIGINAL_SCREEN", "FORKROCK_EXIT 0", "TERMIOS_RESTORED True")
        require(tmux("display-message", "-p", "-t", "test", "#{alternate_on}").strip() == "0",
                "Alternate screen still active")
    finally:
        tmux("kill-session", "-t", "test", check=False)
    require(before == snapshot(), "HEAD, index or files changed")
    print("OK primary screen, worktree heads, indexes and files")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", help="Path to a trusted native tar.gz, or '-' for stdin")
    parser.add_argument("--sha256", required=True, help="Expected tar.gz digest")
    parser.add_argument("--revision", required=True, help="Full expected Git commit")
    parser.add_argument("--run", help="Expected Actions run ID")
    parser.add_argument("--repo-temp-dir", type=Path, help="Parent for disposable Git repositories")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="fr-terminal-") as home:
        with tempfile.TemporaryDirectory(prefix="fr-repos-", dir=args.repo_temp_dir) as repos:
            smoke(args, Path(home).resolve(), Path(repos).resolve())


if __name__ == "__main__":
    main()
