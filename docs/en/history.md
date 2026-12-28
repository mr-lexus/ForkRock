# History and search

[ForkRock](../../README.md) · English / [Русский](../user/history.md)

## Read a single file's patch

1. Press `2` or choose **History**. Click a commit or move with the arrow keys. ForkRock loads its file list and the first file's patch.
2. Click a file in **Changed files**, or press `Tab` to focus that list and use the arrow keys. The patch changes as you move. The header shows the subject, short SHA, date and author. The `+` and `-` counts give added and removed lines. Binary files have no line counts.
3. Press `D` to toggle unified and side-by-side diffs. The split view needs at least 56 columns in the patch pane. Press `Ctrl+W z` to zoom the active pane.

If a background read takes longer than 150 ms, **Reading…** appears with an animated indicator. You can still navigate. Press `Esc` to cancel the read or `Ctrl+R` to reload the current view.

![History showing the commit list, four changed files and the patch for src/routes.rs](../screenshots/history.png)

*Commit `16188818` changes four files. The highlighted file accounts for four additions and one deletion out of the commit's 17 additions and one deletion.*

| Terminal width | Visible panes |
|---|---|
| 120 columns or more | Commits, changed files and patch |
| 98–119 columns | Commits and files, then files and patch when you focus a file |
| Below 98 columns | One pane at a time for text patches |

Press `Enter` to go deeper. Press `Esc` or `Ctrl+O` to go back. `Tab` and `Shift+Tab` cycle through panes. The mouse wheel scrolls the pane under the pointer.

To widen **Changed files**, drag the divider between the list and the patch to the right. If the scrollbar is visible, grab the divider just to its right. The commit list keeps its width. You can also focus the file list and press `Ctrl+W`, then `>` or `<`. ForkRock saves pane widths for the project. Press `Esc` during a drag to cancel it. Press `Ctrl+W =` to reset both dividers.

![Changed files in a 75-column terminal with src/routes.rs selected](../screenshots/compact.png)

*At 75 columns, press `Enter` here to open the patch or `Esc` to return to the commits.*

**Local** marks a commit reachable from your current branch alone when compared with its upstream. **Published** marks a commit reachable from that upstream. ForkRock reads local references. Run [Fetch](sync.md) to update them. Labels are absent in shallow clones and when the upstream is unavailable. A search across other branches may also return unlabeled commits.

## Use the context menu

Right-click, press `F10` or press `;`.

- In a patch, choose **File history**, **Open file** or **Blame** to inspect revisions, read that version or find the author of a line. For a deleted file, ForkRock opens the selected parent's version.
- In the commit list, **Full commit** shows the complete message and patch. You can also copy the SHA, create a branch at that commit, cherry-pick or revert. **Compare with HEAD** shows the file-by-file difference between two trees.
- For a merge, click the parent indicator (for example `P1/2`) or choose **Choose parent**. The file list, counts, cherry-pick and revert all use the selected parent.

Press `g` to toggle the graph. Use `G` to mark a known good commit and `B` to mark a bad one, then [start a bisect](bisect.md) from the menu.

## Cherry-pick to another branch

1. Select a commit in **History**. Hold `Shift` and press `↑` or `↓` to extend the selection. Choose **Actions → Cherry-pick**.
2. Click a local branch or use the arrow keys. Type to filter names. An asterisk marks the current branch.
3. Check the commit order, IDs and patch. Use `PgUp` and `PgDn` to scroll. The preview stops at the first predicted conflict and lists the affected paths. Later commits depend on the resolution.
4. Click **OK** or press `Enter`. Check the destination again and press uppercase `Y` to apply. Press `Esc` to return to the branch list.

ForkRock applies only the selected commits, oldest first. A single merge uses the parent you chose. A range uses the first parent. If the branch moves, review the target again.

ForkRock keeps the source branch checked out. If the target already has a worktree, check its path in the confirmation and save any tracked changes there first. Otherwise ForkRock creates a separate worktree and removes it after a successful pick if clean. If Git stops, open the target under **Worktrees** to [resolve or abort](conflicts.md).

## Inspect several commits together

Select a commit and extend the selection with `Shift+↑` or `Shift+↓`. You can also Shift-click another row if the terminal forwards that gesture. ForkRock compares the tree before the oldest selected commit with the newest selected tree. Changes that cancel each other out disappear from the combined patch.

The commits must be consecutive on one first-parent chain. If a filter hides an intermediate commit, or the selection includes parallel branches, ForkRock warns you. Remove the filter or select a different range. Click a commit without Shift to return to a single selection.

## Find a change

Press `/` to filter the active commit or file list. Renamed files match their old and new paths. In a patch, `/` searches the text. Press `n` for the next match or `N` for the previous one.

Use `Space /` to search history. On a file-specific result, `Enter` opens the match. Choose **Changed files** in the context menu for the rest of the commit.

### Search from the shell

The examples work in Bash and PowerShell. Run them in a trusted worktree. The `--trust` flag allows Git to use repository settings, including filters. To target a different worktree, put `--repo PATH` before the command. Use `/` in relative paths and quote paths with spaces.

```sh
forkrock --trust search 'title:fix'
forkrock --trust search 'description:"PP-418"'
forkrock --trust search 'path:src/**/*.tsx diff:"letterSpacing"'
forkrock --trust search 'wt:* state:unstaged diff:"createPlan"'
```

The first two queries search subjects and bodies across available `HEAD` history. The third matches changes to `letterSpacing` in a TSX file under `src/`. A commit that changes that property in CSS and makes an unrelated TSX edit does not match. The last query searches only unstaged changes in accessible worktrees.

Spaces mean AND. Use `OR` for alternatives, a leading minus to exclude a match and parentheses to group conditions. Text fields match case-insensitive substrings by default. Add `case:sensitive` for exact case. Double-quote values containing spaces or parentheses. Put regular expressions between slashes, as in `diff:/limit\s*=\s*[0-9]+/`.

| Query | Match |
|---|---|
| `(title:fix OR body:regression) path:src/ -is:merge` | Non-merge commits affecting `src/` with “fix” in the subject or “regression” in the body |
| `description:PP-418`, `body:PP-418`, `message:PP-418` | The first two search the body. The last searches subject and body. |
| `trailer:Co-authored-by` | A trailer at the end of a commit message |
| `author:me committer:"Release Bot"` | Author email matching `user.email` and a separate committer |
| `since:2025-03-01 until:2025-04-01` | March by committer date. The start is inclusive and the end exclusive. Dates without a time mean midnight UTC. For author dates use `author-since` and `author-until`. Timestamps such as `2025-03-01T12:00:00+03:00` also work. |
| `range:v1.8..v1.9 -author:bot` | Commits reachable from v1.9 outside v1.8 history, excluding authors matching “bot” |
| `branch:release/2.0 is:merge` | Merges reachable from the named branch |
| `sha:22e77a3`, `tag:v2.1`, `rev:HEAD~2` | One commit. Extend the Git object ID (OID) if a prefix is ambiguous. |
| `path:src/old.ts status:D` | A deletion with that path in the parent |
| `added:"createPlan(" order:oldest`, `removed:"legacyAuth("` | Added or removed lines. Oldest-first order uses committer time, then OID. |
| `count:limit` | A change in the number of matches, like `git log -S`. Replacing `limit=10` with `limit=20` matches `diff:limit`, similar to `-G`, but leaves the count unchanged. |
| `rev:v2.1 text:createPlan` | File contents in the tagged tree, including unchanged lines |
| `wt:* state:staged`, `wt:* state:untracked` | Staged edits or new untracked files across worktrees. Without `wt:*`, `state` applies to the current worktree. |

Paths are case-sensitive. `*` matches within a path component. `**/` spans zero or more directories. Use `literal:src/[id].tsx` for an exact path.

A term without a field searches commit messages, authors, committers, object IDs, labels and changed paths. `in:all "createPlan"` also searches patches, files at selected tips and current edits. `in:snapshots text:createPlan` reads every available commit tree. This can take substantial time and memory. Narrow the search with `range` first.

## Select the history and read the graph

By default, traversal starts at `HEAD`. Select `scope:branches`, `scope:remotes`, `scope:tags`, `scope:refs` or `scope:worktrees` to change the starting points. `scope:all` combines ordinary refs and worktree heads, including detached ones. Use `scope:stash` or `scope:reflog` for those sources, or `scope:everything` to combine all sources.

```sh
forkrock --trust graph 'scope:all'
forkrock --trust graph 'scope:first-parent'
forkrock --trust show HEAD
forkrock --trust contains HEAD~1
forkrock --trust equivalent HEAD~1 release
forkrock --trust compare main feature
forkrock --trust compare-base main feature
forkrock --trust series v1..old v1..new
forkrock --trust origin feature main
```

In **History**, press `g` or click **Graph g**. From other tabs, press `Space g`. Press `g` again to return to the list.

![Commit graph and file patch in ForkRock 1.3.0-beta.1](../screenshots/beta-history.png)

*ForkRock 1.3.0-beta.1 · Select a commit to inspect its changed files and patch alongside the graph.*

**HEAD** shows the history of the current commit. Click **All refs** to include unmerged branches, remote refs and tags. You can also switch views from **Actions**. Your checkout stays on the same branch. Enter `:more` to load the next 1,000 commits.

![Commit graph in ForkRock 1.3.0-beta.1](../screenshots/beta-graph.png)

*ForkRock 1.3.0-beta.1 · Focus the commit pane and press `Ctrl+W z` to expand the graph. Repeat to restore the other panes.*

Colored lines connect commits to their parents. Labels identify branches and tags. A solid highlight marks the current branch. Use `:icons plain` to turn off Nerd Fonts icons.

- `●` marks an ordinary commit, `◉` a merge, `◆` a root and `◇` a shallow boundary.
- `⋮` counts commits hidden by a filter. A dotted line `┊` means a parent falls outside the visible history.
- In the output of the `graph` command, the arrow points to direct parents in Git order. Use these IDs for OR queries and date sorting. The graph omits connecting lines in these views.

A fast-forward moves a ref. A squash usually leaves one parent. A rebase rewrites a chain. Similar messages alone cannot establish ancestry.

- `contains` checks reachability and reports the first containing tag in version order. A reverted commit remains in history.
- `equivalent` looks for a similar patch via `git cherry`. `series` uses `range-diff` to pair commits heuristically. Inspect the target file to check the actual result.
- `compare` compares two trees. `compare-base` compares their common base with the second tree. When several bases exist, ForkRock lists them and identifies the one used.
- `origin` shows local reflog information and a possible divergence point. Reflog entries may be missing.

## Trace a line or open an older version

```sh
forkrock --trust file src/search.ts
forkrock --trust blame src/search.ts HEAD
forkrock --trust blame src/search.ts HEAD --first-parent
forkrock --trust lines src/search.ts 42 45 HEAD
forkrock --trust versions src/search.ts HEAD --patch
forkrock --trust compare v1 v2 old.ts src/search.ts
```

1. Choose `:disk` (the default for file access), `:index` or a commit. You can read a revision without checking it out. Use the file's path at that revision.
2. Standard Blame shows the last edit. With `--first-parent` you can see when a line entered a branch. The label includes its original path and line. A local marker refers to the selected layer. Check the index and disk separately.
3. Refine Blame with `-w`, `-M`, `-C`, `--ignore-revs-file=PATH` or `--highlight=AUTHOR`. These options can change attribution or highlighting. Use `--full` to display a large file in full.
4. For `lines`, supply the first and last line numbers starting at one. If local lines map ambiguously, ForkRock shows the block for comparison. A completely new line has no predecessor.
5. The `versions` timeline starts at `HEAD` by default. ForkRock detects renames heuristically for each commit–parent pair. Use `--exact` to follow one name, `--copies` to detect copies, `--oldest` to reverse the traversal, `--all` to include other branches, tags and worktrees, or `--reflog` to include available reflog entries. Check the boundaries when a file was deleted and recreated.

## Limits

ForkRock disables implicit downloads of missing objects. Remote-tracking refs reflect the last locally available snapshot. In a shallow clone, the earliest visible revision can be newer than the file.

Binary files and LFS pointers have version history without line-by-line Blame. Snapshot searches skip files larger than 8 MiB. A result that reports skipped data cannot establish that a term is absent. If one Git command's output exceeds 192 MiB, narrow the scope.
