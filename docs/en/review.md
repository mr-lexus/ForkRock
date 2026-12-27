# Local code review

[ForkRock](../../README.md) · English / [Русский](../user/review.md)

A review records a decision or a comment against a specific version of a change. ForkRock stores it in the local repository profile. Reviewing leaves the index and working files untouched. ForkRock does not send notes to a server.

## Mark a file, hunk or line range as reviewed

1. Open **1 Changes**. Press `d` to cycle through the three views. **Disk** compares the working files with the index. **Index** compares the index with `HEAD`. **Total** compares the working files with `HEAD`.
2. Keep the file list focused to review the entire patch. To review a hunk, press `Tab` to focus the diff and move with `Ctrl+↓` or `Ctrl+↑`. To review individual lines, press `v` and move within one hunk. In split view the selection still refers to lines in the unified patch.
3. Press `r` or enter `:review TEXT`. ForkRock records the selected text and the current `HEAD` of this worktree. For an untracked file you can select lines below the header in the right pane.

![Changes shows the Disk patch for src/routes.rs with the r reviewed shortcut at the bottom](../screenshots/changes.png)

With the file list focused, `r` marks the patch for `src/routes.rs` as reviewed. The checkbox controls whether the file goes into the next commit. Reviewing leaves it unchanged.

Enter `:note` to write a comment. Press `Enter` to save it or `Esc` to cancel. Use `:reject Add a test for empty input` to record an objection. Both keep the previous review checkpoint. To stage a change, use the [staging commands](operations.md). To discard unstaged edits, review the effects of `discard PATH` first.

If the diff has changed, refresh with `Ctrl+R` and read the new text before marking it. Review requires a complete text preview. Binary data, truncated previews and text with the replacement character `�` are ineligible.

## Check what changed since your last review

Run `:since`. The report lists up to 50 new commits since the last `r` or `:review`, local changes and the status of each saved selection in this worktree. If the checkpoint is no longer an ancestor of `HEAD`, compare the two series with `git range-diff`. If Git cannot find the old object, review the current changes again.

| Status | Meaning |
| --- | --- |
| `same text` | The text and its context match at one location, even if the line numbers shifted. A whole-file review compares the entire patch. |
| `review again` | The text or the base changed. If both boundaries still match, the report shows the original excerpt beside the current candidate. |
| `ambiguous` | More than one location matches. ForkRock keeps the original note separately. |
| `stale` | The path, side or context no longer identifies a reliable match. Staging a change can cause this. |

ForkRock follows renames that Git reports in the current status. If the original path is in use again and the match is ambiguous, ForkRock disables the jump to the old position. Notes for earlier versions remain in `:notes`.

Use `:jump-note ID` to open a matching excerpt or the saved text and its context. Cycle through notes in this worktree with `]r` and `[r` or `:next-review` and `:prev-review`. Return with `Ctrl+O`.

## Export selected notes to Markdown

1. Open `:notes`. Copy the IDs from the headings of the notes you want to share.
2. Run `:notes ID1 ID2` with those IDs, separated by spaces. Review the worktree, base, path, side, patch line range, text and context.
3. On the same page, run `:export-notes "../review notes.md" ID1 ID2` with the same IDs. Relative paths start at the current worktree root.

Choose an existing destination directory outside Git metadata. ForkRock creates a new file and refuses to overwrite an existing one. An export inside the project may appear as an untracked file. Check the contents before sharing. Both the local profile and the export contain source text and nearby lines that may include secrets.
