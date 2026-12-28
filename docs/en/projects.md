# Projects and external tools

[ForkRock](../../README.md) · English / [Русский](../user/projects.md)

Use `F2` to switch repositories and `4` to switch worktrees in the current repository. Each registered directory has a stable number in `projects.json`, next to your ForkRock profiles. Linked worktrees can have separate entries. A project can be empty or have no remote.

## Switch projects

Run `forkrock` from the checkout root or any subdirectory. ForkRock opens that project after checking trust. Outside a repository, it shows **Repositories**. An invalid explicit path produces an error.

1. Press `F2`, click the project name at the top or **F2 repos** at the bottom, or enter `:repos`. In the commit editor, `F2` first saves the draft for the original checkout and branch.
2. Type part of a name, alias, or path. Click a project once or select it with the arrow keys and press `Enter`.
3. If prompted for trust, check the path. Git filters and hooks can run programs with your permissions. At startup, click **Trust and open** or press `Y`, `y`, Cyrillic `Н` or `н`. The startup prompt ignores `Enter`. When switching projects, you can also press `Enter` or click **Enter/Y Open**. Press `Esc` to cancel.

ForkRock remembers your approval for this checkout. The next time you open it, ForkRock skips the prompt. Choose **Repository → Revoke saved trust** or enter `:revoke-trust` to ask again on the next open. Your current session stays active. Git operation confirmations and the CLI `--trust` flag remain separate.

### Find a repository on disk

Select **Open local repository…** in the project list to browse folders alongside the current checkout. When you start outside a repository, browsing starts in your current directory. Use **File → Add local repository…** to register a project without switching to it or granting trust.

![Directory picker showing atlas-web and its contents in ForkRock 1.3.0-beta.1](../screenshots/beta-navigator.png)

*ForkRock 1.3.0-beta.1 · Press `F6` and type `atl` to find matching repositories in subfolders. The right pane previews `atlas-web`.*

| Action | How |
| --- | --- |
| Find a folder | Type part of the name or a sequence of letters. For example, `frk` matches `ForkRock`. Use `~/` for your home directory or `../` to go up. Paste paths with spaces without quotes. |
| Complete a path | Select a suggestion with `↑` or `↓` and press `Tab`. |
| Open or add a repository | Click a row marked **git** or press `Enter`. A regular folder opens in the browser. |
| Look inside | Select a row with `↑` or `↓`, then press `→`. You can also click **→** at the end of a row to enter a folder, including a repository. |
| Go up or home | Click **Parent** or **Home**. With an empty input, `Backspace` goes up one level. |
| Find repositories in subfolders | Press `F6` or click **Find Git**. Search starts in the displayed directory and runs in the background. Press `Esc` to stop it and restore the folder list. Press `Esc` again to close the browser. |

To initialize a repository, select **New project** and enter an absolute path to a new directory under an existing parent. Confirm creation, then confirm opening the directory.

### Switch linked worktrees

Select **Worktrees** to see the checkouts of the current repository. To switch branches within one checkout, use the [branch menu](operations.md#branches-tags-and-remotes).

![Worktrees lists three checkouts. The selected atlas checkout is on feat/routes with one staged file, one unstaged file and one new file.](../screenshots/worktrees.png)

Press `4` to open this view. In the example, `atlas` has changes in the index, on disk, and in a new file (`1/1/1`). The `integration` worktree is clean (`0/0/0`). Check the path and branch before pressing `Enter` to switch. Press `Space W` to return to the previous worktree.

## Register and find a project

Run these commands from a trusted repository. To select a different repository, put `--repo PATH` before `--trust`.

```sh
forkrock --trust project add
forkrock --trust project add "../another project"
forkrock --trust project list
forkrock --trust project list "project"
```

The first command registers the current checkout. The second registers an existing repository at the supplied path. The last two commands list all projects and filter them by name, alias, or path.

In ForkRock, enter `:projects` and then `:open 2`. Replace `2` with the number in your list. You can also use `:open ALIAS` or `:open PATH`. If two directories share a name, use the number or the full path.

```sh
forkrock --trust project alias 2 backend
forkrock --trust project pin backend
forkrock --trust project unpin 2
forkrock --trust project alias 2
```

Pinned entries appear first, marked with `*`. The last command removes the alias. Inside ForkRock, use the same subcommands after `:project`.

### If a directory moved

Verify the new location. From another accessible repository, run `forkrock --trust project relocate 2 "/new path"`. This updates the registry and keeps the number, alias, and pin. ForkRock will ask for trust again. The directory and Git metadata stay where they are. If you moved a linked worktree by hand, check `git worktree list` first and repair the Git links if necessary.

Use `forkrock --trust project forget 2` to remove the entry. Files, commits, and the profile remain on disk. Registering the directory again assigns a new number.

## Open files and directories

Paths below start at the selected worktree root. The file or directory must exist. ForkRock rejects `..` components, symlinks at the end of the path, destinations outside the worktree, and Git metadata.

| Command in ForkRock | Result |
| --- | --- |
| `:project edit "src/my file.rs" 19` | Open line 19 in the editor. Omit the number to open the file normally. |
| `:project files` | Open the worktree root in the file manager. Add a directory to open it instead. |
| `:project shell src` | Start a shell in `src`. Type `exit` to return. |
| `:project page README.md` | Open the file in the pager. |
| `:project copy "done"` | Send the text to the clipboard program on standard input. |
| `:project tmux` | List panes and their working directories in the current tmux session. |
| `:project tmux %3` | Switch to pane `%3` if its current directory matches the worktree root. |
| `:project tmux new` | Start a new tmux window at the worktree root. |

The same tools work from the command line, for example `forkrock --trust project shell src`. Over SSH, programs run on the remote host. If the desktop or clipboard is unavailable there, use a terminal editor and your terminal's copy controls.

## Configure tools

Tool settings apply to all your projects. Choose one of the two editor commands below. Each setting replaces the previous one for that tool. The last command restores the default editor.

```sh
forkrock --trust project tools
forkrock --trust project tool editor nvim '+{line}' '{path}'
forkrock --trust project tool editor code --wait --goto '{path}:{line}'
forkrock --trust project tool pager less
forkrock --trust project tool clipboard wl-copy
forkrock --trust project tool editor
```

The available tool names are `editor`, `files`, `shell`, `pager`, and `clipboard`. The `{path}` placeholder expands to the full path. Line numbers in `{line}` start at 1. If you omit `{path}`, ForkRock appends the path as a separate argument for the editor, pager, or file manager.

Tools run with your permissions. Use a trusted executable outside the selected worktree. ForkRock searches only absolute directories in `PATH`. On Windows, use a native `.exe`. Arguments are passed separately. Avoid inserting paths into code evaluated by a shell. Keep secrets out of arguments because ForkRock stores settings in plain text.

For a graphical editor, enable its wait option if available. After editing, return to **Changes** and inspect the index before committing.
