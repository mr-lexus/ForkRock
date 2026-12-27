# ForkRock

**English** / [Русский](docs/user/README.md) · [Interactive terminal](https://mr-lexus.github.io/ForkRock/) · [Downloads](https://github.com/mr-lexus/ForkRock/releases/latest) · [Manual](#manual)

ForkRock is a terminal Git client written in Rust. Review one file in a commit, compare two branches, or prepare a partial commit across staged and unstaged changes. ForkRock runs the Git executable in your `PATH`.

![History showing five commits, four files in the selected commit and the patch for src/routes.rs](docs/screenshots/history.png)

*ForkRock 1.2.0 in WSL2, using a sample repository and JetBrainsMono Nerd Font Mono. Press `2` for History. In a narrow window, press `Enter` to move from commit to file to patch and `Esc` to go back.*

## Install

You need **Git 2.45 or newer**. For macOS, Linux and WSL2, use [Homebrew](https://github.com/mr-lexus/homebrew-tap/blob/main/Formula/forkrock.rb).

```sh
brew install --formula mr-lexus/tap/forkrock
forkrock --diagnose
```

On Windows, download the [x64 or ARM64 ZIP](https://github.com/mr-lexus/ForkRock/releases/latest), check it against `SHA256SUMS`, extract it and add the folder containing `forkrock.exe` to `PATH`. Inside WSL2 install the Linux build. See [installation](docs/en/install.md) for all six native builds, checksums, requirements and upgrades.

Run `forkrock` inside a repository or pass a path, for example `forkrock ~/src/atlas`. Check the directory before pressing `Y`. Repository configuration, hooks and filters may execute code as your user.

If icons appear as squares, select a Nerd Font Mono in your terminal or enter `:icons plain` in ForkRock.

## Make a partial commit

1. Press `1`. In **For commit**, use `x` to toggle files. Review the initial selection. New files and previously staged changes need explicit selection. Press `m` only if you want to work directly with the Git index.
2. Press `c` and enter a summary. Read **Commit** and **Remaining staged**, then check the final patch.
3. **Ctrl+S creates a local commit immediately.** Use `Esc` to keep a draft instead. Open `F4` separately to push.

![Commit preview with src/routes.rs selected, docs/search.md left staged and notes.md excluded](docs/screenshots/commit.png)

Here only `src/routes.rs` goes into the commit. The staged edit to `docs/search.md` stays in the index. The untracked `notes.md` stays on disk.

## Compare with develop

Press `F5` to fetch. Open **Branches** with `F6`, select `develop` and press `C`. Press `F7` to reopen the saved comparison. You can inspect another branch without checking it out.

![Two commits unique to feat/routes, three unique to develop, one of the two published](docs/screenshots/compare.png)

| Readout | What it compares |
|---|---|
| `↑1 ↓1` in the toolbar | `feat/routes` and its upstream `origin/feat/routes` each have one commit the other lacks. |
| `Only in feat/routes · 2` and `Only in develop · 3` | The two selected local branches. Select a count to inspect those commits and their files. |
| `Published 1 of 2` | One of the two commits unique to `feat/routes` is reachable from its upstream. |

Remote data reflects the last fetch. [Automatic fetch](docs/en/sync.md) is opt-in per remote. Comparing with `develop` leaves the upstream unchanged.

## Finish a merge

Choose **Merge preview** first. Check the source and destination, then review the proposed operation before confirming. If Git stops at a conflict, ForkRock opens **Resolve**. Press `F4` to return to it.

![Resolve with the current filter and incoming sort shown side by side](docs/screenshots/resolve.png)

One side filters closed trails. The other sorts by distance. To keep both behaviors, use `e` to edit the result and `m` to mark it resolved. Simply appending both blocks may produce invalid code. Press `Enter`, review the result and confirm with `Y`. Inspect the index with `i` before continuing with `c`. See [conflicts](docs/en/conflicts.md) for rebase, deletion and abort cases.

## Keys

| Keys | Action |
|---|---|
| `1` / `2` / `3` / `4` / `5` | Changes / History / Branches / Worktrees / Stashes |
| `Ctrl` + click / `Shift` + click / `Ctrl+A` | Highlight files / range / filtered list. Right-click for group actions. |
| `Ctrl+↑/↓` or `Ctrl+K/J` | Previous / next change in a diff |
| `Ctrl+←/→` or `Ctrl+H/L` | Focus the panel on the left / right |
| `F2` / `F3` | Projects / quick branch switch |
| `F4` / `F5` | Sync or Resolve / Fetch. In Resolve, `F5` reloads and discards unapplied choices. |
| `F6` / `F7` | Branches / Compare |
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
| 08 | [Projects, worktrees, editor, shell and tmux](docs/en/projects.md) |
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

Start feature branches from `develop`. Stable releases ship from `main`. [CI](https://github.com/mr-lexus/ForkRock/actions/workflows/ci.yml) builds x86_64 and ARM64 on Windows, macOS and Linux. Engineering notes in Russian cover [test fixtures](docs/testing.md), [terminal checks](docs/terminal.md) and [benchmarks](docs/performance.md).

[Apache License 2.0](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
