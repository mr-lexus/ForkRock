"""Reproduce THIRD_PARTY_NOTICES.md offline after cargo fetch --locked (Python 3.11+)."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib
import zlib

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "THIRD_PARTY_NOTICES.md"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
TARGETS = [
    f"{arch}-{system}"
    for system in ("pc-windows-msvc", "unknown-linux-gnu", "apple-darwin")
    for arch in ("x86_64", "aarch64")
]
NOTICES = re.compile(
    r"(?:licen[cs]es?|unlicen[cs]e|copying|notices?|copyright|attributions?|patents?|"
    r"authors|credits|acknowledg[e]?ments|third[-_]party)(?:[._-].*)?", re.I
)
# These particular archives do not ship a LICENSE file. Their manifests offer
# Apache-2.0 as a standalone choice. Never silently extend this to new versions.
SHARED_APACHE = {
    "jni-0.22.5", "jni-macros-0.22.5", "jni-sys-macros-0.4.1",
    "objc2-core-foundation-0.3.2", "objc2-core-services-0.3.2",
    "r-efi-5.3.0", "r-efi-7.2.0", "rustls-platform-verifier-android-0.2.0",
    "winapi-i686-pc-windows-gnu-0.4.0", "winapi-x86_64-pc-windows-gnu-0.4.0",
}
MPL_SOURCE = {"option-ext-0.2.0": {"Cargo.toml.orig", "src/lib.rs", "src/impl.rs"}}
MARKERS = {
    "MIT": "permission is hereby granted",
    "Apache-2.0": "end of terms and conditions",
    "ISC": "permission to use, copy, modify",
    "BSD-3-Clause": "redistribution and use in source",
    "Unicode-3.0": "unicode license",
    "Zlib": "this software is provided",
    "CC0-1.0": "cc0 1.0",
    "MPL-2.0": "mozilla public license version 2.0",
    "CDLA-Permissive-2.0": "community data license agreement",
}


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def metadata(*options):
    result = subprocess.run(
        ["cargo", "metadata", "--offline", "--locked", "--format-version=1", *options],
        cwd=ROOT, stdout=subprocess.PIPE, timeout=120
    )
    require(result.returncode == 0, "Check Cargo.lock and run cargo fetch --locked")
    data = json.loads(result.stdout)
    return {
        (p["name"], p["version"], p["source"]): p for p in data["packages"]
        if p["id"] != data["resolve"]["root"]
    }


def inventory():
    with (ROOT / "Cargo.lock").open("rb") as file:
        locked = tomllib.load(file)["package"]
    packages = metadata()
    sums = {}
    for p in locked:
        if "source" not in p and p["name"] == "forkrock":
            continue
        require(p.get("source") == REGISTRY, f"Review non-crates.io package {p['name']}")
        sums[p["name"], p["version"], REGISTRY] = p["checksum"]
    require(sums.keys() == packages.keys(), "Cargo.lock differs from cargo metadata")
    union = set()
    for target in TARGETS:
        dependencies = metadata("--filter-platform", target).keys()
        require(dependencies and dependencies <= sums.keys(), f"Unexpected graph for {target}")
        union.update(dependencies)
        print(f"{target}: {len(dependencies)} dependencies")
    print(f"Matrix union: {len(union)}, locked: {len(sums)}")
    return [(packages[key], sums[key]) for key in sorted(sums)]


def normalize(raw):
    lines = raw.decode("utf-8-sig").splitlines()
    return "\n".join(line.rstrip() for line in lines).strip("\n")


def two_face_notices(raw):
    # two_face::acknowledgement::listing stores two zlib-compressed bincode
    # vectors (syntaxes, themes). Each record is a u32 enum and two strings.
    stream = zlib.decompressobj()
    data = io.BytesIO(stream.decompress(raw, 2**20))
    require(stream.eof and not stream.unused_data, "Invalid two-face archive")

    def read(size):
        require(size <= 2**20, "Oversized two-face field")
        value = data.read(size)
        require(len(value) == size, "Incomplete two-face archive")
        return value

    def number():
        return int.from_bytes(read(8), "little")

    entries = []
    for group in ("Syntaxes", "Themes"):
        entries.append(group)
        count = number()
        require(count > 0, f"Missing two-face {group}")
        for _ in range(count):
            read(4)
            body = normalize(read(number()))
            path = normalize(read(number()))
            require(body.strip() and path.strip(), "Empty two-face notice")
            entries.extend([path, body])
    require(not data.read(1), "Unexpected two-face data")
    return "\n\n".join(entries)


def documents(package, checksum, crate):
    # Read the checksum-verified archive without extraction. This avoids
    # collecting local files from the build directory or following symlinks.
    directory = Path(package["manifest_path"]).parent
    path = directory.parents[2] / "cache" / directory.parent.name / f"{crate}.crate"
    require(path.is_file(), f"{crate}: expected the Cargo registry archive")
    raw = path.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == checksum, f"{crate}: invalid checksum")
    required = MPL_SOURCE.get(crate, set()).copy()
    if package["license_file"]:
        required.add(package["license_file"])
    files = {}
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
        for item in archive:
            name = item.name.removeprefix(crate + "/")
            if name not in required and not NOTICES.fullmatch(name.split("/")[-1]):
                continue
            require(item.isfile() and item.size <= 2**20 and name not in files
                    and item.name == crate + "/" + name and ".." not in name.split("/")
                    and re.fullmatch(r"[a-zA-Z0-9_./-]+", name), f"{crate}: invalid entry")
            raw_file = archive.extractfile(item).read()
            if package["name"] == "two-face" and name == "generated/acknowledgements_full.bin":
                body = two_face_notices(raw_file)
            else:
                body = normalize(raw_file)
            require(body.strip() and "\0" not in body, f"{crate}: empty or binary {name}")
            files[name] = body
    require(required <= files.keys(), f"{crate}: missing declared license or source")
    return files


def validate(crate, license_id, files, declared=None):
    # Check for recognisable text for each required clause in the current
    # lockfile. Unsupported compound expressions must be reviewed manually.
    clauses = re.sub(r"\s*/\s*", " OR ", license_id).split(" AND ")
    if crate in SHARED_APACHE:
        require(len(clauses) == 1 and "Apache-2.0" in clauses[0].split(" OR "),
                f"{crate}: shared license no longer applicable")
        apache = (ROOT / "LICENSE").read_bytes().replace(b"\r\n", b"\n")
        require(hashlib.sha256(apache).hexdigest() ==
                "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4",
                "Review the shared Apache-2.0 license text")
        files["Apache-2.0 (ForkRock LICENSE)"] = normalize(apache)
    # A vendored subdirectory's license or an author list cannot stand in for
    # the package's own text. Ignore short pointers such as "MIT OR Apache-2.0".
    primary = [
        " ".join(body.lower().split()) for name, body in files.items()
        if len(body) >= 500 and (name == declared or name == "Apache-2.0 (ForkRock LICENSE)"
                                or ("/" not in name and re.match(r"(un)?licen[cs]e|copying", name, re.I)))
    ]
    for clause in clauses:
        if clause.startswith("(") and clause.endswith(")"):
            clause = clause[1:-1]
        choices = clause.split(" OR ")
        require(not re.search(r"[()]", clause) and (len(clauses) == 1 or len(choices) == 1
                or f"({clause})" in license_id), f"{crate}: review {license_id}")
        require(any(MARKERS[key] in body for key in choices if key in MARKERS for body in primary),
                f"{crate}: missing text for {clause}")
        if "MPL-2.0" in choices:
            require(crate in MPL_SOURCE, f"{crate}: review MPL source distribution")


def render():
    rows, sources, texts = [], [], {}
    for package, checksum in inventory():
        name, version = package["name"], package["version"]
        crate, license_id = f"{name}-{version}", package["license"]
        require(re.fullmatch(r"[a-zA-Z0-9_.+-]+", crate) and license_id
                and re.fullmatch(r"[a-zA-Z0-9_.()+ /-]+", license_id), f"{crate}: review manifest")
        files = documents(package, checksum, crate)
        validate(crate, license_id, files, package["license_file"])
        links = []
        for filename, body in sorted(files.items()):
            key = hashlib.sha256(body.encode()).hexdigest()[:16]
            require(texts.setdefault(key, body) == body, "Duplicate text ID")
            links.append(f"[`{filename}`](#text-{key})")
        url = f"https://static.crates.io/crates/{name}/{crate}.crate"
        rows.append(f"| [{name} {version}]({url}) | `{license_id}` | {', '.join(links)} |")
        if crate in MPL_SOURCE:
            sources.append(
                f"Исходники [{crate}]({url}) поставляются под MPL-2.0. "
                f"SHA-256 архива `{checksum}`. В строке пакета доступны также манифест "
                "и все исходные файлы Rust для чтения без сети."
            )
    lines = [
        "# Лицензии сторонних компонентов ForkRock", "",
        f"В перечень входят все зависимости Cargo.lock ({len(rows)}), включая сборочные "
        "и платформенные. Состав отдельного бинарного файла может отличаться. "
        "Имя и версия ведут к исходному архиву crates.io. Имена файлов ведут к текстам ниже.",
        "",
        "Указаны выражения лицензий из манифестов. Для пакетов с пометкой "
        "`Apache-2.0 (ForkRock LICENSE)` выбран разрешённый вариант Apache-2.0. "
        "Архивы этих версий не содержат отдельного файла лицензии. "
        "Полный стандартный текст взят из файла LICENSE в корне ForkRock.",
        "", *sources, "",
        "## Как обновить и проверить перечень", "",
        "Из корня репозитория запустите команды с Cargo и Python 3.11 или новее. "
        "В Windows можно использовать `python` вместо `python3`. "
        "Для проверки существующего файла пропустите вторую команду.", "",
        "```sh", "cargo fetch --locked", "python3 -I scripts/licenses.py",
        "python3 -I scripts/licenses.py --check", "```", "",
        "Генератор работает без сети со стандартным кешем crates.io. "
        "Он сверяет Cargo.lock с cargo metadata и проверяет графы для шести целей "
        "Windows MSVC, Linux GNU и macOS на x86_64 и aarch64. "
        "Он проверяет SHA-256 архивов и ищет файлы лицензий, уведомлений и авторства, "
        "включая вложенные. Одинаковые тексты объединены после нормализации "
        "переносов строк и удаления концевых пробелов.", "",
        "После обновления зависимостей просмотрите изменения вручную. "
        "Поиск по именам файлов и фрагментам текста не выявляет все уведомления "
        "в исходном коде и не проверяет юридическую совместимость лицензий. "
        "Инструменты сборки, системные библиотеки и внешние программы "
        "за пределами Cargo.lock не входят в перечень.", "",
        "## Пакеты", "", "| Исходники | Лицензия | Файлы |",
        "| --- | --- | --- |", *rows, "", "## Тексты", "",
    ]
    for key, body in sorted(texts.items()):
        fence = "`" * max(3, max(map(len, re.findall(r"`+", body)), default=0) + 1)
        lines += [f"### text-{key}", "", fence + "text", body, fence, ""]
    return "\n".join(lines).encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Check without writing")
    args = parser.parse_args()
    data = render()
    require(not OUTPUT.is_symlink(), "Refusing to follow an output symlink")
    if args.check:
        require(OUTPUT.is_file() and OUTPUT.read_bytes() == data,
                f"{OUTPUT.name} is missing or stale. Run scripts/licenses.py")
        print(f"Verified {OUTPUT.name}")
    else:
        OUTPUT.write_bytes(data)
        print(f"Wrote {OUTPUT.name}")


if __name__ == "__main__":
    main()
