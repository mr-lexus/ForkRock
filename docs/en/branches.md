# Branches and comparisons

[ForkRock](../../README.md) · English / [Русский](../user/branches.md)

Open **Branches** with `F6` or `:branch-list`. To switch quickly, click the branch name in the top bar, press `F3` or enter `:branches`.

## Choose a branch

1. Press `/` and type part of a name. **Current** marks the checked-out branch. **Recent** lists branches you opened recently. Other branches appear under **Local** and **Remote**. The **open** label means another worktree has that branch checked out.
2. Select a row to see the last commit, upstream and available actions. In a narrow window press `Enter` or choose **Actions**.
3. Press `H` or choose **View history** to inspect a branch without switching. To switch, press `s` or choose **Switch branch**. If another worktree has the branch checked out, ForkRock opens that worktree.
4. Use `Ctrl+O` to return to the previous view. Navigating back leaves completed Git operations in effect.

![Branches with develop selected and feat/routes checked out](../screenshots/branches.png)

*The selection is on `develop`. The top bar still shows `feat/routes`. Press `C` here to compare them without changing your checkout.*

Press `n` or choose **+ New branch** to start from the current commit. To start elsewhere, select a branch and choose **New branch from here**. For a remote branch, choose **Create tracking branch**, review the local name, then confirm tracking and switching separately.

**Delete merged branch** is available for local branches that have merged into the current branch and are free in all worktrees.

## Switch with local edits

- **Carry compatible edits** takes your edits along. Git stops the switch if it would overwrite them.
- **Leave edits here** creates a stash, including untracked files that Git does not ignore. Review the list before confirming. ForkRock offers to switch after the stash succeeds.
- When you return to the original branch with a clean worktree, choose **Restore** or **Later**. Restore puts staged edits back in the index and unstaged edits back on disk. Git keeps the stash entry. You can also use **Restore edits** in the current branch menu. After a conflict, check the worktree and index before retrying.

## Compare with develop

1. If you need the remote branch, run [Fetch](sync.md) with `F5`. Local `develop` can differ from `origin/develop`.
2. Press `F7` or choose **Compare**. Pick a base on first use. ForkRock remembers it for the current local branch. Use **Change base** to replace it. You can also select a branch in **Branches** and press `C`.
3. Choose an **Only in** counter to see the commits unique to that side. Inspect [files and patches](history.md) as in normal history. Use `:more` to load the next 1,000 commits.
4. Press `Ctrl+R` to refresh the comparison. Check the branch names and commit IDs before applying changes.

![Compare showing two commits unique to feat/routes and three unique to develop](../screenshots/compare.png)

*Of the two commits unique to `feat/routes`, one is reachable from `origin/feat/routes`. The other has yet to be pushed. The three commits on `develop` are a separate count.*

The top bar always compares your current branch with its upstream. In this example, `↑1 ↓1` refers to `origin/feat/routes`. Choosing `develop` as the comparison base leaves that upstream intact.

Counts use commit reachability, including merges. Two different commits with identical patches count separately. A shallow clone can only show locally available history. Without a known upstream, ForkRock cannot determine the published count.

### Inspect the files

| View | Compared trees |
|---|---|
| **Our files** | Common ancestor → current branch |
| **Their files** | Common ancestor → selected branch |
| **Direct diff** | Selected branch → current branch |

Use **Direct diff** if the two branches lack a unique common ancestor.

![Our files with docs/search.md selected in a four-file comparison](../screenshots/files.png)

*The totals cover all four files changed since the common ancestor. The patch on the right shows just the two lines added to `docs/search.md`.*

## Integrate changes

**Merge preview** checks what would happen if you merged the committed trees. It leaves the branch and index untouched and excludes local edits. Finish any pending operation and commit or stash your edits before integrating.

| Action | Result |
|---|---|
| **FF only** | Advance the branch pointer without a merge commit when the branches have not diverged. |
| **Merge** | Merge the selected branch into the current branch with a separate merge commit. |
| **Squash** | Stage the combined changes. Review and commit them separately. |
| **Rebase** | Replay your commits on the selected base. This changes their IDs. |

Check the direction before confirming. A rebase may stop at individual commits even if a merge would be clean. If Git stops, use [Resolve](conflicts.md). Push separately through `F4`.
