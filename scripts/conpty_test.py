"""Windows ConPTY integration test. Runs only on a private pseudoconsole and disposable files."""
import ctypes as c
from ctypes import wintypes as w
import json
import msvcrt
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import threading
import time

kernel = c.WinDLL("kernel32", use_last_error=True)
HANDLE, DWORD, BOOL, PTR = w.HANDLE, w.DWORD, w.BOOL, c.c_void_p
here = Path(__file__).resolve()
TIMEOUT = 15


def native(name, result, *args):
    function = getattr(kernel, name)
    function.argtypes, function.restype = args, result
    return function


def checked(ok):
    if not ok:
        raise c.WinError(c.get_last_error())


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


class Coord(c.Structure):
    _fields_ = [("x", c.c_short), ("y", c.c_short)]


class ScreenInfo(c.Structure):
    _fields_ = [("size", Coord), ("cursor", Coord), ("attributes", w.WORD),
                ("rect", c.c_short * 4), ("max", Coord)]


class Startup(c.Structure):
    # STARTUPINFOEXW with the default STARTUPINFOW fields on both 64-bit targets.
    _fields_ = [("cb", DWORD), ("unused", c.c_byte * 100), ("attributes", PTR)]


class Process(c.Structure):
    _fields_ = [("process", HANDLE), ("thread", HANDLE), ("pid", DWORD), ("tid", DWORD)]


close = native("CloseHandle", BOOL, HANDLE)


def modes():
    values = []
    for path, access in (("CONIN$", "rb"), ("CONOUT$", "wb")):
        mode = DWORD()
        with open(path, access, buffering=0) as stream:
            checked(native("GetConsoleMode", BOOL, HANDLE, PTR)(
                msvcrt.get_osfhandle(stream.fileno()), c.byref(mode)))
        values.append(mode.value)
    return values


def screen():
    # Open a fresh handle to the active buffer, including the alternate screen.
    console = native("CreateFileW", HANDLE, w.LPCWSTR, DWORD, DWORD, PTR, DWORD, DWORD, HANDLE)(
        "CONOUT$", 0xc0000000, 3, None, 3, 0, None)
    try:
        info = ScreenInfo()
        checked(native("GetConsoleScreenBufferInfo", BOOL, HANDLE, PTR)(console, c.byref(info)))
        width, height = info.size.x, info.size.y
        count = DWORD()
        data = c.create_unicode_buffer(width * height)
        checked(native("ReadConsoleOutputCharacterW", BOOL, HANDLE, PTR, DWORD, Coord, PTR)(
            console, data, len(data), Coord(0, 0), c.byref(count)))
        if count.value == len(data):
            return [data[i:i + width].rstrip() for i in range(0, len(data), width)]
        # A visible saved draft may contain wide characters. A stable screen
        # need not have one UTF-16 code unit per column. Read by coordinates
        # so the first wide character cannot shift all later rows.
        rows = []
        for y in range(height):
            checked(native("ReadConsoleOutputCharacterW", BOOL, HANDLE, PTR, DWORD, Coord, PTR)(
                console, data, width, Coord(0, y), c.byref(count)))
            if not count.value:
                return []
            rows.append(data[:count.value].rstrip())
        checked(native("GetConsoleScreenBufferInfo", BOOL, HANDLE, PTR)(console, c.byref(info)))
        return rows if (info.size.x, info.size.y) == (width, height) else []
    finally:
        close(console)


def report(path, value):
    pending = path.with_suffix(".pending")
    pending.write_bytes(json.dumps(value).encode("ascii"))
    os.replace(pending, path)


def shell(folder, program):
    members = (DWORD * 4)()
    count = native("GetConsoleProcessList", DWORD, PTR, DWORD)(members, 4)
    require(count == 1 and members[0] == os.getpid(), "Expected an isolated pseudoconsole")
    before = modes()
    with open("CONIN$", "rb", buffering=0) as reader, open("CONOUT$", "wb", buffering=0) as writer:
        writer.write(b"ORIGINAL_SCREEN\r\n")
        child = subprocess.Popen([program], stdin=reader, stdout=writer, stderr=writer)
    try:
        i = 0
        while child.poll() is None:
            if (folder / f"request{i}").exists():
                report(folder / f"screen{i}", screen())
                i += 1
            time.sleep(.02)
        report(folder / "exit", [child.returncode, before, modes(), screen()[0]])
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()


class Terminal:
    def __init__(self, folder, repo, env, program):
        self.folder = folder
        folder.mkdir()
        self.index = 0
        reader, self.input = os.pipe()
        self.output, writer = os.pipe()
        self.handle = HANDLE()
        create = native("CreatePseudoConsole", c.c_long, Coord, HANDLE, HANDLE, DWORD, PTR)
        try:
            hr = create(Coord(132, 35), msvcrt.get_osfhandle(reader),
                        msvcrt.get_osfhandle(writer), 0, c.byref(self.handle))
            require(hr == 0, f"CreatePseudoConsole failed ({hr})")
        finally:
            os.close(reader)
            os.close(writer)
        self.thread = threading.Thread(target=self.drain, daemon=True)
        self.thread.start()
        self.process = Process()
        initialize = native("InitializeProcThreadAttributeList", BOOL, PTR, DWORD, DWORD, PTR)
        size = c.c_size_t()
        initialize(None, 1, 0, c.byref(size))
        attributes = c.create_string_buffer(size.value)
        checked(initialize(attributes, 1, 0, c.byref(size)))
        try:
            update = native("UpdateProcThreadAttribute", BOOL, PTR, DWORD, c.c_size_t, PTR,
                            c.c_size_t, PTR, PTR)
            checked(update(attributes, 0, 0x20016, self.handle, c.sizeof(HANDLE), None, None))
            startup = Startup(cb=c.sizeof(Startup), attributes=c.addressof(attributes))
            args = [sys.executable, "-I", here, "--shell", folder, program]
            cmd = c.create_unicode_buffer(subprocess.list2cmdline(args))
            entries = sorted(env.items(), key=lambda item: item[0].lower())
            block = c.create_unicode_buffer("".join(f"{k}={v}\0" for k, v in entries) + "\0")
            spawn = native("CreateProcessW", BOOL, w.LPCWSTR, PTR, PTR, PTR, BOOL, DWORD, PTR,
                           w.LPCWSTR, PTR, PTR)
            checked(spawn(sys.executable, cmd, None, None, False, 0x80400, block,
                          str(repo), c.byref(startup), c.byref(self.process)))
            close(self.process.thread)
        finally:
            native("DeleteProcThreadAttributeList", None, PTR)(attributes)

    def drain(self):
        try:
            while os.read(self.output, 65536):
                pass
        except BrokenPipeError:
            pass

    def send(self, keys):
        data = keys.encode()
        require(os.write(self.input, data) == len(data), "Partial input")

    def resize(self, width, height):
        resize = native("ResizePseudoConsole", c.c_long, HANDLE, Coord)
        require(resize(self.handle, Coord(width, height)) == 0, "ResizePseudoConsole failed")

    def wait(self, *expected, check=lambda rows: True):
        limit = time.monotonic() + TIMEOUT
        rows = []
        while time.monotonic() < limit:
            target = self.folder / f"screen{self.index}"
            (self.folder / f"request{self.index}").touch()
            self.index += 1
            while not target.exists():
                require(not (self.folder / "exit").exists() and time.monotonic() < limit,
                        f"No response while waiting for {expected}")
                time.sleep(.03)
            rows = json.loads(target.read_bytes())
            if rows and all(text in "\n".join(rows) for text in expected) and check(rows):
                return rows
            time.sleep(.05)
        raise RuntimeError(f"Expected {expected}, saw {rows!r}")

    def exited(self):
        wait = native("WaitForSingleObject", DWORD, HANDLE, DWORD)
        require(wait(self.process.process, TIMEOUT * 1000) == 0, "ForkRock did not exit")
        code, before, after, first = json.loads((self.folder / "exit").read_bytes())
        require(code == 0 and before == after and first == "ORIGINAL_SCREEN",
                f"Console not restored ({code}, {before}, {after}, {first})")

    def close(self):
        os.close(self.input)
        native("ClosePseudoConsole", None, HANDLE)(self.handle)
        self.thread.join(timeout=3)
        os.close(self.output)
        close(self.process.process)


def key(vk, scan, char, modifiers=0):
    # Windows Terminal's win32-input-mode transmits both press and release records.
    return "".join(f"\x1b[{vk};{scan};{char};{down};{modifiers};1_" for down in (1, 0))


def paste(text):
    return f"\x1b[200~{text}\x1b[201~"


def settings_smoke(t, profile, esc):
    preferences = profile / "preferences.json"
    for save in (False, True):
        t.send(key(80, 25, 16, 8))  # Ctrl+P
        t.wait("Command palette", "Change theme")
        t.send("theme\r")
        t.wait("Theme · Application")
        t.send("nord")
        t.wait("Theme · Application", "nord", "Nord")
        require(not preferences.exists(), "Theme preview wrote application settings")
        t.send("\r" if save else esc)
        t.wait("disk-change", check=lambda rows: "Theme · Application" not in "\n".join(rows))
        if save:
            require(json.loads(preferences.read_bytes()).get("theme") == "nord",
                    "Enter did not save Nord as the application theme")
        else:
            require(not preferences.exists(), "Esc saved the theme preview")
        expected = "Nord" if save else "ForkRock Dark"
        t.send(":settings\r")
        t.wait("Settings · Application", expected)
        t.send("\t")
        t.wait("Settings · Repository", expected)
        t.send(esc)
        t.wait("disk-change", check=lambda rows: "Settings · Repository" not in "\n".join(rows))
    require(not any(profile.glob("*.preferences.json")), "Viewing settings wrote an override")


def clipboard_smoke(t, profile, head):
    output = profile / "clipboard.bin"
    for keys in ("\r", "\t\r"):
        t.send(f":project copy {head}\r")
        # Never approve a copy if the disposable profile lost its test tool.
        rows = t.wait("Copy to clipboard", "Clipboard tool", head, "Y Copy", "Esc Cancel")
        require("system default" not in "\n".join(rows), "Clipboard mock is missing")
        t.send(keys)
        t.wait("alpha.txt", "disk-change", check=lambda r: "Copy to clipboard" not in "\n".join(r))
        if keys == "\r":
            require(not output.exists(), "Enter did not default to Cancel")
    t.wait("Copied to clipboard", "alpha.txt", "disk-change")
    require(output.read_bytes() == head.encode(), "Clipboard tool received the wrong text")

    # Select only "disk" and copy it through the real mouse/key decoder.
    # Esc clears the fragment, so y should then copy the original patch line.
    rows = t.wait("disk-change")
    y, line = next((i + 1, line) for i, line in enumerate(rows) if "disk-change" in line)
    x = line.index("disk-change") + 1
    t.send(f"\x1b[<0;{x};{y}M\x1b[<32;{x + 3};{y}M\x1b[<0;{x + 3};{y}m")
    esc = key(27, 1, 27)
    for keys, expected in (("y", b"disk"), (esc + "y", b"+disk-change")):
        t.send(keys)
        rows = t.wait("Copy to clipboard", "Clipboard tool", "Y Copy")
        require("system default" not in "\n".join(rows), "Clipboard mock is missing")
        t.send(key(89, 21, 89, 16))
        t.wait("Copied to clipboard", check=lambda r: "Copy to clipboard" not in "\n".join(r))
        require(output.read_bytes() == expected, f"Expected clipboard bytes {expected!r}")
    t.send(esc)


def ai_smoke(t, profile, esc):
    t.send(":settings\r")
    t.wait("Settings · Application", "Connections & models")
    t.send("connections\r")
    t.wait("AI connections", "Claude Code CLI", "Codex CLI", "Local model")
    t.send("openai\r")
    t.wait("API key (BYOK)", "separate API billing")
    t.send("byok\r")
    t.wait("API key · hidden")
    secret = "sample-session-key"
    t.send(paste(secret))
    t.wait("••••", check=lambda rows: secret not in "\n".join(rows))
    t.send("\r")
    t.wait("This session")
    t.send(esc)
    t.wait("alpha.txt", check=lambda rows: "This session" not in "\n".join(rows))
    t.send(" a")
    t.wait("AI connections")
    t.send("local model\r")
    t.wait("Local server", "Test model")
    t.send("model\r")
    t.wait("Model ID")
    t.send("synthetic\r")
    t.wait("Model · synthetic")
    t.send("save & use\r")
    t.wait("Generate from Git index", "synthetic")
    t.send("\r")
    t.wait("Review action", "Git index only", "127.0.0.1", "synthetic")
    t.send(esc)
    t.wait("alpha.txt", check=lambda rows: "Review action" not in "\n".join(rows))
    require(all(secret.encode() not in path.read_bytes() for path in profile.glob("*.json")),
            "Session API key appeared in saved state")
    print("OK AI settings, masked session key, local model, cancelled index review")


def exercise(t, profile, head, unchanged):
    t.wait("Trust and open")
    yes = key(89, 21, 89, 16)
    esc = key(27, 1, 27)
    t.send(yes)
    t.wait("FORKROCK", "alpha.txt", "disk-change", "[x] ")
    clipboard_smoke(t, profile, head)
    unchanged()
    print("OK clipboard cancel, Tab and Enter, exact text and preserved view")
    settings_smoke(t, profile, esc)
    unchanged()
    print("OK Ctrl+P, theme cancel and save, settings scope and inheritance")
    t.send(paste("sq") + "2")
    t.wait("Commits", "fixture-tip")
    t.send("\x1b[<0;5;3M\x1b[<0;5;3m")
    t.wait("disk-change")
    t.send("\x1b[<0;51;6M\x1b[<32;67;6M")
    t.wait("alpha.txt", check=lambda r: r[3][65:67] == "┐┌")
    t.resize(86, 22)
    t.wait("alpha.txt", check=lambda r: len(r) == 22 and "┐┌" not in r[3])
    t.send("\x1b[<0;70;21m")
    t.resize(132, 35)
    t.wait("disk-change", check=lambda r: len(r) == 35 and r[3][49:51] == "┐┌")
    print("OK normal-mode paste, mouse and resize")
    t.send(" palpha.txt" + key(51, 4, 35, 16) + "L42\r")
    t.wait("file alpha.txt", "42 change-42")
    t.send(" b")
    line_42 = "42 " + head[:10]
    t.wait("blame alpha.txt", line_42)
    t.send("\x1b[H")
    # A short commit ID can end in "42". Verify the first row and make
    # sure the previous record has scrolled out of view.
    t.wait("blame alpha.txt", check=lambda r: "alpha.txt:1 │ disk-change" in r[4]
           and line_42 not in "\n".join(r))
    t.send(key(79, 24, 15, 8))
    t.wait("file alpha.txt", "42 change-42")
    t.send(esc)
    t.wait("disk-change")
    print("OK file, Blame, Home, Ctrl+O and Esc")
    t.send("c")
    t.wait("Commit message")
    message = "Intro\n\n:commit text Привет🌊\nY"
    # Read back the saved text. Win32 screen cells and UTF-16 code units
    # don't have a one-to-one mapping for the emoji in this draft.
    t.send(paste(message) + esc)
    t.wait("Draft saved")
    drafts = [text for p in profile.glob("*.json")
              for text in json.loads(p.read_bytes()).get("draft", {}).values()]
    require(drafts == [message], f"Paste changed the draft: {drafts!r}")
    t.send("s")
    t.wait("Review action", "stage")
    t.send(paste("Y") + esc + "3")
    t.wait("Current", "New branch")
    t.send("4")
    t.wait("Checkouts")
    t.send("5")
    t.wait("5 Stashes", "New stash", "Apply, Pop")
    t.send(";")
    t.wait("Find a regression · Bisect")
    t.send("bisect\r")
    t.wait("Bisect", "good", "bad", "skip", "cleanup")
    unchanged()
    print("OK multi-line commit draft and pasted Y in a confirmation")
    t.send("1")
    t.wait("disk-change")
    t.send("s")
    t.wait("Review action", "stage")
    t.send(yes)
    t.wait("Index updated")
    ai_smoke(t, profile, esc)
    t.send("q")
    t.exited()


def verify(program):
    helper = runpy.run_path(str(here.with_name("installed_test.py")))
    program = Path(program).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="fr-conpty-") as name:
        base = Path(name).resolve()
        repo = base / "Project A"
        repo.mkdir()
        env = helper["environment"](base)
        env["TERM"] = "xterm-256color"

        def git(*args):
            return subprocess.check_output(["git", "--no-optional-locks", *args], cwd=repo,
                                           env=env, timeout=15).strip()

        git("init", "--template=", "-q", "-b", "main")
        alpha = repo / "alpha.txt"
        alpha.write_bytes("\r\n".join("change-42" if i == 42 else f"line-{i:03d}"
                                      for i in range(1, 110)).encode())
        git("add", "alpha.txt")
        git("commit", "-qm", "fixture-tip")
        changed = alpha.read_bytes().replace(b"line-001", b"disk-change")
        alpha.write_bytes(changed)
        head = git("rev-parse", "HEAD")
        index = (repo / ".git/index").read_bytes()

        def unchanged():
            require(git("rev-parse", "HEAD") == head and index == (repo / ".git/index").read_bytes()
                    and alpha.read_bytes() == changed, "Unexpected Git write")

        t = Terminal(base / "trust", repo, env, program)
        try:
            t.wait("Trust and open")
            t.send(paste("Y") + "n")
            t.exited()
            require(not (base / "profile/projects.json").exists(), "Pasted Y granted trust")
            print("OK pasted Y rejected on the trust prompt")
        finally:
            t.close()

        helper["run"](program, "--trust", "project", "tool", "clipboard", sys.executable,
                      "-I", here, "--clipboard", base / "profile/clipboard.bin", cwd=repo, env=env)
        t = Terminal(base / "app", repo, env, program)
        try:
            exercise(t, base / "profile", head.decode(), unchanged)
        finally:
            t.close()
        require(git("rev-parse", "HEAD") == head and git("show", ":alpha.txt") == changed
                and alpha.read_bytes() == changed, "Shift+Y did not stage the exact file")
        print("OK deliberate Shift+Y, HEAD, CRLF, index and console restoration")


if __name__ == "__main__":
    if sys.argv[1] == "--shell":
        shell(Path(sys.argv[2]), sys.argv[3])
    elif sys.argv[1] == "--clipboard":
        mode = native("GetConsoleMode", BOOL, HANDLE, PTR)
        for stream in (sys.stdout, sys.stderr):
            require(not mode(msvcrt.get_osfhandle(stream.fileno()), c.byref(DWORD())),
                    "Clipboard output can reach the console")
        require("FORKROCK" in "\n".join(screen()), "Copy suspended the application screen")
        Path(sys.argv[2]).write_bytes(sys.stdin.buffer.read())
    else:
        verify(sys.argv[1])
