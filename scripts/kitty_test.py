"""Verify the packaged TUI and actual Kitty pixels inside a private Linux Xvfb."""
import argparse
import os
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile
import time
import zlib

common = runpy.run_path(str(Path(__file__).with_name("terminal_test.py")))
require = common["require"]


def fixture():
    """Opaque magenta square. Its colour is absent from both terminal themes."""
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    header = struct.pack(">IIBBBBB", 200, 200, 8, 2, 0, 0, 0)
    pixels = (b"\0" + b"\xff\0\xff" * 200) * 200
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


def exercise(home, repo, env, multiplex):
    mode = "tmux" if multiplex else "direct"
    socket = home / f"{mode}.sock"
    address = f"unix:{socket}"
    terminal = ["kitty", "--config", "NONE", "--listen-on", address]
    for option in ("allow_remote_control=socket-only", "linux_display_server=x11",
                   "update_check_interval=0", "remember_window_size=no",
                   "initial_window_width=132c", "initial_window_height=35c", "font_size=11"):
        terminal.extend(["-o", option])
    pane = [sys.executable, "-I", str(home / "pane.py")]
    config = home / "tmux.conf"
    tmux = ["tmux", "-L", "fr", "-f", str(config)]
    if multiplex:
        config.write_text("set -g status off\nset -g allow-passthrough on\n"
                          "set -as terminal-features ',xterm-kitty:RGB'\n", encoding="ascii")
        pane = [*tmux, "new-session", "-s", "test", *pane]

    def run(*cmd, data=b"", check=True):
        return subprocess.run(cmd, input=data, cwd=repo, env=env, timeout=8,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=check)

    def send(keys):
        out = run("kitten", "@", "--to", address, "send-text", "--stdin",
                  "--bracketed-paste=disable", data=keys.encode(), check=False)
        require(out.returncode == 0, out.stderr.decode(errors="replace"))

    def pixels(diagnostic=False):
        # Use the private X server explicitly. XWD depth and row packing vary
        # across servers and cannot be inferred from the requested screen mode.
        from PIL import ImageGrab
        with ImageGrab.grab(xdisplay=env["DISPLAY"]) as screen:
            require(screen.size == (1600, 1000), f"Unexpected Xvfb screen: {screen.size}")
            colors = screen.getcolors(65536)
            require(colors is not None, "Unexpected number of colours on isolated display")
            if diagnostic:
                print("Screen colour counts", sorted(colors, reverse=True)[:12], flush=True)
                if os.environ.get("GITHUB_ACTIONS") == "true":
                    screen.save("target/kitty-failure.png")
            return sum(count for count, rgb in colors if rgb[:3] == (255, 0, 255))

    def wait(*markers, absent=None):
        deadline = time.monotonic() + 18
        screen = ""
        while time.monotonic() < deadline:
            require(process.poll() is None, f"Kitty exited early ({mode})")
            if socket.exists():
                result = run("kitten", "@", "--to", address, "get-text", check=False)
                screen = (result.stdout or result.stderr).decode(errors="replace")
                if (result.returncode == 0 and all(m in screen for m in markers)
                        and (absent is None or absent not in screen)):
                    print("OK", mode, *markers, flush=True)
                    return
            time.sleep(0.1)
        raise RuntimeError(f"{mode}: expected {markers}, saw {screen[:900]!r}")

    def color(visible):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            count = pixels()
            if (count > 10000 if visible else count < 100):
                print("OK", mode, "magenta pixels", count, flush=True)
                return
            time.sleep(0.15)
        pixels(diagnostic=True)
        result = run("kitten", "@", "--to", address, "get-text", check=False)
        raise RuntimeError(f"{mode}: unexpected magenta pixel count {count}: {result.stdout[:600]!r}")

    def options():
        return run(*tmux, "show-options", "-Apv", "-t", "test", "allow-passthrough").stdout.strip()

    process = subprocess.Popen([*terminal, *pane], cwd=repo, env=env, stdin=subprocess.DEVNULL)
    try:
        wait("FORKROCK", "alpha.txt", "disk-change")
        if multiplex:
            require(options() == b"on", "tmux passthrough not enabled on fixture")
        color(False)
        send(":image test.png\r")
        wait("Kitty", "Press Enter")
        color(True)
        send("p")
        wait("Pixels", "p graphics", "▀")
        send("p")
        wait("Kitty", "p pixels")
        color(True)
        send("\r")
        wait("Viewer closed.")
        color(False)
        message = "готово ForkRock " + mode
        send(f':project copy "{message}"\r')
        wait("Copy to clipboard", "Clipboard tool · system default", message, "Y Copy", "Esc Cancel")
        send("Y")
        wait("Copied to clipboard", "alpha.txt", "disk-change", absent="Copy to clipboard")
        require(run("xclip", "-selection", "clipboard", "-o").stdout == message.encode(),
                "Clipboard mismatch")
        send("2")
        wait("Commits", "fixture-tip", "Changed files", "1 binary")
        send("\rj")
        wait("Image i", "test.png")
        color(True)
        text = run("kitten", "@", "--to", address, "get-text").stdout
        require("▀".encode() not in text, "Inline preview fell back to blocks")
        send("k")
        wait("alpha.txt", "initial")
        color(False)
        send("q")
        wait("ORIGINAL_SCREEN", "FORKROCK_EXIT 0", "TERMIOS_RESTORED True")
        if multiplex:
            require(options() == b"on", "ForkRock changed tmux passthrough")
    finally:
        if multiplex:
            run(*tmux, "kill-server", check=False)
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(timeout=6)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=6)


def smoke(args, home):
    common["install"](args, home)
    # Keep the test independent of external image converters.
    for tool in ("chafa", "magick", "convert", "identify"):
        stub = home / "bin" / tool
        stub.write_text("#!/bin/sh\nexit 127\n", encoding="ascii")
        stub.chmod(0o755)
    repo = home / "repo"
    repo.mkdir()
    runtime = home / "run"
    runtime.mkdir(mode=0o700)
    env = {
        "HOME": str(home), "PATH": f"{home}/bin:{os.environ['PATH']}",
        "FORKROCK_STATE_DIR": str(home / "state"), "TMUX_TMPDIR": str(home),
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_ALLOW_PROTOCOL": "file", "GIT_TERMINAL_PROMPT": "0",
        "LANG": "C.UTF-8", "SHELL": "/bin/sh", "XDG_RUNTIME_DIR": str(runtime),
        "DBUS_SESSION_BUS_ADDRESS": "unix:path=/nonexistent",
        "DISPLAY": os.environ["DISPLAY"], "XAUTHORITY": os.environ["XAUTHORITY"],
        "LIBGL_ALWAYS_SOFTWARE": "1", "GALLIUM_DRIVER": "llvmpipe",
    }

    def git(*args):
        return subprocess.check_output(["git", "--no-optional-locks", *args], cwd=repo,
                                       env=env, timeout=10)

    (home / "pane.py").write_text(common["PANE"], encoding="ascii")
    alpha = repo / "alpha.txt"
    image = repo / "test.png"
    image.write_bytes(fixture())
    alpha.write_text("initial\n", encoding="ascii")
    git("init", "--template=", "-q", "-b", "main")
    git("add", "alpha.txt", "test.png")
    git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "fixture-tip")
    alpha.write_text("disk-change\n", encoding="ascii")

    def snapshot():
        return (git("rev-parse", "HEAD"), (repo / ".git/index").read_bytes(),
                alpha.read_bytes(), image.read_bytes(), git("status", "--porcelain"))

    before = snapshot()
    for multiplex in (False, True):
        exercise(home, repo, env, multiplex)
        require(snapshot() == before, "Kitty session changed HEAD, index or files")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive")
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--run")
    args = parser.parse_args()
    require(sys.platform == "linux" and os.environ.get("DISPLAY", "").startswith(":")
            and "xvfb-run." in os.environ.get("XAUTHORITY", ""),
            "Run in an isolated xvfb-run display, not a desktop session")
    with tempfile.TemporaryDirectory(prefix="fr-kitty-", dir="/tmp") as directory:
        smoke(args, Path(directory))


if __name__ == "__main__":
    main()
