# ForkRock

**English** / [Русский](docs/user/README.md) · [Interactive terminal](https://mr-lexus.github.io/ForkRock/) · [Install](#install) · [Manual](#manual) · [Release notes](docs/release-notes.md)

ForkRock is a terminal Git client written in Rust. Review one file in a commit, compare two branches, or prepare a partial commit across staged and unstaged changes. ForkRock runs the Git executable in your `PATH`.

**[ForkRock 1.3.0](https://github.com/mr-lexus/ForkRock/releases/tag/v1.3.0)** is the stable release. Browse repositories, switch between trusted checkouts and review expanded diff lines with syntax highlighting.

- Use the same letter keys for shortcuts on English and Russian keyboard layouts. Search and text fields keep the characters you type.
- Press `F3` to search branches. Press `Tab` to reach **New branch** and **Actions** separately from the results.
- In a diff, drag across text or double-click a word. Press `y`, review the selection and confirm to copy it without line numbers.
- Open `:themes` and use `←` / `→` to filter 26 themes by **All**, **Light** or **Dark**.
- Press `F8` to [connect an AI provider](docs/en/ai.md) and request a commit message. ForkRock asks before sending the staged patch.

![History in ForkRock 1.3.0-beta.1 with the branch graph, changed files and selected patch](docs/screenshots/beta-history.png)

*Press `2` for History. In a narrow window, press `Enter` to move from commit to file to patch and `Esc` to go back. [History in 1.2.0 on WSL2](docs/screenshots/history.png).*

## Install

**Stable 1.3.0** requires **Git 2.45 or newer**. Choose one of [six release archives](docs/en/install.md#choose-a-release-archive), [build from source](docs/en/install.md#build-from-source) or use Homebrew on macOS, Linux and WSL2. If you already use `mr-lexus/tap`, run `brew update` first.

```sh
brew install --formula mr-lexus/tap/forkrock
forkrock --diagnose
```

On Windows, download the x64 or ARM64 ZIP, [check its SHA-256](docs/en/install.md#windows-powershell), extract it and add the folder containing `forkrock.exe` to `PATH`. Inside WSL2 install the Linux build.

On **Apple Silicon with macOS 15+**, you can install the beta alongside stable. The Homebrew commands `forkrock` and `forkrock-beta` use the same 1.3.0 archive and SHA-256 checksum. They keep [separate profiles](docs/en/install.md#apple-silicon-beta) by default and share ChatGPT sign-in.

```sh
brew install --formula mr-lexus/tap/forkrock-beta
forkrock-beta --diagnose
```

## Open a project

1. Run `forkrock` in a checkout or any subdirectory, or pass a path such as `forkrock ~/src/atlas`. Outside Git, ForkRock shows **Repositories**.
2. To find a project on disk, select **Open local repository** in **Repositories**. Type a few letters and use `Tab` to complete a path. Press `F6` to search subfolders for repositories or `Esc` to stop the search.
3. Check the directory before pressing `Y` to trust it. Git filters and hooks can run programs as your user. ForkRock remembers this choice for the checkout. Use `:revoke-trust` to remove it.
4. To switch projects, press `F2` or click **F2 repos** in the bottom bar. Click a project or select it and press `Enter`. In the commit editor, `F2` saves your draft before opening the list.

![Searching subfolders for atl in ForkRock 1.3.0-beta.1 with a preview of atlas-web](docs/screenshots/beta-navigator.png)

If icons appear as squares, select a Nerd Font Mono in your terminal or enter `:icons plain` in ForkRock.

## Make a partial commit

1. Press `1`. In **For commit**, use `x` to toggle files. Review the initial selection. New files and previously staged changes need explicit selection. Press `m` only if you want to work directly with the Git index.
2. Press `c` and enter a summary. Long subjects wrap on screen. Click **Description** below the divider or press `Enter` twice to add details. Read **Commit** and **Remaining staged**, then check the final patch.
3. **Ctrl+S creates a local commit immediately.** Use `Esc` to keep a draft instead. Open `F4` separately to push.

![ForkRock 1.3.0-beta.1 showing the subject “Respect seasonal closures in trail search” and two lines of description](docs/screenshots/beta-commit.png)

In the [1.2.0 example on WSL2](docs/screenshots/commit.png), only `src/routes.rs` goes into the commit. The staged edit to `docs/search.md` stays in the index. The untracked `notes.md` stays on disk.

## Compare with develop

Press `F5` to fetch. Open **Branches** with `F6`, select `develop` and press `C`. Press `F7` to reopen the saved comparison. You can inspect another branch without checking it out.

![Two commits unique to feat/routes, three unique to develop, one of the two published](docs/screenshots/compare.png)

*Compare in ForkRock 1.2.0 on WSL2.*

| Readout | What it compares |
|---|---|
| `↑1 ↓1` in the toolbar | `feat/routes` and its upstream `origin/feat/routes` each have one commit the other lacks. |
| `Only in feat/routes · 2` and `Only in develop · 3` | The two selected local branches. Select a count to inspect those commits and their files. |
| `Published 1 of 2` | One of the two commits unique to `feat/routes` is reachable from its upstream. |

Remote data reflects the last fetch. [Automatic fetch](docs/en/sync.md) is opt-in per remote. Comparing with `develop` leaves the upstream unchanged.

## Finish a merge

Choose **Merge preview** first. Check the source and destination, then review the proposed operation before confirming. If Git stops at a conflict, ForkRock opens **Resolve**. Press `F4` to return to it.

![Resolve with the current filter and incoming sort shown side by side](docs/screenshots/resolve.png)

*Resolve in ForkRock 1.2.0 on WSL2.*

One side filters closed trails. The other sorts by distance. To keep both behaviors, use `e` to edit the result and `m` to mark it resolved. Simply appending both blocks may produce invalid code. Press `Enter`, review the result and confirm with `Y`. Inspect the index with `i` before continuing with `c`. See [conflicts](docs/en/conflicts.md) for rebase, deletion and abort cases.

## Keys

| Keys | Action |
|---|---|
| `1` / `2` / `3` / `4` / `5` | Changes / History / Branches / Worktrees / Stashes |
| `Ctrl+P` / `F9` / `:themes` | Command palette / main menu / theme preview |
| `Ctrl` + click / `Shift` + click / `Ctrl+A` | Highlight files / range / filtered list. Right-click for group actions. |
| `Ctrl+↑/↓` or `Ctrl+K/J` | Previous / next change in a diff |
| `Ctrl+←/→` or `Ctrl+H/L` | Focus the panel on the left / right |
| `F2` / `F3` | Projects / quick branch switch |
| `F4` / `F5` | Sync or Resolve / Fetch. In Resolve, `F5` reloads and discards unapplied choices. |
| `F6` / `F7` | Branches / Compare. In the directory browser, `F6` searches subfolders. |
| `F8` / `Space a` | AI connections and commit suggestions |
| `Ctrl+W`, then `<` or `>` | Resize the list. You can also drag its divider. |
| `j` `k` / `Tab` / `Ctrl+O` | Move / switch pane / go back |
| `;` or `F10` / `?` / `q` | Actions / help / quit |

## Manual

| # | Task |
|---|---|
| 01 | [Install, verify SHA-256, upgrade or remove](docs/en/install.md) |
| 02 | [Keys, mouse, split diffs and partial commits](docs/en/interface.md) |
| 03 | [Search commits, inspect ranges, trace a line with Blame](docs/en/history.md) |
| 04 | [Switch branches, carry edits or keep them in a stash](docs/en/branches.md) |
| 05 | [Fetch, upstreams, push and pull](docs/en/sync.md) |
| 06 | [Resolve blocks, check the index, continue or abort](docs/en/conflicts.md) |
| 07 | [Git operations, rebase, tags and recovery](docs/en/operations.md) |
| 08 | [Find repositories, switch worktrees, open an editor, shell or tmux](docs/en/projects.md) |
| 09 | [Review notes and changes since the last review](docs/en/review.md) |
| 10 | [Inspect images in the worktree, index or a commit](docs/en/images.md) |
| 11 | [Open a repository, branch, commit or PR/MR form](docs/en/links.md) |
| 12 | [Find a regression with a manual or automated test](docs/en/bisect.md) |
| 13 | [Optional commit suggestions, credentials and data sent](docs/en/ai.md) |
| 14 | [Restore Windows terminal input and cursor](docs/en/windows-recovery.md) |

## Build and test

Use Rust 1.88+, Cargo, CMake, a C/C++ toolchain and a linker. Run these commands from a checkout.

```sh
cargo build --locked --release
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

Start feature branches from `develop`. Use a release tag to build a specific version. [CI](https://github.com/mr-lexus/ForkRock/actions/workflows/ci.yml) packages x86_64 and ARM64 builds for Windows, macOS and Linux. Engineering notes in Russian cover [test fixtures](docs/testing.md), [terminal checks](docs/terminal.md) and [benchmarks](docs/performance.md).

[Apache License 2.0](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
