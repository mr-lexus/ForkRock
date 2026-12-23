"""Offline A09 fixtures. Print a JSON report, including raw timings, to stdout."""
import argparse
import collections
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

WINDOWS = os.name == "nt"
ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release" / ("forkrock.exe" if WINDOWS else "forkrock")
CASES = ("trees10", "trees30", "history", "changes", "diff", "review", "combined")
CLOCK = time.perf_counter
ANSI = re.compile(rb"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*\x07)")


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def environment(base):
    env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "PATHEXT", "WINDIR") if k in os.environ}
    home = base / "home"
    home.mkdir()
    for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME",
                "XDG_CACHE_HOME", "TMP", "TEMP", "TMPDIR"):
        env[key] = str(home)
    env.update(
        GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="file",
        GIT_TERMINAL_PROMPT="0", GIT_CONFIG_COUNT="2",
        GIT_CONFIG_KEY_0="core.hooksPath", GIT_CONFIG_VALUE_0=os.devnull,
        GIT_CONFIG_KEY_1="gc.auto", GIT_CONFIG_VALUE_1="0",
        GIT_AUTHOR_NAME="Fixture", GIT_COMMITTER_NAME="Fixture",
        GIT_AUTHOR_EMAIL="test@example.invalid", GIT_COMMITTER_EMAIL="test@example.invalid",
        GIT_AUTHOR_DATE="1701000000 +0000", GIT_COMMITTER_DATE="1701000000 +0000",
        GIT_ATTR_NOSYSTEM="1", LC_ALL="C", TERM="xterm-256color",
        FORKROCK_STATE_DIR=str(base / "profile"),
    )
    return env


def git(repo, env, *args, data=b""):
    return subprocess.check_output(["git", "--no-pager", *args], input=data, timeout=180,
                                   cwd=repo, env=env)


def history(repo, env, size):
    # One deterministic clock tick per commit. Branch commit i-1 forks at i-3,
    # then i merges it into i-2. Only three additions contain the search needle.
    stream = bytearray()
    path = "start.txt"
    for i in range(1, size + 1):
        fork, merge = i % 1000 == 998, i % 1000 == 999
        branch = f"side-{i}" if fork else "main"
        marker = i in (3, size // 2, size - 2)
        title = f"change-{i:06d}" + (" needle-title" if marker else "")
        body = title + ("\n\nneedle-body" if marker else "") + "\n"
        stream.extend((f"commit refs/heads/{branch}\nmark :{i}\n"
                       f"committer Fixture <test@example.invalid> {1700000000 + i} +0000\n"
                       f"data {len(body)}\n{body}").encode())
        if i > 1:
            stream.extend(f"from :{i - 2 if fork or merge else i - 1}\n".encode())
        if merge:
            stream.extend(f"merge :{i - 1}\n".encode())
        if i in (size // 3, 2 * size // 3):
            new = "middle.txt" if path == "start.txt" else "end.txt"
            stream.extend(f"R {path} {new}\n".encode())
            path = new
        else:
            value = f"{i}" + (" needle-patch" if marker else "") + "\n"
            stream.extend(f"M 100644 inline {path}\ndata {len(value)}\n{value}".encode())
        stream.extend(b"\n")
    git(repo, env, "fast-import", "--quiet", data=stream)
    git(repo, env, "read-tree", "-m", "-u", "HEAD")
    check(int(git(repo, env, "rev-list", "--count", "HEAD")) == size, "Wrong history size")


def large_text(lines, edited):
    def line(i):
        if i == 109:
            return "L" * 65536
        return (f"edited-{i:06d}" if edited and i % 10 == 0 else f"line-{i:06d}")
    return "".join(line(i) + "\n" for i in range(1, lines + 1)).encode()


def fixture(base, case, full):
    # Ratatui emits changed cells only. Use disjoint labels so shared
    # characters cannot split the markers when the centred title moves.
    repo = base / "ROOT_TREE"
    repo.mkdir()
    env = environment(base)
    git(repo, env, "init", "-q", "--template=", "-b", "main")
    combined = case == "combined"
    commits = (100000 if full else 2000) if combined or case == "history" else 0
    changes = (1000 if full else 10) if combined or case == "changes" else 0
    lines = (100000 if full else 1000) if combined or case in ("diff", "review") else 0
    trees = {"trees10": 10, "trees30": 30, "combined": 30}.get(case, 1)
    if commits:
        history(repo, env, commits)
    else:
        (repo / "seed").write_bytes(b"root\n")
        git(repo, env, "add", "seed")
        git(repo, env, "commit", "-qm", "root")
    for i in range(1, trees):
        git(repo, env, "worktree", "add", "-q", "--detach", str(base / f"SIBLING{i:02}"), "HEAD")
    if lines:
        (repo / "000-large.txt").write_bytes(large_text(lines, False))
    paths = [(group, repo / f"{group}-{i:04}.txt")
             for group in ("staged", "disk", "mixed", "new", "deleted") for i in range(changes)]
    for group, file in paths:
        if group != "new":
            file.write_bytes(b"base\n")
    if lines or paths:
        git(repo, env, "add", "-A")
        git(repo, env, "commit", "-qm", "test files")
        for group, file in paths:
            if group in ("mixed", "staged"):
                file.write_bytes(b"index\n")
        git(repo, env, "add", "-A")
        for group, file in paths:
            if group in ("mixed", "disk", "new"):
                file.write_bytes(b"disk\n")
            elif group == "deleted":
                file.unlink()
        if lines:
            (repo / "000-large.txt").write_bytes(large_text(lines, True))
    if trees > 1:
        (base / "SIBLING01" / "outside.txt").write_bytes(b"external\n")
    (repo / "nested").mkdir()
    return repo, env, dict(trees=trees, commits=commits, paths_per_group=changes, lines=lines)


def seed_profile(repo, env, state, count):
    state.mkdir()
    if not count:
        return
    admin = str((repo / ".git").resolve())
    canonical = "\\\\?\\" + admin if WINDOWS else admin
    key = hashlib.sha256(canonical.encode()).hexdigest()
    worktree = hashlib.sha256(git(repo, env, "rev-parse", "--absolute-git-dir").rstrip(b"\n")).hexdigest()
    notes = {f"{i:016x}": dict(note=f"hidden-{i}", path="000-large.txt", side="Disk",
                              first=50000 + i, worktree=worktree, scope="line") for i in range(count)}
    (state / f"{key}.json").write_text(json.dumps({"schema": 1, "reviewed": notes}), "utf-8")


class Job:
    """Sample processes in one Windows job every 25 ms, without tracing global processes."""
    def __init__(self, process):
        self.process = process
        self.stats = {}
        self.stop = threading.Event()
        if WINDOWS:
            self.dll = ctypes.WinDLL("kernel32", use_last_error=True)
            self.dll.CreateJobObjectW.restype = self.dll.OpenProcess.restype = ctypes.c_void_p
            self.handle = ctypes.c_void_p(self.dll.CreateJobObjectW(None, None))
            if not self.dll.AssignProcessToJobObject(self.handle, ctypes.c_void_p(process._handle)):
                self.dll.CloseHandle(self.handle)
                process.kill()
                raise ctypes.WinError(ctypes.get_last_error())
            self.thread = threading.Thread(target=self.sample, daemon=True)
            self.thread.start()

    def query(self, kind, output):
        if not self.dll.QueryInformationJobObject(self.handle, kind, ctypes.byref(output),
                                                  ctypes.sizeof(output), None):
            raise ctypes.WinError(ctypes.get_last_error())
        return output

    def sample(self):
        while not self.stop.is_set():
            # JOBOBJECT_BASIC_PROCESS_ID_LIST has two DWORDs followed by ULONG_PTRs.
            ids = self.query(3, (ctypes.c_size_t * 130)())
            count = ctypes.c_uint32.from_buffer(ids, 4).value
            rss = 0
            for pid in ids[8 // ctypes.sizeof(ctypes.c_size_t):][:count]:
                handle = ctypes.c_void_p(self.dll.OpenProcess(0x410, False, pid))
                if not handle:
                    continue
                try:
                    counters = (ctypes.c_size_t * 12)()
                    size = 8 + 8 * ctypes.sizeof(ctypes.c_size_t)
                    name = ctypes.create_unicode_buffer(512)
                    length = ctypes.c_uint32(len(name))
                    if self.dll.K32GetProcessMemoryInfo(handle, ctypes.byref(counters), size):
                        peak, current = counters[8 // ctypes.sizeof(ctypes.c_size_t):][:2]
                        rss += current
                        if self.dll.QueryFullProcessImageNameW(handle, 0, name, ctypes.byref(length)) \
                                and Path(name.value).name.lower() == "forkrock.exe":
                            self.stats["client_peak"] = max(self.stats.get("client_peak", 0), peak)
                            self.stats["client_last"] = current
                finally:
                    self.dll.CloseHandle(handle)
            self.stats["active_peak"] = max(self.stats.get("active_peak", 0), count)
            self.stats["tree_peak"] = max(self.stats.get("tree_peak", 0), rss)
            self.stop.wait(.025)

    def finish(self):
        if WINDOWS:
            self.stop.set()
            self.thread.join()
            counts = self.query(1, (ctypes.c_uint32 * 12)())
            self.stats.update(processes=counts[9], remaining=counts[10])
            if counts[10] and self.process.poll() is not None:
                # The job accounting snapshot can lag behind the parent exit.
                started = CLOCK()
                while counts[10] and CLOCK() - started < 2:
                    time.sleep(.025)
                    counts = self.query(1, (ctypes.c_uint32 * 12)())
                self.stats["drain_ms"] = round((CLOCK() - started) * 1000, 3)
            self.stats["forced"] = counts[10]
            if counts[10]:
                self.dll.TerminateJobObject(self.handle, 1)
            self.dll.CloseHandle(self.handle)
        elif self.process.poll() is None:
            self.process.kill()
        self.process.wait(timeout=5)


def execute(repo, env, command):
    start = CLOCK()
    p = subprocess.Popen([EXE, "--trust", *command], cwd=repo / "nested", env=env,
                         stdin=subprocess.DEVNULL, stdout=-1, stderr=-1)
    job = Job(p)
    try:
        data, _ = p.communicate(timeout=180)
        elapsed = CLOCK() - start
        check(p.returncode == 0, f"{command[0]} exited with code {p.returncode}")
        return elapsed, data, job.stats
    finally:
        job.finish()


def status(repo, env, sizes, add):
    elapsed, data, usage = execute(repo, env, ["status"])
    n = sizes["paths_per_group"]
    expected = collections.Counter({b"M.": n, b".M": n + bool(sizes["lines"]), b"MM": n,
                                    b"??": n, b".D": n})
    actual = collections.Counter(line[:2] for line in data.splitlines()[1:])
    check(actual == expected, f"Wrong status counts: {actual}")
    add("status", elapsed, usage)
    if sizes["trees"] > 1:
        elapsed, data, usage = execute(repo, env, ["worktrees"])
        check(len(data.splitlines()) == sizes["trees"], "Wrong worktree count")
        add("worktrees", elapsed, usage)
    if sizes["commits"] and sizes["trees"] == 1:
        wanted = [f"change-{i:06d}".encode() for i in (3, sizes["commits"] // 2,
                                                       sizes["commits"] - 2)]
        for query in ("title:needle-title", "body:needle-body", "added:needle-patch"):
            elapsed, data, usage = execute(repo, env, ["search", query])
            check(sorted(line.split()[1] for line in data.splitlines()) == wanted, f"Wrong hits: {query}")
            add(query, elapsed, usage)


class Terminal:
    """Measure literal changes in the terminal byte stream, not app-internal events."""
    def __init__(self, repo, env):
        self.chunks = queue.Queue()
        self.window_start = None
        self.start = CLOCK()
        command = [Path(env["SystemRoot"]) / "System32/conhost.exe", "--headless",
                   "--width", "120", "--height", "32", "--", EXE, "--trust"]
        self.proc = subprocess.Popen(command, cwd=repo / "nested", env=env,
                                     stdin=-1, stdout=-1, stderr=subprocess.STDOUT, bufsize=0)
        self.job = Job(self.proc)
        self.reader = threading.Thread(target=self.pump, daemon=True)
        self.reader.start()

    def pump(self):
        while chunk := self.proc.stdout.read(16384):
            self.chunks.put((CLOCK(), chunk))
        self.chunks.put((CLOCK(), b""))

    def until(self, marker, start, timeout=10):
        # A delayed reader may receive both the initial frame and its diff
        # in one chunk. Retain all bytes for this action, never across actions.
        if self.window_start != start:
            self.window_start = start
            self.window = bytearray()
        markers = marker if isinstance(marker, tuple) else (marker,)
        while len(self.window) < 2**23:
            if self.window:
                output = ANSI.sub(b"", self.window)
                if all(word in output for word in markers):
                    return self.last_stamp - start
            try:
                stamp, chunk = self.chunks.get(timeout=max(0, timeout - (CLOCK() - start)))
            except queue.Empty:
                raise TimeoutError(f"Terminal marker missing: {marker!r} in {len(self.window)} bytes") from None
            check(chunk, "Terminal closed unexpectedly")
            self.window.extend(chunk)
            self.last_stamp = stamp
        raise RuntimeError("Too much terminal output")

    def press(self, keys, marker):
        while not self.chunks.empty():
            self.chunks.get_nowait()
        start = CLOCK()
        self.proc.stdin.write(keys)
        return self.until(marker, start)

    def close(self):
        try:
            if self.proc.poll() is None:
                self.proc.stdin.write(b"q")
                self.proc.wait(timeout=5)
        finally:
            self.job.finish()
            self.reader.join(timeout=3)
            self.proc.stdin.close()
            self.proc.stdout.close()


def interactive(repo, env, sizes, add, mode, actions, switches, verify_notes, responses):
    term = Terminal(repo, env)
    try:
        elapsed = term.until(b"NORMAL", term.start)
        add(f"{mode}-frame", elapsed, term.job.stats)
        if sizes["lines"]:
            add(f"{mode}-diff", term.until(b"edited-000010", term.start))
        time.sleep(.5)
        if not actions:
            return
        for i in range(actions):
            key, marker = (b"\x1b", b"NORMAL") if i % 2 else (b" ", b"LEADER")
            add("leader", term.press(key, marker))
        if sizes["lines"]:
            last = f"edited-{sizes['lines']:06d}".encode()
            add("diff-find", term.press(b"\t/" + last + b"\r", last))
            term.proc.stdin.write(b"\x1b")
            time.sleep(.2)
        if sizes["trees"] > 1:
            term.press(b"3", b"Checkouts")
            term.press(b"j\r", b"outside.txt")
            time.sleep(.35)
            for i in range(switches):
                title = b"SIBL" if i % 2 else b"ROOT"
                add("switch", term.press(b" W", (title, b"NORMAL")))
                time.sleep(.15)
            term.press(b" W", (b"ROOT", b"NORMAL"))
        if not sizes["lines"] and not sizes["paths_per_group"]:
            # A distinct untracked name makes an external change unambiguous.
            time.sleep(.35)
            for i in range(responses):
                path = repo / f"observed-{i:03}.txt"
                content = f"fresh-file-{i:03}".encode()
                path.write_bytes(content + b"\n")
                start = CLOCK()
                add("external", term.until(path.name.encode(), start))
                add("external-preview", term.until(content, start))
                if i + 1 < responses:
                    path.unlink()
                    term.until(b"Clean working tree", CLOCK())
                    time.sleep(.15)
        if sizes["commits"]:
            first = f"change-{sizes['commits']:06d}".encode()
            # The combined fixture has one extra commit with the staged files.
            after_scroll = sizes["commits"] - 50 + int(bool(sizes["lines"]))
            add("history-page", term.press(b"2", first))
            time.sleep(.8)
            add("graph-page", term.press(b"g", (b"graph", first)))
            time.sleep(.8)
            add("graph-scroll", term.press(b"50j", f"change-{after_scroll:06d}".encode()))
            time.sleep(.5)
            for i in range(responses):
                term.press(b" /", b"Search history")
                term.press(b"added:needle-patch\r" if i == 0 else b"\r", b"Working")
                time.sleep(.1)
                add("cancel", term.press(b"\x1b", b"Cancelled"))
                time.sleep(.15)
        if verify_notes:
            term.press(b":notes\r", b"hidden-0")
        time.sleep(.5)
    finally:
        term.close()


def run_case(base, case, options, report):
    repo, env, sizes = fixture(base, case, options.full)
    results = {}
    report.update(sizes=sizes, notes=results, git=git(repo, env, "--version").decode().strip())
    for count in ({"review": [0, 1000], "combined": [1000]}.get(case, [0])):
        samples = collections.defaultdict(list)
        results[str(count)] = {"raw": samples}

        def add(key, duration, usage=None):
            row = {"ms": round(duration * 1000, 3)}
            if usage is not None:
                row["job"] = usage
            samples[key].append(row)

        if case != "review" or count == 0:
            for _ in range(options.runs):
                status(repo, env, sizes, add)
        if options.tui:
            for mode in ("cold", "warm"):
                for n in range(options.runs):
                    if mode == "cold":
                        state = base / f"notes-{count}-{n}"
                        seed_profile(repo, env, state, count)
                        env["FORKROCK_STATE_DIR"] = str(state)
                    last = mode == "warm" and n == options.runs - 1
                    interactive(repo, env, sizes, add, mode, options.actions if last else 0,
                                options.switches, count == 1000, options.response_samples)
                    entry = samples[f"{mode}-frame"][-1]
                    entry["profile_bytes"] = sum(f.stat().st_size for f in state.iterdir() if f.is_file())
        summary = {}
        for key, rows in samples.items():
            times = sorted(row["ms"] for row in rows)
            summary[key] = dict(p50=times[math.ceil(.5 * len(times)) - 1],
                                p95=times[math.ceil(.95 * len(times)) - 1], maximum=times[-1])
        results[str(count)]["summary"] = summary


def main():
    global EXE
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true", help="Use the large A09 fixtures")
    parser.add_argument("--tui", action="store_true", help="Use Windows conhost at 120x32")
    parser.add_argument("--binary", type=Path, default=EXE)
    parser.add_argument("--cases", nargs="+", choices=CASES, default=CASES)
    parser.add_argument("--runs", type=int, default=1, help="Repetitions per command and start mode")
    parser.add_argument("--actions", type=int, default=10, help="Even number of leader actions")
    parser.add_argument("--switches", type=int, default=4, help="Even number of checkout switches")
    parser.add_argument("--response-samples", type=int, default=1, choices=range(1, 101),
                        metavar="1..100", help="Repeat external edits and search cancellation")
    args = parser.parse_args()
    EXE = args.binary.resolve(strict=True)
    check(not args.tui or WINDOWS, "Interactive measurements need Windows conhost")
    check(1 <= args.runs <= 30 and all(2 <= n <= 100 and not n % 2
                                      for n in (args.actions, args.switches)),
          "Use 1..30 runs and an even number of 2..100 actions")
    check(shutil.disk_usage(tempfile.gettempdir()).free > 2**30, "Need at least 1 GiB in TEMP")
    report = dict(generator=1, platform=platform.platform(), python=platform.python_version(),
                  sha256=hashlib.sha256(EXE.read_bytes()).hexdigest(), runs=args.runs,
                  actions=args.actions, switches=args.switches, full=args.full, tui=args.tui, cases={})
    failures = 0
    for case in args.cases:
        print(f"Measuring {case}", file=sys.stderr)
        report["cases"][case] = {}
        with tempfile.TemporaryDirectory(prefix="fr-a09-") as directory:
            try:
                run_case(Path(directory), case, args, report["cases"][case])
            except (TimeoutError, subprocess.TimeoutExpired, RuntimeError) as error:
                failures += 1
                message = "command timed out" if isinstance(error, subprocess.TimeoutExpired) else str(error)
                report["cases"][case]["failure"] = message
                print(f"{case}: {message}", file=sys.stderr)
    print(json.dumps(report, indent=2))
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main())
