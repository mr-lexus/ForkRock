"""Verify the two Homebrew formulae offline with a synthetic six-target release."""
from contextlib import chdir
import hashlib
import io
import json
from pathlib import Path
import runpy
import struct
import tarfile
import tempfile
import unittest
import zipfile

package = runpy.run_path(str(Path(__file__).with_name("package.py")))
VERSION = "1.3.0"
REVISION = "1" * 40
DIST = package["DIST"]
STABLE = Path("target/Formula/forkrock.rb")
BETA = Path("target/Formula/forkrock-beta.rb")


def fixture(target):
    """Only the machine headers are needed. No fixture is ever executed."""
    arm = target.startswith("aarch64")
    if "windows" in target:
        return b"MZ" + bytes(58) + struct.pack("<I4sH", 64, b"PE\0\0", 0xAA64 if arm else 0x8664)
    if "linux" in target:
        return b"\x7fELF\x02\x01" + bytes(12) + struct.pack("<H", 183 if arm else 62)
    return b"\xcf\xfa\xed\xfe" + struct.pack("<I", 0x0100000C if arm else 0x01000007)


class Formulae(unittest.TestCase):
    def setUp(self):
        Path("target").mkdir(exist_ok=True)
        folder = self.enterContext(tempfile.TemporaryDirectory(dir=Path("target").resolve()))
        self.enterContext(chdir(folder))
        DIST.mkdir(parents=True)
        for doc in ("README.md", "LICENSE", "THIRD_PARTY_NOTICES.md"):
            Path(doc).write_text(doc, encoding="ascii")
        for target in package["RUNNERS"]:
            archive = DIST / package["filename"](target, VERSION)
            files = package["documents"](REVISION)
            files[package["executable"](target)] = fixture(target)
            files["BUILD.txt"] = json.dumps(dict(target=target, version=VERSION, revision=REVISION)).encode()
            if archive.suffix == ".zip":
                with zipfile.ZipFile(archive, "w") as z:
                    for name, data in files.items():
                        z.writestr(name, data)
            else:
                with tarfile.open(archive, "w:gz") as t:
                    for name, data in files.items():
                        info = tarfile.TarInfo(name)
                        info.size = len(data)
                        info.mode = 0o755 if name == "forkrock" else 0o644
                        t.addfile(info, io.BytesIO(data))
        package["checksums"](VERSION, REVISION)

    def test_share_one_apple_archive_and_verify_each_formula(self):
        package["formula"](VERSION, REVISION, None)
        self.assertEqual(len(list(DIST.iterdir())), 7)  # Six archives and SHA256SUMS.
        apple = DIST / "forkrock-v1.3.0-aarch64-apple-darwin.tar.gz"
        sha = hashlib.sha256(apple.read_bytes()).hexdigest()
        for file, count in ((STABLE, 4), (BETA, 1)):
            body = file.read_text(encoding="ascii")
            self.assertEqual(body.count('url "'), count)
            self.assertIn(f'/releases/download/v{VERSION}/{apple.name}"', body)
            self.assertIn(f'sha256 "{sha}"', body)
            package["formula"](VERSION, REVISION, file)
            file.write_bytes(body.replace(sha, "0" * 64).encode())
            with self.assertRaisesRegex(SystemExit, "Formula does not match"):
                package["formula"](VERSION, REVISION, file)

    def test_reject_stale_or_extra_release_files(self):
        with self.assertRaisesRegex(SystemExit, "stable version"):
            package["formula"]("1.3.0-beta.2", REVISION, None)
        (DIST / "SHA256SUMS").write_bytes(b"stale")
        with self.assertRaisesRegex(SystemExit, "SHA256SUMS"):
            package["formula"](VERSION, REVISION, None)
        (DIST / "extra-beta.tar.gz").touch()
        with self.assertRaisesRegex(SystemExit, "Unexpected or missing"):
            package["formula"](VERSION, REVISION, None)
        self.assertFalse(STABLE.parent.exists())


if __name__ == "__main__":
    unittest.main()
