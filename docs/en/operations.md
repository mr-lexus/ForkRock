# Git operations and recovery

[ForkRock](../../README.md) · English / [Русский](../user/operations.md)

`HEAD` identifies the current commit. The **index** holds the staged version. The **working tree** holds the files on disk. A file can have both staged and unstaged changes.

Press `c` to open the commit form in the [current selection mode](interface.md). In **For commit**, only checked changes go into the commit. In **Git index**, the checkboxes update the index and the commit includes everything staged.

**The commit command takes the entire index when you supply a message.** This applies to `:commit "Fix the parser"` and `forkrock --trust --yes op commit "Fix the parser"`, regardless of the selection mode.

## Run a command

In the terminal interface, type `:` followed by the command. Quote paths containing spaces, as in `:stage "src/my file.rs"`. Use `:op compare DEST PATH` for worktrees. The shorter `:compare` command opens the branch comparison or compares historical revisions.

In a shell, put the action and its arguments after `op`. Give file paths relative to the worktree root. Run these commands one at a time and inspect the preview before the second command.

~~~sh
forkrock --repo ./project --trust op stage src/lib.rs
forkrock --repo ./project --trust --yes op stage src/lib.rs
forkrock --repo ./project --trust op commit "Fix the parser"
~~~

The first command previews staging. The second updates the index. The third previews the proposed commit. To create it after review, repeat the third command with `--yes` before `op`. Each invocation reads the current state again.

Use `--trust` only in projects you trust. Git can run filters, hooks, credential helpers and external tools. Pause background writes to affected files before an operation that could overwrite them. Git and your editor do not share a lock.

## Stage part of a file

1. Open **Changes**. Compare the **Index** and **Disk** views. **Disk** shows changes relative to the index.
2. Enter `:stage-hunk src/lib.rs 0` for the first unstaged hunk. To stage just two lines instead, use `:stage-lines src/lib.rs 0 2 3`. The hunk number is `0`. The first and last selected rows are `2` and `3`, inclusive. Both counts start at zero. Count context lines but exclude the `@@` header.
3. Inspect the index. To replace a line, select both the removal and the insertion. Use `unstage`, `unstage-hunk` or `unstage-lines` to reverse staging while preserving the working files.
4. Enter `:commit "Fix the parser"`. Review the entire index before confirming, including changes staged by another process.

ForkRock uses three lines of diff context. If hunk numbers change after a refresh, select the hunk again. Stage a whole file for file creation, deletion, mode changes, binary content or custom content conversion. `stage` accepts multiple paths. ForkRock treats a name such as `[id].tsx` literally. In a shell, quote it to prevent expansion before ForkRock sees it.

| Command | Effect |
| --- | --- |
| `discard PATH` | Overwrite the tracked file on disk with its indexed version. |
| `discard-hunk PATH INDEX` | Remove one unstaged hunk from the working file. |
| `why PATH` | Check whether Git tracks a path and which ignore rule matches. |
| `ignore PATH` | Add a rule to the root `.gitignore`. |
| `stage-ignored PATH` | Stage an ignored file explicitly. Check for secrets first. |

## Split work into commits while preserving other staged changes

Suppose `side.rs` is already staged and must stay there. You want one commit for the staged `parser.rs` and a second for the first unstaged hunk in `test.rs`. Preview the plan from the project directory. Pass the JSON as one argument.

~~~sh
forkrock --trust op groups '[{"message":"Fix parser","changes":[{"path":"parser.rs","staged":true}]},{"message":"Test parser","changes":[{"path":"test.rs","staged":false,"hunk":0}]}]'
~~~

Each selection needs `path` and `staged`. Set `staged` to `true` for the index or `false` for unstaged changes. Omit `hunk` to select the entire file from that layer. Stage new files first. If hunks depend on each other, combine them or change the order. Finish any merge, rebase or other Git sequence before starting.

Check the `Tree` and `remaining staged` lines for each step. With `--yes` before `op`, ForkRock creates the commits in order using private indexes. In this example, `side.rs` stays staged. Git runs hooks and honors signing settings.

If the second commit fails, the first remains. Use `recovery ID`, then preview `groups-retry ID`. A retry requires the current state to match the saved checkpoint. If a hook has already changed the contents of a commit, check `HEAD` and the index yourself. The staged diff may now contain reverse changes. Select the remaining work again.

To change your latest local commit, use `amend MESSAGE`. To undo it, choose one of the following.

- `undo soft` keeps the index and working files.
- `undo mixed` resets the index to the parent and keeps the working files.

Undoing the only commit returns the local branch to an unborn state. For a merge commit, use `reset` with an explicit parent. For published history, use `revert REV`.

## Work with a second checkout

Press `4` to open **Worktrees**. Check the branch and path of each worktree before transferring changes.

![Worktrees lists atlas, integration and review. The right pane shows the three changed paths in atlas](../screenshots/worktrees.png)

The `1/1/1` count for `atlas` means one staged file, one file with unstaged changes and one untracked file. For the example below, use a new directory and a tracked `src/lib.rs` with at least one unstaged hunk.

~~~text
:wt-add ../parser-check HEAD review/parser
:op compare ../parser-check src/lib.rs
:copy ../parser-check src/lib.rs unstaged 0
~~~

The first command creates the `review/parser` branch at `HEAD` and checks it out in `../parser-check`. Other forms of `wt-add` include the following.

| Command | Checkout |
| --- | --- |
| `wt-add DEST BRANCH` | An existing branch that is free to check out. If occupied, open its current worktree. |
| `wt-add DEST REV --detach` | A revision with detached `HEAD`. |
| `wt-add DEST refs/remotes/origin/topic --track=topic` | A new local `topic` tracking `origin/topic`. |

The second command reports the `HEAD` and index entries and a checksum of the file on disk in each worktree. The merge forecast considers committed changes only.

The third copies one text hunk to a path tracked in both worktrees. The final optional argument controls what changes at the destination.

| Last argument | Destination |
| --- | --- |
| `disk` or omitted | Update the working file. Keep the index unchanged. |
| `both` | Update the working file and index. |
| `keep` | For a `staged` source, update both. For `unstaged`, update only the working file. |

`copy` leaves the source untouched. `move` verifies the result at the destination before removing the change from the source. If a concurrent edit interferes, stop and compare both worktrees. A journal entry of `B_verified` means the destination passed verification. Check it before attempting the same transfer again.

### Maintain registered worktrees

- `wt-lock PATH REASON` protects the registration of a worktree on a removable drive. `wt-unlock PATH` releases the lock.
- `wt-move PATH DEST` moves a worktree. If you already moved it outside Git, use `wt-repair PATH`.
- `wt-prune` only lists candidates for pruning. Check that all drives are available.
- `wt-remove PATH` removes another clean worktree and keeps its branch. Preserve any local or ignored files outside that directory. Use `rescue NAME OID` to save a unique detached commit on a branch.

## Branches, tags and remotes

### Select a branch

Click the branch name in the top bar, press `F3` or enter `:branches`. Start typing to filter. Click a row or use the arrow keys and `Enter`.

- **New branch from HEAD** creates a branch at your current commit. You can switch to it or stay on the original branch.
- **Compare with current branch** compares `HEAD` with the chosen local branch or the last fetched remote-tracking branch.
- **open** identifies a branch already checked out elsewhere. Selecting it opens that worktree.

Press `F6` for the full list. When switching, you can carry compatible edits, stash them with untracked files or open a different worktree. After stashing, confirm the switch. ForkRock offers to restore the saved work when you return. See [Branches and comparison](branches.md).

### Synchronize a branch

Press `F4` or enter `:sync`. The arrows show outgoing and incoming counts based on local information about the remote. Press `F5` to refresh it. See [Synchronization](sync.md) to enable or disable automatic Fetch.

| Control | Action |
| --- | --- |
| **Fetch** | Update remote-tracking branches. The current branch stays at the same commit. |
| **Publish** | Push a branch without an upstream. Confirm the upstream connection separately after publication. |
| **Push ↑2** | Check the URL and destination branch before sending two commits. |
| **Pull ↓3** | Fetch first. If the branch is still strictly behind, review and confirm a fast-forward. |
| **Compare ↑2 ↓3** | Inspect both sides with **Compare HEAD with…**, then choose **Merge** or **Rebase**. |

**Merge** preserves existing commits and creates a merge commit. **Rebase** replays local commits on a new base, changing their IDs. After a successful integration, ForkRock remembers the choice for the project. Linked worktrees share this preference. On the next divergence, the previous method appears first with a **preferred** label. You can still change it before confirming. To publish the result, choose **Push** separately.

If the repository has no remote, select **Add remote**. To track an existing branch, use **Fetch** and then **Set upstream**. Local and remote branch names can differ. Check the destination before pushing.

### Branch and tag commands

| Task | Command |
| --- | --- |
| Create a local branch | `branch NAME [BASE]` |
| Switch branches or detach at a revision | `switch NAME` or `detach REV` |
| Rename a local branch | `branch-rename OLD NEW` |
| Delete a local branch already merged into `HEAD` | `branch-delete NAME` |
| Create a lightweight tag | `tag NAME [REV]` |
| Create an annotated or signed tag | `tag-annotate NAME REV MESSAGE` or `tag-sign NAME REV MESSAGE` |
| Delete a local tag | `tag-delete NAME` |

### Remote commands

- Inspect URLs with `remote-list`. Manage remotes with `remote-add NAME URL`, `remote-url NAME URL`, `remote-rename OLD NEW` and `remote-remove NAME`. Keep passwords and tokens out of URLs. Use SSH or a configured credential helper.
- Fetch branch information with `fetch origin`. The `fetch origin prune` variant removes stale remote-tracking refs for that remote. Set an upstream with `track main origin/main`. Fetching and integrating are separate steps.
- Push a full ref, as in `push origin refs/heads/main` or `push origin refs/tags/v1.0.0`. Use `push origin refs/heads/local:refs/heads/main` to send `local` to a branch named `main`. Check the effective URL. If the remote has multiple push URLs, configure a separate remote with a single destination. The preview lists up to 20 outgoing commits based on local remote-tracking refs.
- To replace a remote ref, `push REMOTE REF EXPECTED_OID` requires the server's current object ID to match the full ID you verified. Supply a single ref such as `refs/heads/main`. A `LOCAL:REMOTE` pair cannot be combined with the expected ID. Use `push-delete REMOTE REF EXPECTED_OID` for deletion. After a network interruption, check the server before retrying.

## Integration and conflicts

![The Compare menu offers to merge develop into feat/routes or rebase feat/routes onto develop](../screenshots/menu.png)

The current branch here is `feat/routes`. Choose **Merge preview** to check a merge from `develop`. Verify the direction before confirming.

When a merge or replay stops for conflicts, press `F4` to open [Resolve](conflicts.md). Select a file and compare the sides. Choose individual blocks, use your configured merge tool or mark a manual edit as resolved. Review the index with `i` and continue with `c`. To abort, press `A` and check the consequences.

| Command | Effect |
| --- | --- |
| `ff origin/main` | Fast-forward only. |
| `merge REV` | Merge with a merge commit. |
| `squash REV` | Stage a combined change for a separate manual commit. |
| `rebase REV` | Replay the local changes onto the selected base. |
| `rebase-i REV [autosquash]` | Open Git's interactive rebase editor. |
| `cherry-pick REV...` | Apply commits in sequence. For a merge commit, choose the mainline parent with `cherry-pick -m N REV`. |
| `revert REV...` | Create reversing commits. For a merge commit, use `revert -m N REV`. |

To handle a conflict from the command line, use these actions after `op`.

1. Run `conflict PATH`. Inspect `base`, `ours`, `theirs` and the working file. During a rebase, `ours` usually means the new base plus commits replayed so far.
2. Edit the result and use `resolve PATH manual`. To take a whole side, replace `manual` with `ours` or `theirs`. Use `delete` to remove the path. `mergetool PATH` needs an interactive terminal and a configured tool.
3. Check the entire index. Run `continue rebase`, substituting the current operation. To skip a commit during rebase, cherry-pick or revert, specify the operation, as in `skip rebase`. Before an abort such as `abort rebase`, check for files staged after the operation began.

`reset soft REV` moves the tip. `reset mixed REV` also resets the index. **`reset hard REV` overwrites working files.** Before confirming, check where the versions you need will survive. Use `features [PATH]` to inspect shallow, sparse and promisor settings and details such as gitlinks or LFS pointers.

## Stash and recovery

Press `5` or enter `:stashes` to open **Stashes**. Select a stash, then a file to see its diff. In a narrow window, press `Enter` to open the next pane or `Esc` to go back. The `/` key filters stash descriptions or file names, or searches the patch, depending on which pane has focus.

![Stashes in ForkRock 1.3.0-beta.1](../screenshots/beta-stashes.png)

*ForkRock 1.3.0-beta.1 · The selected stash is `Group routes by trailhead`. Inspect the saved changes before applying them.*

In the stash list, press `n` to save all changes including untracked files. The description is optional. To save only highlighted paths, use **Stash selected…** in **Changes**.

Open **Actions** to apply, pop, create a branch or drop a stash. **Apply** keeps the entry. **Pop** removes it only after a successful application. **Branch** creates a branch at the original base and keeps the entry. Press `Ctrl+R` after another worktree changes the list. ForkRock keeps the same stash selected if it is still available.

All linked worktrees share a stash list. Finish any merge or replay before stashing changes. Use `stash-push [keep-index] [untracked] [message=TEXT] [-- PATH...]`. Copy a full object ID from `stash-list` for subsequent operations.

| Command | Result |
| --- | --- |
| `stash-apply OID [index]` | Apply the changes and keep the entry. Add `index` to restore staging too. |
| `stash-branch NAME OID` | Create a branch at the original base and apply the stash with its index. The entry stays in the list. |
| `stash-pop OID [index]` | Apply the stash, then attempt to remove the entry on success. |
| `stash-drop OID` | Remove the entry separately. |

Pause other processes that modify the stash. Git cannot verify and delete a reflog position atomically.

After a failure, run `recovery`. Open `recovery ID` and compare the last recorded phase with the actual `HEAD` and index. Use `reflog [REF]` to inspect changes to refs.

`extract ID DEST` writes recovery data to a new directory. See `journal.txt` for paths, file numbers, checksums and saved refs. Compare the relevant `file` or `blob-OID` with the current version. Preserve newer edits before considering any whole-index replacement. The journal cannot reconstruct the internal state of an interrupted rebase.

Snapshots live in the `operations` directory of the ForkRock profile. They can contain source code, draft messages and uncommitted data. Keep them local and inspect an export before sharing it.
