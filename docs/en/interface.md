# Terminal controls

[ForkRock](../../README.md) · English / [Русский](../user/interface.md)

Run `forkrock` in the project root or any subdirectory. Outside Git, it opens the [repository menu](projects.md). On first open, review the project and its linked worktrees. Git settings, filters and hooks can run programs with your permissions. Press `y` or `Y` (Cyrillic `н` or `Н`) to remember trust for this checkout, or `Esc` to cancel. Use `:revoke-trust` to remove that permission.

The bottom bar changes with the active view. Click **Ctrl+P palette**, **F9 menu** or **F2 repos** to run the displayed command. Narrow windows show fewer shortcuts. If clicks select terminal text, enter `:mouse` to toggle mouse capture for this session.

Click the project name in the top bar or press `F2`. Click the branch name or press `F3` to switch branches. Press `F4` for the full sync menu. Type to filter menus. Press `Enter` or click a row to choose an item. `Esc` closes the menu.

**Branches** searches branch names only. The list groups the current, recent and remaining local branches. Press `Enter` to switch. Use **+ New branch** to create a branch, **Actions** for other commands and `F6` for the full list including remotes.

In **Branches**, **Repositories** and **Ignore rules**, press `Tab` to focus the buttons. Choose one with the arrow keys and press `Enter`. Press `Esc` in **Actions** to return to the search results.

Shortcuts work by key position in English and Russian layouts. For example, `j` and `о` move down, while `Space a` and `Space ф` invoke AI. Your `:map` bindings still apply. Text fields and searches keep the typed characters. Use Latin `Y` to confirm directly.

![Changes showing the index, disk and untracked counters and the patch for src/routes.rs](../screenshots/changes.png)

*`I 1` counts one staged file, `D 1` one tracked file with unstaged edits and `? 1` one untracked file. Only `src/routes.rs` is checked for this commit.*

A file with both staged and unstaged edits counts in both layers. The bottom lines show available actions and errors from the last command.

In **Review action** and **Copy to clipboard**, **Cancel** is selected first. Click a button or choose it with `←`, `→` or `Tab` and press `Enter`. Press `Y` to confirm directly or `Esc` to cancel. Scroll long previews with `↑`, `↓`, `Page Up`, `Page Down` or the mouse wheel.

## Main menu

Click a heading or use `F9` or `Space m`. All six headings fit at 72 columns and 18 rows. In smaller panes, click **Menu ▾**. Use `←` and `→` to change sections, `↑` and `↓` to choose an item and `Enter` to run it. Type to filter or press `Esc` to return. `F10` and `;` open contextual actions.

- **File** opens, adds, creates and clones repositories. For a clone, supply a trusted URL without credentials and a new absolute destination. Quote paths containing spaces.
- **Edit** follows the active pane. While typing, press `F9` to copy, paste or clear text. `Ctrl+A` selects the field contents.
- **View** changes tabs, diff mode, pane zoom and pane widths. Use the terminal for font size and full screen.
- **Repository** provides sync, worktrees, external tools and remote settings. **Remove from list** only removes the bookmark.
- **Branch** manages branches. Choose a target and review the forecast for Merge, Squash or Rebase. **Preview pull request** opens a local comparison. Review the URL before opening PR and Issue forms in a browser.
- **Help** contains shortcuts, guides and diagnostics.

### Command palette

In normal mode, press `Ctrl+P` to open the palette. You can also use `:palette` or **File → Command palette…**. The palette lists available menu commands and actions for the current selection.

Type part of a name, such as `clone`, select a row with the arrow keys and press `Enter`. Press `Esc` to close the palette. Git operations keep their usual checks and confirmations.

### Settings and themes

Choose **Open settings** in the palette, enter `:settings` or press `F9` and choose **File → Preferences…**. Type a setting name to filter the list. Open **Keyboard shortcuts** to change key bindings.

- Choose **Scope** or press `Tab` to switch between **Application** defaults and **Repository** overrides.
- An asterisk `*` marks settings that override application defaults for the repository and all linked worktrees. To restore a default, select the setting under **Repository** and press `Del`.
- If neither scope specifies a theme, ForkRock uses the light or dark mode from your previous profile.

To change themes quickly, choose **Change theme** in the palette or enter `:themes`. The title shows **Repository** if this repository has a theme override, otherwise **Application**. Press `Tab` to change the scope.

Type to filter by name. Use `↑` and `↓` to preview interface colors and syntax highlighting. The mouse wheel scrolls the list and keeps the current preview. Press `Enter` or click a theme to save it. Press `Esc` to restore the previous colors.

The 26 themes include 10 light and 16 dark palettes. Click **All**, **Light** or **Dark** or use `←` and `→` to filter while searching. Try Deep Tide, Amber Graphite or Plum Rose for a dark background, or Warm Paper, Glacier or Sage for a light one.

![Theme picker in ForkRock 1.3.0-beta.1](../screenshots/beta-themes.png)

*ForkRock 1.3.0-beta.1 · Preview a theme before saving it with `Enter`.*

### Help and command search

Press `?` or choose **Help → Help & shortcuts**. Each group pairs a key or command with its action. Hold `Shift` for capital letters.

- Switch topics with `←` and `→` or click a topic. Press `t` for a searchable list of topics, even in a narrow window.
- Press `/` and type a query such as `copy path`, `Shift+Y` or `cherry`. Search covers every topic. Press `Enter` to browse the results.
- Scroll with the mouse wheel, `↑` and `↓`, or `PgUp` and `PgDn`. Press `Esc` to leave search, then `Esc` again to return to the previous view. `Ctrl+O` goes straight back.

Use `:project`, `:link` or `:ai` without arguments to open the corresponding guide for projects and tools, browser links or AI suggestions.

### Highlight files and act on a group

Click a file name in **Changes**. Use `Ctrl` + click to toggle individual rows, `Shift` + click for a range or `Ctrl+A` for all files matching the filter, including off-screen rows. Highlighting leaves checkboxes and the Git index unchanged.

If the terminal takes `Shift` + click, use `Shift+↑/↓`. If tmux takes `Ctrl+A`, use **Select all files** in the menu. In a text field `Ctrl+A` selects text.

Right-click a highlighted file to keep the group. Right-click another file to select just that file. Right-click or press `;` to stage (`s`), unstage (`u`), copy relative paths (`Y`), stash, ignore or discard changes.

**Discard selected changes** restores the selected files to the last commit, including staged edits. New files including `??` are deleted after confirmation and backup. Review every path before pressing `Y`. Press `Esc` to cancel. The report shows how to extract your backup.

### Ignore rules

Choose **Ignore…** for new files and select an exact path, folder, extension or custom pattern. In a mixed selection, exact rules apply to untracked files only. Folder and extension rules may also match other files. Review the patterns and destination before saving.

- **Project** writes to the root `.gitignore`. You can commit these rules.
- **Local** writes to Git’s `info/exclude`, shared by linked worktrees on this machine.
- In **Settings → Git · Ignore rules**, switch files, add a pattern or select a rule to edit or remove it. Use `:why PATH` to see which rule matched.

**Ignore** leaves the index unchanged. For a tracked file, **Stop tracking and ignore…** keeps the file on disk and adds a project rule. If the file exists in the last commit, Git stages its removal. Committing the removal affects everyone using this repository.

### Discard changes

Open **Branch → Discard all changes…** and review the paths. This includes staged changes, including newly staged files. **Untracked files** starts unchecked each time. Enable it only if you intend to delete untracked files. Ignored files stay on disk.

Select **Review discard**, check the list and press `Y` to proceed or `Esc` to cancel. ForkRock saves a recovery copy and rechecks the files before changing them. For manual recovery, use `:recovery ID`, extract with `:extract ID DEST` to a new directory and read `journal.txt`.

## Branches, history and remotes

1. For [Fetch](sync.md), press `F5` or choose **Fetch once** from the `▾` menu at the top right. Both work even when the button shows **Push** or **Pull**. The `↑` and `↓` counters compare the current branch with its upstream. Click a number to see those commits.
2. Open [Branches](branches.md) with `F6`. Select a branch. Press `H` for its history or `C` to compare. `F7` reopens the saved comparison.
3. In [History](history.md), select a commit, then a file. At 120 columns or more, both lists and the patch are visible together. In a narrow window, press `Enter` to go deeper or `Esc` to go back.
4. Open [Stashes](operations.md#stash-and-recovery) with `5` or `:stashes` to inspect saved changes. For a regression search, choose **Actions → Find a regression · Bisect**.
5. A conflict opens [Resolve](conflicts.md). Press `F4` to return to it. Check the result before applying it, then review the index with `i`.

## Icons and terminal width

Choose a font marked **Nerd Font Mono** in your terminal settings. For example, in Windows Terminal select `JetBrainsMono Nerd Font Mono` for the Ubuntu profile you use with WSL. Ubuntu profiles with identical names may use different fonts. Check the profile that starts tmux. For SSH sessions, configure the font on the device displaying the terminal.

Wide panes show full status labels. When a long path needs more room, ForkRock uses Git status codes. `M` means modified, `A` added, `D` deleted, `R` renamed and `?` untracked. An `I` by the status indicates staged changes.

To give the diff more room, drag the **Changes** divider left or press `Ctrl+W`, then `<`. The list can shrink to 10% of the terminal width, with a minimum of 11 columns. At 120 columns, that leaves 12 columns for the list. ForkRock remembers this width for the tab. Press `Ctrl+W =` to reset it. In a narrow list, **Pick** means **For commit** and **Index** means **Git index**.

Use `:icons plain` or `:icons nerd` to set the application default for text labels or icons. At startup, `FORKROCK_ICONS` takes priority over both scopes. For one run in WSL use `FORKROCK_ICONS=plain forkrock`. In both modes `[x]` means fully selected, `[-]` partially selected and `[ ]` unchecked.

## Create a commit

1. Open `1 Changes`. On first opening a branch and worktree in **For commit** mode, ForkRock checks modified tracked files that have no staged changes. Choose new files and staged edits yourself.
2. Click a row to inspect the patch. Click the checkbox or press `x` to toggle selection. `X` selects or clears all listed files. Filtering with `/` keeps selections outside the list.
3. Press `c` or click **Summary**. Type the subject. To add a description, click **Description** below the divider or press `Enter` twice. Arrow keys move the cursor. `Ctrl+U` clears the entire message, including the subject. Press `Esc` to save a draft. Use `:drafts` to view saved variants.
4. Check the author, branch, **Commit** list and final patch. **Remaining staged** lists edits that will stay in the index. Scroll the preview with the wheel or `PageUp` and `PageDown`.
5. **Press `Ctrl+S` or click Commit to … in the editor to create the local commit.** This is the confirmation. There is no separate `Y` prompt. Use the button if your terminal intercepts `Ctrl+S`.

A short subject takes one row. A longer subject wraps on screen. The divider and visual line breaks stay out of the commit text. Clicking the empty description inserts the blank line that separates the subject from the body in Git.

The editor needs at least 48 columns and 16 rows. Below 98 columns the preview sits above the message. To switch projects while typing, press `F2`. ForkRock saves the draft for the current checkout and branch before opening the project list.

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

1. Press `4` or `Space w`. Type `/` and part of the path, then press `Enter`. `*` marks the active worktree, `L` a locked worktree and `!` a stale entry.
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

Press `Ctrl+↓` to jump to a change and `x` to select it. Use `v`, movement keys and `x` for a range. The first hunk or range selected with `x` narrows a whole-file selection. If the file or index changes after selecting lines, refresh with `Ctrl+R` and review the selection again.

ForkRock detects each file’s language from its name and extension. Syntax highlighting works offline in all themes, in diffs, file views, Blame, Resolve and commit previews. Expanded context keeps its syntax colours in unified and split diffs.

Drag across code to select a fragment or double-click a word. A split diff keeps the selection on one side. Press `y` or right-click and choose **Copy selected text**. Review and confirm the copy. ForkRock preserves tabs and omits line numbers. Press `Esc` to clear the selection. Commit checkboxes and line selection with `v` work independently.

A faint green background marks added lines and a faint red background marks removed lines. A brighter background highlights changed words and punctuation. Rewrapping and indentation receive less emphasis. Copying and selecting lines still use the original text.

ForkRock reads context from Git in the background to recognize multiline comments and strings. If the original version is unavailable or too large, it uses the patch fragments. Large files and long lines have highlighting limits. Diff colors still work for unknown languages.

## Read long lines and hidden context

Hold `Shift` and scroll over the diff to pan horizontally. Both columns move together. If your terminal intercepts the wheel, focus the diff with `Tab` and use `h` and `l`.

Click **Wrap W**, press `W` or enter `:wrap` to toggle line wrapping. To save your preference for the application or repository, open `:settings` and select **Diff · Wrap long lines**.

Each collapsed section shows the number of hidden lines. Click **↓20** to reveal the first 20 or **↑20** to reveal the last 20. Repeat for more lines. **All** expands the whole section. **Fold** collapses it again. A fully expanded section has a **Fold** button at both ends.

With the diff focused, use `>` to reveal lines from the top, `<` from the bottom and `z` to expand or fold the nearest section.

Extra context is read-only. ForkRock checks it against the original version in Git. If the object is unavailable or the preview exceeds its limits (16 files and 16 MiB including line offsets), the original patch remains available.

## Trace a line

Press `Space` and the next key in sequence.

1. Press `Space p`, enter `src/lib.rs#L42` and confirm. For an open file, enter `:42`. Visible line numbers start at one.
2. Press `Space b` for Blame. Select a line and press `Enter` to open the commit. `:parent 2` opens a merge's second parent. `Space g` opens the graph.
3. Press `Ctrl+O` until you return to the file. Press `v`, select some lines and use `Space l` for their history. `Space h` shows file versions. For local files the timeline starts at `HEAD`.
4. Open `2 History`. Press `Space /` and enter `path:src/ diff:"parse"` to search history. A plain `/` in a list filters loaded rows. `:more` loads another 1,000 commits in ordinary history.
5. Use `:save parser` to name the query and `:load parser` to run it again. `:privacy` toggles recent-query storage. Turning it off clears recent queries for this repository. Both Settings and `:privacy` ask for confirmation before clearing the list. `:clear-searches` clears both recent and named queries.

See [search syntax](history.md), [bisect](bisect.md) and [local review](review.md).

## Keyboard and mouse reference

Press `:` and start typing a command. Select a suggestion with the arrows and press `Tab` to complete it. Clicking a suggestion also fills the command field. Check the arguments and press `Enter`. Repository writes require confirmation. In the commit editor, clicking the commit button or pressing `Ctrl+S` confirms the write.

| Action | Controls |
|---|---|
| Move between list and details | `Tab` or click the pane |
| Switch repositories | `F2`, `:repos` or click the project name |
| Search subfolders for repositories | `F6` inside the [directory picker](projects.md#find-a-repository-on-disk) |
| Select a tab | `1` Changes, `2` History, `3` or `F6` Branches, `4` Worktrees, `5` Stashes or click a tab |
| Focus the panel on the left or right | `Ctrl+←/→` or `Ctrl+H/L` |
| Previous or next change | `Ctrl+↑/↓` or `Ctrl+K/J` |
| Scroll or jump to the beginning or end | `j`, `k`, `PageUp`, `PageDown`, `Home`, `End`, mouse wheel |
| Move ten lines down or up | `10j`, `10k` |
| Pan a long line in the detail pane | `Shift` + wheel, `h`, `l` or arrow keys |
| Toggle line wrapping | `W` or `:wrap` |
| Move to the start or end of the current line | `0`, `$` |
| Move to the next or previous word | `w`, `b` |
| Copy a line or selection without numbers | `y`, then confirm with `Y` |
| Copy the path relative to the repository root | `Shift+Y`, the button before the file name or **Edit → Copy relative path** |
| Cycle line numbers | `Shift+L` or **View → Line numbers** |
| Filter a list or search the patch | `/` in the active pane. In a patch, `n` and `N` move between matches |
| Go back or forward | `Ctrl+O` to go back, `Ctrl+I` or `Space →` to go forward |
| Resize panes | Drag the divider or press `Ctrl+W`, then `<` or `>` |
| Reset pane width | `Ctrl+W =` or `:layout reset` |
| Open the command palette | `Ctrl+P` or `:palette` |
| Open settings | `:settings` |
| Open the command line or help | `:`, `?` |
| Open the actions menu | **Actions** at the top right, right-click, `F10` or `;` |
| Locate the commit that introduced a regression | **Actions → Find a regression · Bisect** |
| Preview and choose a theme | `:themes` |
| Toggle ForkRock Light and Dark for this repository | `:theme` |
| Toggle mouse capture for this session | `:mouse` |
| Remap or reset a normal-mode key for this repository | `:map J j`, `:unmap J` |
| Show active key bindings | `:keys` |
| Interrupt a task or dismiss a confirmation | `Esc` |
| Quit in normal mode | `q` |

Press `Shift+L` to cycle through line number modes. The default is **Focus only**. ForkRock saves the choice for this repository.

| Mode | Command | When numbers appear |
|---|---|---|
| Focus only | `:numbers focus` | While the code pane has focus |
| Off | `:numbers off` | Never |
| Always | `:numbers always` | Even while selecting files |

When a list or text exceeds the pane height, a scrollbar appears on the right. Commit, file, branch and worktree lists each have their own scrollbar, as do long menus. Use the wheel over the pane, drag the thumb or click the track. Scrolling preserves the selection and keyboard focus even when the selected row moves out of view. Click a row or use the navigation keys to change the selection.

To resize a pane, drag the divider next to the scrollbar. Both sides of a split diff scroll together. Line checkboxes remain available when numbers are hidden.

In **Changes**, **Changed files** or a diff, press `Shift+Y` to send the full relative path directly to the configured `clipboard` program. ForkRock copies the new path for a rename and the original path for a deletion.

When typing a multi-digit count, enter the second digit within 180 ms of the first. `Esc` cancels an incomplete sequence. In a text pane, `v` starts a line selection. When copying lines with `y`, check the text and the external `clipboard` program in the confirmation dialog. In Bisect, `b` always means the bug reproduced.

Quote paths containing spaces, for example `:file 'src/a b.rs' HEAD`. Forward slashes are convenient on Windows. Use `:op compare` to compare worktrees and `:compare` to compare historical versions. `Esc` saves text in the commit editor and requests cancellation during a test run.

tmux may intercept some shortcuts. If your terminal sends `Tab` for `Ctrl+I`, use `Space →`. The minimum terminal size is 40×10. Side-by-side lists and details need at least 98 columns.
