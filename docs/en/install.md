# Installation and upgrades

[ForkRock](../../README.md) · English / [Русский](../user/install.md)

ForkRock runs Git from `PATH`. It requires **Git 2.45 or newer**. Run `git --version` in the terminal you plan to use. In WSL2 install both the Linux build of ForkRock and the Linux version of Git inside your distribution.

## Homebrew

The [forkrock formula](https://github.com/mr-lexus/homebrew-tap/blob/main/Formula/forkrock.rb) installs **stable 1.3.0** on macOS, Linux and WSL2. If you already use `mr-lexus/tap`, run `brew update` first. For Windows or a manual install, [choose a release archive](#choose-a-release-archive).

```sh
brew install --formula mr-lexus/tap/forkrock
forkrock --diagnose
```

Look for `OK` and `forkrock 1.3.0` in the output. To upgrade, run `brew update` followed by `brew upgrade mr-lexus/tap/forkrock`. To remove ForkRock, run `brew uninstall mr-lexus/tap/forkrock`.

## Apple Silicon beta

On Apple Silicon with macOS 15 or later, the [forkrock-beta formula](https://github.com/mr-lexus/homebrew-tap/blob/main/Formula/forkrock-beta.rb) installs a second command alongside stable. Both formulas use the same 1.3.0 Apple Silicon archive URL and SHA-256 checksum.

### Install the beta with Homebrew

```sh
brew install --formula mr-lexus/tap/forkrock-beta
forkrock-beta --diagnose
```

Both commands report `forkrock 1.3.0`. Run `forkrock-beta ~/src/atlas` to use the beta profile.

| Homebrew command | Default profile on macOS |
|---|---|
| `forkrock` | `~/Library/Application Support/forkrock` |
| `forkrock-beta` | `~/Library/Application Support/forkrock-beta` |

An absolute path in `FORKROCK_STATE_DIR` takes precedence for either command. Setting it globally to one path makes both commands use that profile. [ChatGPT sign-in](ai.md) is always shared.

To upgrade, run `brew update` and then `brew upgrade mr-lexus/tap/forkrock-beta`. To remove only the beta, run `brew uninstall mr-lexus/tap/forkrock-beta`.

### Manual beta download

Download [forkrock-v1.3.0-aarch64-apple-darwin.tar.gz](https://github.com/mr-lexus/ForkRock/releases/download/v1.3.0/forkrock-v1.3.0-aarch64-apple-darwin.tar.gz) and [SHA256SUMS](https://github.com/mr-lexus/ForkRock/releases/download/v1.3.0/SHA256SUMS) into an empty directory. The manifest lists six files. Open a terminal there and check only the Apple Silicon entry.

```sh
archive=forkrock-v1.3.0-aarch64-apple-darwin.tar.gz
awk -v file="$archive" '$2 == file' SHA256SUMS | shasum -a 256 -c - &&
  mkdir forkrock-beta &&
  tar -xzf "$archive" -C forkrock-beta &&
  ./forkrock-beta/forkrock --diagnose
```

Check for `OK` and `forkrock 1.3.0`. The archive contains the plain `forkrock` binary. To keep the beta profile separate from stable, run it with an explicit directory.

```sh
FORKROCK_STATE_DIR="$HOME/Library/Application Support/forkrock-beta" ./forkrock-beta/forkrock
```

If macOS blocks the unsigned binary, see [compatibility and signatures](#compatibility-and-signatures).

## Build from source

Development requires Rust 1.88 or later, a linker, C/C++ build tools and CMake. On Windows choose the MSVC Rust toolchain and the C++ components of Visual Studio Build Tools. On macOS install Command Line Tools. On Linux use your distribution's development tools.

```sh
git clone --branch v1.3.0 --depth 1 https://github.com/mr-lexus/ForkRock.git
cd ForkRock
cargo install --locked --path .
forkrock --diagnose
```

Cargo installs the command as `forkrock`. To test the release without installing it, run `cargo run --locked -- --diagnose` after `cd ForkRock`.

Cargo usually installs binaries in `~/.cargo/bin` (`$HOME\.cargo\bin` in PowerShell). If the command is missing, check `PATH` and open a new terminal.

## Choose a release archive

The six archives below are for [stable 1.3.0](https://github.com/mr-lexus/ForkRock/releases/tag/v1.3.0).

| System | x86_64 (Intel or AMD) | ARM64 |
|---|---|---|
| Windows | `x86_64-pc-windows-msvc.zip` | `aarch64-pc-windows-msvc.zip` |
| macOS | `x86_64-apple-darwin.tar.gz` | `aarch64-apple-darwin.tar.gz` |
| Linux with glibc and WSL2 | `x86_64-unknown-linux-gnu.tar.gz` | `aarch64-unknown-linux-gnu.tar.gz` |

Each filename begins with `forkrock-v1.3.0-` followed by the suffix in the table. Check your architecture with `uname -m` on Linux or macOS and `[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture` in PowerShell. For WSL2 check inside Linux.

CI checks both Linux builds on glibc 2.39. Check your version with `getconf GNU_LIBC_VERSION`. For older systems, check the minimum version for your architecture in the release notes or [build from source](#build-from-source).

1. Download one archive and `SHA256SUMS` from the same release. Check the SHA-256 entry for that exact filename.
2. Extract into a fresh directory. Keep `LICENSE`, `THIRD_PARTY_NOTICES.md` and `BUILD.txt` alongside the program.
3. Run `--diagnose` from the new directory. Add that directory to your user `PATH`. To add it for one session, change into the trusted installation directory first. Use `$env:Path = "$PWD;$env:Path"` in PowerShell or `export PATH="$PWD:$PATH"` in Bash or Zsh.
4. Open a repository with `forkrock /path/to/project`. Quote paths containing spaces. See [terminal controls](interface.md) for the trust prompt and first commit.

### Windows PowerShell

Start in a fresh directory containing a single downloaded ZIP and `SHA256SUMS`.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $archives = @(Get-ChildItem -File -Filter 'forkrock-v*.zip')
    if ($archives.Count -ne 1) { throw "Expected one ForkRock ZIP" }
    $archive = $archives[0]
    $actual = (Get-FileHash -LiteralPath $archive.FullName -Algorithm SHA256).Hash
    $checksums = Get-Content -LiteralPath .\SHA256SUMS
    if ($checksums -notcontains "$actual  $($archive.Name)") { throw "SHA-256 mismatch" }
    Expand-Archive -LiteralPath $archive.FullName -DestinationPath .\forkrock-bin
    .\forkrock-bin\forkrock.exe --diagnose
}
```

### Linux and macOS

Start in a fresh directory containing a single downloaded archive and `SHA256SUMS`.

```sh
archive=$(echo forkrock-v*.tar.gz)
verify_forkrock_archive() {
  if command -v sha256sum >/dev/null; then
    sha256sum -c -
  else
    shasum -a 256 -c -
  fi
}
awk -v file="$archive" '$2 == file' SHA256SUMS | verify_forkrock_archive &&
  mkdir forkrock-bin &&
  tar -xzf "$archive" -C forkrock-bin &&
  ./forkrock-bin/forkrock --diagnose
```

If verification fails, stop. Keep system protections enabled.

### Compatibility and signatures

Windows builds lack an Authenticode signature. macOS builds lack Developer ID signing and Apple notarization. A checksum verifies the download against the published file. It cannot establish the publisher's identity. If the OS blocks execution, build from reviewed source or ask your administrator.

The macOS deployment target is 15.0. Linux releases target glibc and run through CI on Ubuntu 24.04. Build from source for musl or older glibc systems. CI covers specific operating system images. Compatibility with every OS release is unverified.

## Upgrade or uninstall

Finish active operations, save drafts and close ForkRock first. For a Cargo install, update the clone and repeat the install command. To remove the binary, run `cargo uninstall forkrock`. For a manual install, test the new version in another directory before changing `PATH`. To remove it, remove that path and the installation directory.

The user profile lives separately. Check `FORKROCK_STATE_DIR` if you set it. By default, ForkRock uses a `forkrock` directory under your account's state or local data directory. The [Homebrew beta](#apple-silicon-beta) uses `forkrock-beta`. Keep your profile until you finish bisect sessions and check recovery journals. It may contain source files and notes.

Before removing both installations, sign out with `forkrock ai logout chatgpt` or `forkrock-beta ai logout chatgpt`. Either command ends the **shared session**. Sign-in data lives under `forkrock/account` in your local application data directory, independent of `FORKROCK_STATE_DIR`. See [AI profiles](ai.md).

### If the profile won't open

When first writing a legacy profile, ForkRock preserves the original bytes in a sibling file with the `.before-v1` extension. If the process stops between creating the backup and replacing the profile, the next run checks the backup contents. ForkRock refuses to overwrite a corrupt profile or one with a newer schema.

Close all instances. Save the damaged file separately. Match the backup by the filename before the extension. Copy the backup to the original `.json` name and keep the backup itself. Restart, then check drafts, notes and `git status`. For a newer schema, install a compatible version of ForkRock.

## Troubleshooting

After a crash, open a fresh terminal tab and run `git status` before retrying. On Windows the [console recovery script](windows-recovery.md) must already be running with a live parent shell.

On Linux and WSL2, only when you are sure the shell is receiving input, type `stty sane && tput rmcup && reset` and press `Ctrl+J`. This restores standard terminal modes. If you saved your settings with `saved=$(stty -g)` before starting ForkRock, restore them with `stty "$saved"`.

- `forkrock --diagnose` reports the version, OS, CPU, interactive terminal status and Git version.
- To check which binaries run, use `Get-Command forkrock, git` on Windows. On Linux or macOS use `command -v forkrock` and `command -v git`.
- The interface needs interactive input and output. For scripts, consult `forkrock --help` and use individual commands.
- If a write fails, check `git status`, `forkrock worktrees` and `forkrock --trust op recovery` in a trusted repository. Leave locks owned by active Git processes in place.
