"""Exercise an unpacked ForkRock binary offline, without a Rust toolchain."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def environment(base):
    keys = ("PATH", "SystemRoot", "WINDIR", "PATHEXT", "COMSPEC")
    env = {k: os.environ[k] for k in keys if k in os.environ}
    home = base / "home"
    home.mkdir()
    for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME",
                "XDG_CACHE_HOME", "TMP", "TEMP", "TMPDIR"):
        env[key] = str(home)
    template = base / "empty"
    template.mkdir()
    config = home / "config"
    config.write_text(
        "[user]\n\tname = Fixture\n\temail = fixture@example.invalid\n"
        "[init]\n\tdefaultBranch = main\n[core]\n\tautocrlf = false\n"
        "[gc]\n\tauto = 0\n[commit]\n\tgpgSign = false\n", encoding="utf-8")
    env.update(
        GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=str(config), GIT_ATTR_NOSYSTEM="1",
        GIT_TEMPLATE_DIR=str(template), GIT_ALLOW_PROTOCOL="file", GIT_TERMINAL_PROMPT="0",
        FORKROCK_STATE_DIR=str(base / "profile"), LC_ALL="C", TERM="dumb",
    )
    return env


def run(program, *args, cwd, env, fail=False):
    result = subprocess.run(
        [program, *args], cwd=cwd, env=env, stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8", timeout=90)
    require(result.returncode == (2 if fail else 0),
            f"{Path(program).name} {args} exited {result.returncode}\n"
            f"{result.stdout}\n{result.stderr}")
    return result.stderr if fail else result.stdout


def diagnostics(program, version, base, env):
    empty = base / "empty"
    missing = {**env, "PATH": str(empty)}
    require(run(program, "--version", cwd=base, env=missing).strip() == f"forkrock {version}",
            "Version does not match the archive")
    require("bisect start" in run(program, "--help", cwd=base, env=missing),
            "Help must be available without Git")
    error = run(program, "--diagnose", cwd=base, env=missing, fail=True)
    require("Install Git" in error and "PATH" in error, "Missing Git was not diagnosed")
    wrong = base / "wrong"
    wrong.mkdir()
    if os.name == "nt":
        # Windows resolves git.exe, not a POSIX script. This executable's --version
        # succeeds but deliberately produces a non-Git version string.
        shutil.copyfile(program, wrong / "git.exe")
    else:
        fake = wrong / "git"
        fake.write_text("#!/bin/sh\necho 'git version 2.44.0'\n", encoding="ascii")
        fake.chmod(0o755)
    error = run(program, "--diagnose", cwd=base, env={**env, "PATH": str(wrong)}, fail=True)
    require("Git 2.45" in error and "Install Git" not in error,
            "An incompatible Git must be distinguished from a missing executable")
    report = run(program, "--diagnose", cwd=base, env=env)
    require("git version " in report and f"forkrock {version}" in report, report)
    print(report.strip())


def check_bisect(client, ids, profile):
    def bisect(*args, fail=False):
        return client("bisect", *args, fail=fail)

    def start(first, last):
        report = bisect("start", ids[first], ids[last])
        require(f"Candidate: {ids[2]}" in report, report)
        location = next(line.removeprefix("Worktree: ") for line in report.splitlines()
                        if line.startswith("Worktree: "))
        trial = Path(location).resolve(strict=True)
        require(trial.is_relative_to(profile) and trial.name == "worktree",
                "Bisect worktree escaped the temporary profile")
        require((trial / "version").read_bytes() == b"2\n", "Unexpected test checkout")
        return trial

    def finish(trial):
        bisect("reset")
        require(trial.is_dir(), "Reset removed the test checkout")
        bisect("cleanup")
        require(not trial.exists(), "Clean bisect checkout was left behind")

    # Manual votes, across separate invocations of the extracted executable.
    trial = start(0, 4)
    require(f"Candidate: {ids[1]}" in bisect("bad"), "Unexpected next manual candidate")
    require(f"First bad commit: {ids[2]}" in bisect("good"), "Incorrect manual result")
    log = bisect("log")
    require(f"bad {ids[2]}" in log and f"good {ids[1]}" in log and "Test " not in log,
            "Manual journal missing votes or reporting an unsolicited test")
    finish(trial)

    # A test that cannot classify the commit must pause, without changing the vote.
    trial = start(0, 4)
    runner = ("run", "--timeout", "15", sys.executable, "-I", "-c")
    paused = bisect(*runner, "raise SystemExit(3)")
    require("Paused without marking" in paused and f"Candidate: {ids[2]}" in paused, paused)
    require(f"Candidate: {ids[2]}" in bisect("resume"), "Resume changed the candidate")
    require(bisect("log").count("Test ") == 1, "Resume unexpectedly reran the test")
    report = bisect(*runner,
                    "from pathlib import Path; "
                    "raise SystemExit({b'good': 0, b'bad': 1}.get(Path('state').read_bytes().strip(), 3))")
    require(f"First bad commit: {ids[2]}" in report and report.count("Test ") == 2, report)
    finish(trial)

    # Skip precisely the regression. Both adjacent possibilities must remain visible.
    trial = start(1, 3)
    report = bisect("skip")
    require("Possible first bad commits:\n" in report
            and set(report.split("Possible first bad commits:\n")[1].strip().splitlines()) == set(ids[2:4]),
            report)
    require(f"skip {ids[2]}" in bisect("log"), "Skipped commit missing from journal")
    bisect("reset")
    marker = trial / ".env"
    with marker.open("xb") as file:
        file.write(b"preserve\n")
    bisect("cleanup", fail=True)
    require(marker.read_bytes() == b"preserve\n", "Cleanup changed an ignored file")
    marker.unlink()
    bisect("cleanup")
    require(not trial.exists(), "Cleanup did not remove the clean worktree")


def exercise(program, base, env):
    repo = base / "проект A"
    other = base / "копия B"
    nested = repo / "src"

    def git(*args, cwd=repo):
        return run("git", "--no-optional-locks", *args, cwd=cwd, env=env).rstrip("\n")

    def client(*args, cwd=nested, fail=False):
        return run(program, *args, cwd=cwd, env=env, fail=fail)

    def operation(*args):
        return client("--trust", "--yes", "op", *args)

    def snapshot(root):
        index = Path(git("rev-parse", "--path-format=absolute", "--git-path", "index", cwd=root))
        files = {path.relative_to(root): path.read_bytes() for path in root.rglob("*")
                 if ".git" not in path.relative_to(root).parts and path.is_file()}
        return (git("rev-parse", "HEAD", cwd=root), git("symbolic-ref", "HEAD", cwd=root),
                index.read_bytes(), files)

    client("--yes", "init", repo, cwd=base)
    require("idle" in client("--trust", "status", cwd=repo), "Cannot inspect an empty repository")
    require(not git("ls-files") and not git("remote"), "Expected an empty, offline project")
    nested.mkdir()
    name = "src/example.txt"
    data = repo / name
    data.write_bytes(b"base\nold\nanchor\nuntouched\n")
    (repo / ".gitignore").write_bytes(b".env\n")
    ids = []
    for i in range(5):
        (repo / "version").write_bytes(f"{i}\n".encode())
        (repo / "state").write_bytes(b"good\n" if i < 2 else b"bad\n")
        git("add", ".")
        git("commit", "-qm", f"fixture {i}")
        ids.append(git("rev-parse", "HEAD"))

    operation("wt-add", other, "HEAD", "review")
    listing = client("worktrees")
    require(len(listing.splitlines()) == 2 and "review" in listing, listing)
    (other / name).write_bytes(b"other staged\n")
    git("add", name, cwd=other)
    (other / name).write_bytes(b"other local\n")
    (other / ".env").write_bytes(b"ignored\n")
    (other / "new").write_bytes(b"untracked\n")
    untouched = snapshot(other)

    data.write_bytes(b"staged\nold\nanchor\nuntouched\n")
    git("add", name)
    disk = b"staged\nchosen\nanchor\nlocal\n"
    data.write_bytes(disk)
    require("MM " in client("--trust", "status"), "Expected staged and unstaged edits")
    before = snapshot(repo)
    selection = ("stage-lines", name, "0", "1", "2")
    client("--trust", "op", *selection)
    require(snapshot(repo) == before, "Staging preview changed the worktree")
    operation(*selection)
    expected = base / "expected"
    expected.write_bytes(b"staged\nchosen\nanchor\nuntouched\n")
    blob = git("hash-object", "--no-filters", expected)
    require(git("rev-parse", f":{name}") == blob and data.read_bytes() == disk,
            "Wrong partial staging result")
    tree = git("write-tree")
    message = "Offline change FR-8421"
    operation("commit", message)
    commit = git("rev-parse", "HEAD")
    require(git("rev-parse", "HEAD^{tree}") == tree and git("rev-parse", "HEAD^") == ids[-1],
            "Unexpected tree or parent in manual commit")
    require(git("rev-parse", f"HEAD:{name}") == blob and data.read_bytes() == disk
            and git("status", "--porcelain") == f" M {name}", "Lost local remainder")
    found = client("--trust", "search", "message:FR-8421")
    require(message in found and commit[:8] in found and "fixture 0" not in found, found)
    require(snapshot(other) == untouched, "Commit changed the second worktree")

    before = snapshot(repo)
    expected_worktrees = client("worktrees")
    check_bisect(client, ids, base / "profile")
    require(snapshot(repo) == before and snapshot(other) == untouched,
            "Bisect changed the original or secondary worktree")
    require(client("worktrees") == expected_worktrees,
            "Unexpected worktree registry after cleanup")


def verify_install(program: Path, version: str):
    """Raise on any mismatch. The only writable project and profile are disposable."""
    started = time.monotonic()
    program = program.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="fr smoke ") as directory:
        base = Path(directory).resolve()
        env = environment(base)
        diagnostics(program, version, base, env)
        exercise(program, base, env)
    print(f"Installed ForkRock {version} passed offline checks in {time.monotonic() - started:.1f}s")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("version", help="expected version without a leading v")
    args = parser.parse_args()
    verify_install(args.program, args.version)


if __name__ == "__main__":
    main()
