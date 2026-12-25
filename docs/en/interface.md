# Terminal controls

[ForkRock](../../README.md) · English / [Русский](../user/interface.md)

Run `forkrock` inside a repository or pass a directory path. Check the project and its linked worktrees before pressing uppercase `Y` to trust them for this session. Git settings, filters and hooks can run programs with your permissions. Press `Esc` to exit without opening the project.

Click the project name in the top bar or press `F2`. Click the branch name or press `F3` to switch branches. Press `F4` for the full sync menu. Type to filter menus. Press `Enter` or click a row to choose an item. `Esc` closes the menu.

![Changes showing the index, disk and untracked counters and the patch for src/routes.rs](../screenshots/changes.png)

*`I 1` counts one staged file, `D 1` one tracked file with unstaged edits and `? 1` one untracked file. Only `src/routes.rs` is checked for this commit.*

A file with both staged and unstaged edits counts in both layers. The bottom lines show available actions and errors from the last command.

## Main menu

Click a heading or use `F9` or `Space m`. All six headings fit at 72 columns and 18 rows. In smaller panes, click **Menu ▾**. Use `←` and `→` to change sections, `↑` and `↓` to choose an item and `Enter` to run it. Type to filter or press `Esc` to return. `F10` and `;` open contextual actions.

- **File** opens, adds, creates and clones repositories. For a clone, supply a trusted URL without credentials and a new absolute destination. Quote paths containing spaces.
- **Edit** follows the active pane. While typing, press `F9` to copy, paste or clear text. `Ctrl+A` selects the field contents.
- **View** changes tabs, diff mode, pane zoom and pane widths. Use the terminal for font size and full screen.
- **Repository** provides sync, worktrees, external tools and remote settings. **Remove from list** only removes the bookmark.
- **Branch** manages branches. Choose a target and review the forecast for Merge, Squash or Rebase. **Preview pull request** opens a local comparison. Review the URL before opening PR and Issue forms in a browser.
- **Help** contains shortcuts, guides and diagnostics.

### Discard changes

Open **Branch → Discard all changes…** and review the paths. This includes staged changes, including newly staged files. **Untracked files** starts unchecked each time. Enable it only if you intend to delete untracked files. Ignored files stay on disk.

Select **Review discard**, check the list and press `Y` to proceed or `Esc` to cancel. ForkRock saves a recovery copy and rechecks the files before changing them. For manual recovery, use `:recovery ID`, extract with `:extract ID DEST` to a new directory and read `journal.txt`.

## Branches, history and remotes

1. For [Fetch](sync.md), press `F5` or choose **Fetch once** from the `▾` menu at the top right. Both work even when the button shows **Push** or **Pull**. The `↑` and `↓` counters compare the current branch with its upstream. Click a number to see those commits.
2. Open [Branches](branches.md) with `F6`. Select a branch. Press `H` for its history or `C` to compare. `F7` reopens the saved comparison.
3. In [History](history.md), select a commit, then a file. At 120 columns or more, both lists and the patch are visible together. In a narrow window, press `Enter` to go deeper or `Esc` to go back.
4. A conflict opens [Resolve](conflicts.md). Press `F4` to return to it. Check the result before applying it, then review the index with `i`.

## Icons and terminal width

Choose a font marked **Nerd Font Mono** in your terminal settings. For example, in Windows Terminal select `JetBrainsMono Nerd Font Mono` for the Ubuntu profile you use with WSL. For SSH sessions, configure the font on the device displaying the terminal.

Wide panes show full status labels. When a long path needs more room, ForkRock uses Git status codes. `M` means modified, `A` added, `D` deleted, `R` renamed and `?` untracked. An `I` by the status indicates staged changes.

Use `:icons plain` to keep text labels across sessions or `:icons nerd` to restore icons. For one run in WSL use `FORKROCK_ICONS=plain forkrock`. In plain mode `[x]` means fully selected, `[-]` partially selected and `[ ]` unchecked.

## Create a commit

1. Open `1 Changes`. On first opening a branch and worktree in **For commit** mode, ForkRock checks modified tracked files that have no staged changes. Choose new files and staged edits yourself.
2. Click a row to inspect the patch. Click the checkbox or press `x` to toggle selection. `X` selects or clears all listed files. Filtering with `/` keeps selections outside the list.
3. Press `c` or click **Summary**. Type the subject, then press `Enter` twice before the description. Arrow keys move the cursor, `Ctrl+U` clears the field and `Esc` saves a draft. Use `:drafts` to view saved variants.
4. Check the author, branch, **Commit** list and final patch. **Remaining staged** lists edits that will stay in the index. Scroll the preview with the wheel or `PageUp` and `PageDown`.
5. **Press `Ctrl+S` or click Commit to … in the editor to create the local commit.** This is the confirmation. There is no separate `Y` prompt. Use the button if your terminal intercepts `Ctrl+S`.

![Commit preview for feat/routes with one file to commit and one to leave staged](../screenshots/commit.png)

*The draft changes `src/routes.rs`. After the commit, `docs/search.md` will remain staged and `notes.md` will stay untracked.*

If a file changes before the commit, check the message, return to Changes and reopen the draft. If Git has already created a commit, check History and `:recovery` before retrying. A Git hook can change the final patch.

If another program switches branches while you type, ForkRock saves the draft for the original branch and closes the form. Switch back and press `c` to resume.

### Choose what the checkboxes control

Press `m` or click the control above the file list to switch modes. Switching modes leaves the index unchanged.

| Mode | What a checkbox changes | What the commit records |
|---|---|---|
| `For commit` | Your selection for this branch and worktree in the current ForkRock session | Only selected edits |
| `Git index` | Runs `stage` or `unstage` after review | The entire index, including edits staged in other programs |

For example, after `git add README.md`, select only `src/main.rs` in **For commit**. After you commit, `README.md` stays staged. For the same commit in **Git index**, clear the checkbox for `README.md` first. Its edits stay on disk.

If you edit a staged file again, **Git index** shows a partial checkbox and `1/2`. This counts layers, independent of how many lines changed. In **For commit**, press `;` or right-click the file. **Select only staged changes** takes the index version. **Select only disk changes** takes the edits on top of it. If Git cannot separate edits on the same line, choose the staged version or the whole file.

In the commit form, **Mixed · Index → Disk** shows edits made after staging. **Final commit** shows the resulting patch. Choosing the whole file uses the latest version on disk.

**`:commit "Fix parser"` with an explicit message and the CLI operation `op commit` use the entire index.** They ignore the private selection.

## Switch worktrees

1. Press `3` or `Space w`. Type `/` and part of the path, then press `Enter`. `*` marks the active worktree, `L` a locked worktree and `!` a stale entry.
2. Select a row with `j` and `k`. Check the full path, branch and edits. Press `Tab` for details in a narrow window.
3. Press `Enter` to switch. ForkRock changes the active directory and preserves the previous worktree's branch and edits. Press `Space W` to return. Writes are temporarily unavailable during the status refresh.
4. Select a worktree and use `:alias backend` to distinguish similar names. `:pin` keeps it near the top. Use `:projects` and `:open 2` to open a different project.

See [worktree creation and hunk transfers](operations.md) and [external editor setup](projects.md).

## Select part of a file

1. Open `1 Changes` and press `d` until **Disk** appears. Disk compares the index with the working file. **Index** compares `HEAD` with the index. **Total** compares `HEAD` with the file on disk.
2. Press `D` to toggle unified and split diffs. For a wide patch, press `Tab` to focus the details, then `Ctrl+W z` to zoom. Narrow panes use unified diffs.
3. In **For commit**, click a changed line's checkbox or line number. Drag along that column to check or clear a range. With the keyboard, use `Tab`, the arrows and `p`. Other checkmarks stay in place. For a replacement, select both the removal `−` and addition `+`. Each side of a split diff is independent.
4. Repeat for other fragments. Press `c` and review the final patch. In either mode, use `s` on **Disk** to stage or `u` on **Index** to unstage explicitly. Review the operation. Confirm with `Y` or cancel with `Esc`.

Some file conversions, renames and binary changes require a whole-file operation. Keep focus on the list for the entire file. When another client is active, check the current state before retrying a failed write. Press `Ctrl+R` or enter `:recovery`.

Press `]c` to jump to a hunk and `x` to select it. Use `v`, movement keys and `x` for a range. The first hunk or range selected with `x` narrows a whole-file selection. If the file or index changes after selecting lines, refresh with `Ctrl+R` and review the selection again.

In Changes, history and branch comparisons, the bright background highlights changed words and punctuation across replacement blocks. Rewrapping and indentation receive less emphasis. Large blocks retain ordinary line colors. Highlighting preserves the original patch lines.

## Trace a line

Press `Space` and the next key in sequence.

1. Press `Space p`, enter `src/lib.rs#L42` and confirm. For an open file, enter `:42`. Visible line numbers start at one.
2. Press `Space b` for Blame. Select a line and press `Enter` to open the commit. `:parent 2` opens a merge's second parent. `Space g` opens the graph.
3. Press `Ctrl+O` until you return to the file. Press `v`, select some lines and use `Space l` for their history. `Space h` shows file versions. For local files the timeline starts at `HEAD`.
4. Open `2 History`. Press `Space /` and enter `path:src/ diff:"parse"` to search history. A plain `/` in a list filters loaded rows. `:more` loads another 1,000 commits in ordinary history.
5. Use `:save parser` to name the query and `:load parser` to run it again. `:privacy` toggles recent-query storage. Turning it off clears the recent list. `:clear-searches` clears both recent and named queries.

See [search syntax](history.md), [bisect](bisect.md) and [local review](review.md).

## Keyboard and mouse reference

Press `:` and start typing a command. Select a suggestion with the arrows and press `Tab` to complete it. Clicking a suggestion also fills the command field. Check the arguments and press `Enter`. Repository writes require confirmation. In the commit editor, clicking the commit button or pressing `Ctrl+S` confirms the write.

| Action | Controls |
|---|---|
| Move between list and details | `Tab` or click the pane |
| Select a tab | `1` Changes, `2` History, `F6` Branches, `3` Worktrees or click a tab |
| Scroll or jump to the beginning or end | `j`, `k`, `PageUp`, `PageDown`, `Home`, `End`, mouse wheel |
| Move ten lines down or up | `10j`, `10k` |
| Pan a long line in the detail pane | `h`, `l` or arrow keys |
| Move to the start or end of the current line | `0`, `$` |
| Move to the next or previous word | `w`, `b` |
| Copy a line or selection without numbers | `y`, then confirm with `Y` |
| Find text | `/`, then `n` and `N` |
| Go back or forward | `Ctrl+O` to go back, `Ctrl+I` or `Space →` to go forward |
| Resize panes | Drag the divider or press `Ctrl+W`, then `<` or `>` |
| Reset pane width | `Ctrl+W =` or `:layout reset` |
| Open commands or help | `:`, `?` |
| Open the actions menu | **Actions** at the top right, right-click, `F10` or `;` |
| Locate the commit that introduced a regression | **Actions → Find a regression · Bisect** or `4` |
| Switch theme or toggle mouse capture | `:theme`, `:mouse` |
| Remap a key in normal mode | `:map J j`, `:keys`, `:unmap J` |
| Interrupt a task or dismiss a confirmation | `Esc` |
| Quit in normal mode | `q` |

When typing a multi-digit count, enter the second digit within 180 ms of the first. `Esc` cancels an incomplete sequence. In a text pane, `v` starts a line selection. Before copying, check the text and the external `clipboard` program in the confirmation dialog. In Bisect, `b` always means the bug reproduced.

Quote paths containing spaces, for example `:file 'src/a b.rs' HEAD`. Forward slashes are convenient on Windows. Use `:op compare` to compare worktrees and `:compare` to compare historical versions. `Esc` saves text in the commit editor and requests cancellation during a test run.

tmux may intercept some shortcuts. If your terminal sends `Tab` for `Ctrl+I`, use `Space →`. The minimum terminal size is 40×10. Side-by-side lists and details need at least 98 columns.
