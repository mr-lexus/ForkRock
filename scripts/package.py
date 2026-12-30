"""Package ForkRock, verify the release set and generate its Homebrew formulae."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import re
import runpy
import struct
import subprocess
import tarfile
import tempfile
import zipfile

DIST = Path("target/dist")
RUNNERS = {
    "x86_64-pc-windows-msvc": "windows-2025",
    "aarch64-pc-windows-msvc": "windows-11-arm",
    "x86_64-unknown-linux-gnu": "ubuntu-24.04",
    "aarch64-unknown-linux-gnu": "ubuntu-24.04-arm",
    "x86_64-apple-darwin": "macos-15-intel",
    "aarch64-apple-darwin": "macos-26",
}
APPLE_BETA = "1.3.0-beta.2"


def release_targets(version):
    return ("aarch64-apple-darwin",) if version == APPLE_BETA else tuple(RUNNERS)


def ci_outputs():
    """Choose runners before starting any build. Other versions keep the full matrix."""
    import tomllib
    with Path("Cargo.toml").open("rb") as file:
        version = tomllib.load(file)["package"]["version"]
    include = [{"runner": RUNNERS[t], "target": t} for t in release_targets(version)]
    print("matrix=" + json.dumps({"include": include}))
    print("apple_beta=" + json.dumps(version == APPLE_BETA))


def run(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True, timeout=60).strip()


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def executable(target):
    return "forkrock.exe" if "windows" in target else "forkrock"


def filename(target, version):
    suffix = "zip" if "windows" in target else "tar.gz"
    return f"forkrock-v{version}-{target}.{suffix}"


def check_architecture(binary, target):
    """Match the PE, ELF or Mach-O machine field, not just the runner label."""
    arm = target.startswith("aarch64")
    if "windows" in target:
        pe = struct.unpack_from("<I", binary, 0x3C)[0]
        require(binary[:2] == b"MZ" and binary[pe:pe+4] == b"PE\0\0", "Invalid PE")
        actual = struct.unpack_from("<H", binary, pe + 4)[0]
        expected = 0xAA64 if arm else 0x8664
    elif "linux" in target:
        require(binary[:6] == b"\x7fELF\x02\x01", "Expected little-endian ELF64")
        actual = struct.unpack_from("<H", binary, 18)[0]
        expected = 183 if arm else 62
    else:
        require(binary[:4] == b"\xcf\xfa\xed\xfe", "Expected little-endian Mach-O 64")
        actual = struct.unpack_from("<I", binary, 4)[0]
        expected = 0x0100000C if arm else 0x01000007
    require(actual == expected, f"Wrong CPU for {target}")


def documents(revision):
    names = ["README.md", "LICENSE", "THIRD_PARTY_NOTICES.md"]
    for name in ("NOTICE", "NOTICE.md", "THIRD_PARTY_LICENSES.md"):
        if Path(name).is_file():
            names.append(name)
    files = {name: Path(name).read_bytes() for name in names}
    # Keep the quick start useful when unpacked outside the source checkout.
    prefix = f"](https://github.com/mr-lexus/ForkRock/blob/{revision}/docs/"
    files["README.md"] = files["README.md"].replace(b"](docs/", prefix.encode("ascii"))
    return files


def verify(archive, target, version, revision):
    """Read only allowlisted plain files. Never unpack arbitrary paths or links."""
    exe = executable(target)
    docs = documents(revision)
    expected = sorted([*docs, exe, "BUILD.txt"])
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as z:
            require(sorted(z.namelist()) == expected, f"Wrong files in {archive}")
            for item in z.infolist():
                require((item.external_attr >> 16) & 0o170000 != 0o120000, "Unexpected symlink")
            files = {name: z.read(name) for name in expected}
    else:
        with tarfile.open(archive, "r:gz") as t:
            require(sorted(t.getnames()) == expected, f"Wrong files in {archive}")
            require(all(x.isfile() for x in t), "Unexpected tar entry")
            require(t.getmember(exe).mode == 0o755, "Missing executable permission")
            files = {name: t.extractfile(name).read() for name in expected}
    for name, body in docs.items():
        require(files[name] == body, f"{archive}: {name} differs from checkout")
    build = json.loads(files["BUILD.txt"])
    require((build["target"], build["version"], build["revision"]) == (target, version, revision),
            f"Wrong target, version or commit in {archive}")
    check_architecture(files[exe], target)
    return files[exe]


def pack(target, version, revision):
    exe = executable(target)
    files = documents(revision)
    files[exe] = (Path("target") / target / "release" / exe).read_bytes()
    if os.environ.get("GITHUB_ACTIONS"):
        for root in (Path.home(), Path.cwd()):
            for path in (str(root), root.as_posix()):
                require(path.encode() not in files[exe], "Runner path embedded in executable")
    info = {
        "target": target,
        "revision": revision,
        "version": version,
        "rust": run("rustc", "--version"),
        "git": run("git", "--version"),
        "os": platform.platform(),
        "run": os.environ.get("GITHUB_RUN_ID"),
    }
    files["BUILD.txt"] = (json.dumps(info, indent=2) + "\n").encode()
    DIST.mkdir(parents=True, exist_ok=True)
    path = DIST / filename(target, version)
    if "windows" in target:
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as z:
            for name, data in files.items():
                z.writestr(name, data)
    else:
        with tarfile.open(path, "w:gz") as t:
            for name, data in files.items():
                item = tarfile.TarInfo(name)
                item.size = len(data)
                item.mode = 0o755 if name == exe else 0o644
                t.addfile(item, io.BytesIO(data))

    binary = verify(path, target, version, revision)
    with tempfile.TemporaryDirectory(prefix="ForkRock проверка ") as folder:
        program = Path(folder) / exe
        program.write_bytes(binary)
        program.chmod(0o755)
        actual = run(program, "--version", cwd=folder)
        require(actual == f"forkrock {version}", f"Version mismatch: {actual}")
        require(run(program, "--help", cwd=folder), "No help output")
        print(run(program, "--diagnose", cwd=folder))
        install_test = runpy.run_path(str(Path(__file__).with_name("installed_test.py")))
        install_test["verify_install"](program, version)
        if "windows" in target:
            console_test = runpy.run_path(str(Path(__file__).with_name("conpty_test.py")))
            console_test["verify"](program)
    print(path, info)


def verified_digests(version, revision, targets):
    archives = {filename(t, version): t for t in targets}
    found = {f.name for f in DIST.iterdir() if f.name != "SHA256SUMS"}
    require(found == set(archives), f"Unexpected or missing archives: {found ^ set(archives)}")
    digests = {}
    for name, target in sorted(archives.items()):
        path = DIST / name
        require(path.is_file() and not path.is_symlink(), "Invalid archive path")
        verify(path, target, version, revision)
        digests[target] = hashlib.sha256(path.read_bytes()).hexdigest()
    return digests


def manifest(version, digests):
    rows = [f"{digest}  {filename(target, version)}\n" for target, digest in digests.items()]
    return "".join(rows).encode("ascii")


def checksums(version, revision):
    digests = verified_digests(version, revision, release_targets(version))
    (DIST / "SHA256SUMS").write_bytes(manifest(version, digests))


def formula(version, revision, check):
    """Generate both Homebrew commands from the same verified stable release."""
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version), "Expected a stable version")
    digests = verified_digests(version, revision, RUNNERS)
    sums = DIST / "SHA256SUMS"
    require(not sums.is_symlink() and sums.read_bytes() == manifest(version, digests),
            "SHA256SUMS does not match the six verified archives")
    homepage = "https://github.com/mr-lexus/ForkRock"
    urls = {t: f"{homepage}/releases/download/v{version}/{filename(t, version)}" for t in digests}
    lines = [
        "class Forkrock < Formula",
        '  desc "Terminal Git client for reviewing changes across worktrees"',
        f'  homepage "{homepage}"',
        '  license "Apache-2.0"',
        "",
        '  depends_on "git"',
    ]
    for system, triple in (("macos", "apple-darwin"), ("linux", "unknown-linux-gnu")):
        lines += ["", f"  on_{system} do"]
        for arch, cpu in (("arm", "aarch64"), ("intel", "x86_64")):
            target = f"{cpu}-{triple}"
            if arch == "intel":
                lines.append("")
            lines += [f"    on_{arch} do", f'      url "{urls[target]}"',
                      f'      sha256 "{digests[target]}"', "    end"]
        lines.append("  end")
    lines += [
        "",
        "  def install",
        '    bin.install "forkrock"',
        '    doc.install "LICENSE", "THIRD_PARTY_NOTICES.md", "README.md", "BUILD.txt"',
        "  end",
        "",
        "  test do",
        '    assert_equal "forkrock #{version}", shell_output("#{bin}/forkrock --version").strip',
        '    assert_match "bisect start", shell_output("#{bin}/forkrock --help")',
        '    assert_match "git version", shell_output("#{bin}/forkrock --diagnose")',
        "  end",
        "end",
    ]
    apple = "aarch64-apple-darwin"
    beta = [
        "class ForkrockBeta < Formula",
        '  desc "Terminal Git client with a separate beta profile on Apple Silicon"',
        f'  homepage "{homepage}"',
        f'  url "{urls[apple]}"',
        f'  sha256 "{digests[apple]}"',
        '  license "Apache-2.0"',
        "",
        "  depends_on arch: :arm64",
        '  depends_on "git"',
        "  depends_on macos: :sequoia",
        "",
        "  def install",
        '    libexec.install "forkrock"',
        '    state = "${FORKROCK_STATE_DIR:-$HOME/Library/Application Support/forkrock-beta}"',
        '    (bin/"forkrock-beta").write_env_script libexec/"forkrock", FORKROCK_STATE_DIR: state',
        '    doc.install "LICENSE", "THIRD_PARTY_NOTICES.md", "README.md", "BUILD.txt"',
        "  end",
        "",
        "  test do",
        '    assert_equal "forkrock #{version}", shell_output("#{bin}/forkrock-beta --version").strip',
        '    assert_match "bisect start", shell_output("#{bin}/forkrock-beta --help")',
        '    assert_match "git version", shell_output("#{bin}/forkrock-beta --diagnose")',
        "  end",
        "end",
    ]
    contents = {name: ("\n".join(body) + "\n").encode("ascii")
                for name, body in (("forkrock.rb", lines), ("forkrock-beta.rb", beta))}
    if check is not None:
        require(check.name in contents and not check.is_symlink() and check.is_file()
                and check.read_bytes() == contents[check.name],
                f"Formula does not match release files: {check}")
        print(f"Verified {check}")
        return
    directory = DIST.parent / "Formula"
    directory.mkdir(parents=True, exist_ok=True)
    for name, data in contents.items():
        path = directory / name
        path.write_bytes(data)
        print(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("ci", help="Print GitHub Actions outputs for this version")
    commands.add_parser("pack").add_argument("target", choices=sorted(RUNNERS))
    commands.add_parser("checksums")
    brew = commands.add_parser("formula", help="Generate both stable and beta files in target/Formula")
    brew.add_argument("--check", type=Path, help="Verify forkrock.rb or forkrock-beta.rb instead")
    args = parser.parse_args()
    if args.command == "ci":
        ci_outputs()
        return
    revision = run("git", "rev-parse", "--verify", "HEAD")
    require(os.environ.get("GITHUB_SHA", revision) == revision, "Wrong Git revision")
    if os.environ.get("GITHUB_ACTIONS"):
        require(not run("git", "status", "--porcelain"), "Source changed during build")
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version=1", "--no-deps"))
    version = next(p["version"] for p in metadata["packages"] if p["name"] == "forkrock")
    if args.command == "pack":
        pack(args.target, version, revision)
    elif args.command == "formula":
        formula(version, revision, args.check)
    else:
        checksums(version, revision)


if __name__ == "__main__":
    main()
