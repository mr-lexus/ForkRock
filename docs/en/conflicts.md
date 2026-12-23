# Resolve conflicts

[ForkRock](../../README.md) · English / [Русский](../user/conflicts.md)

When a merge, rebase, cherry-pick or revert stops with conflicts, ForkRock opens **Resolve**. It also opens if you restart ForkRock in that worktree. Press `Esc` to inspect changes and `F4` to return. Quitting ForkRock leaves the Git operation in progress.

![Resolve showing a conflict between filtering and sorting in src/routes.rs](../screenshots/resolve.png)

*The current branch filters routes. The incoming branch sorts them by distance. **Both** concatenates the blocks. To keep both behaviors in one function, edit the code with `e`.*

## Resolve one file at a time

1. Select the file with the mouse or `↑` and `↓`. In a narrow terminal, the active path and file number replace the list.
2. Move between conflict blocks with `[` and `]`. Press `1` for the left side, `2` for the right or `3` for **Both** in left-to-right order. Press `0` to clear the choice for that block.
3. Press `r` to review the result. Use `v` to inspect both complete versions and `b` to inspect the common base if available. Scroll with the wheel or `PgUp` and `PgDn`. Pan with `←` and `→`.
4. Press `Enter`, review the entire result and click **Confirm** or press uppercase `Y`. ForkRock writes and stages that file. Other files stay unchanged.

Until you confirm, your choices live only in Resolve. Pressing `Esc` in the confirmation prompt returns to your choices. Apply the result before moving to another file.

**Inside Resolve, `F5` reloads Git state and discards unapplied choices.** Closing Resolve or launching an external tool also clears those choices.

| Operation | Left side, index stage 2 | Right side, index stage 3 |
|---|---|---|
| Merge | Current branch | Incoming branch |
| Rebase | New base plus commits already replayed | Commit Git is replaying now |
| Cherry-pick | Current state | Picked commit |
| Revert | Current state | Version that undoes the selected change |

## Choose an entire file or use an editor

- `o` and `t` select the entire left or right version, including content outside the conflict blocks. These choices also work for binary files.
- `d` selects deletion. In a modify/delete conflict, choose the remaining side or deletion. For conflicting renames, inspect each path and check the names that remain in the index.
- `e` opens the working file in your [external editor](projects.md). Remove conflict markers, save and close the editor. If the editor runs separately, press `F5` after saving. Press `m` to select the edited file, then `Enter` to review and confirm.
- `g` launches the configured Git mergetool. It can update the file and index itself. Inspect its result before you continue.
- For submodules, symbolic links or paths outside UTF-8, finish resolving the path in Git. Press `F5` afterward.

## Finish the operation

Once you resolve all files, press `i` to review the **entire index**, including changes staged by other programs. Press `c` for **Continue** and confirm. Git may open a commit message editor. If Git stops again, Resolve shows the next set of conflicts.

For a rebase, cherry-pick or revert, uppercase `S` offers to skip the current commit. Uppercase `A` offers to abort the operation. Both require confirmation and can discard local edits. Save any work you need first.

Some operations, including squash merges, have no continue step. After resolving the conflicts, review the index and commit separately.

If another process changes a file, the index or `HEAD`, press `F5` and review the new state. See the [recovery journal](operations.md) for saved versions.
