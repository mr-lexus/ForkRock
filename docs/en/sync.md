# Fetch, push and pull

[ForkRock](../../README.md) · English / [Русский](../user/sync.md)

The button at the top right shows **Fetch** when the branches match, **Push** when your branch is ahead and **Pull** when it is behind.

To fetch without pushing or pulling, click `▾` to the right of the counters, check the remote name and address, then choose **Fetch once**. You can also press `F5`. Use **Add remote** if the repository has no remotes. To pick a specific remote, press `F4` and select its **Fetch** entry.

![Fetch menu for origin showing Fetch once, automatic Fetch and Manual Fetch](../screenshots/fetch.png)

*The remote in this example is a local test repository. **Fetch once** refreshes its branches without enabling periodic requests.*

## Read the counters

Suppose `feature/routes` tracks `origin/routes`. After a fetch, the top bar reads `Compare ↑3 ↓7`.

- Click `↑3` to see the three commits unique to your branch.
- Click `↓7` to see the seven commits unique to `origin/routes`.
- Both counts cover the full branch history, including other authors' commits.
- `↑0 ↓0` means the tips matched at the last update. `↑? ↓?` means ForkRock cannot compare them right now.

To compare with a different branch such as `develop`, open [Branches](branches.md) with `F6` or press `F7`. This leaves your upstream unchanged.

## Refresh remote branches

**Fetch once** updates your local view of the remote in the background. You can keep reading files and history. To cancel, press `F5` and choose **Stop Fetch**. Check the updated state before your next operation.

**Enable automatic Fetch every 5 min** asks permission for the selected remote. Check its address and press uppercase `Y` to confirm. ForkRock fetches immediately, on subsequent project opens and every five minutes while the project stays open. An open menu or confirmation prompt can delay the next check. Enable this only for projects and remotes you trust.

This permission covers linked worktrees in the same project. An address change requires fresh approval. With automatic Fetch enabled, `F5` can fetch immediately. To turn it off, press `F4`, choose **Fetch** for the remote, then **Disable automatic Fetch**.

In a wide window the top bar shows the remote name and the age of the last successful fetch recorded by ForkRock. Read `now` as less than a minute ago, `5m` as five minutes ago and `2h` as two hours ago. `never` means ForkRock has no recorded success. In a narrow window check `F4`.

If the remote is unavailable, the previous data stays visible. Choose **Retry Fetch** to try again. A background fetch cannot prompt for a password. To sign in, choose **Manual Fetch** and confirm the Git command. Use manual fetch if you have a custom SSH command.

Background fetch leaves your current branch, working files, index and `FETCH_HEAD` unchanged. It skips tags and submodules and retains stale tracking references. If the remote no longer advertises your branch, check `F4`. To remove stale references for `origin`, review the separate command `:fetch origin prune`.

## Send or integrate commits

Click **Push** or **Pull** to review the operation directly. To open the full sync menu, press `F4` or select it from the `▾` menu.

| Action | What to check |
|---|---|
| **Publish** | Choose a remote. Confirm publishing the branch, then confirm the upstream setting separately. |
| **Set upstream** | Select the remote branch to track. Its name can differ from the local branch name. |
| **Push** | Check the destination URL and branch before confirming the push. |
| **Pull** | Confirm the fetch for the remote branch first. Review and confirm the fast-forward separately if one is possible. |
| **Compare** | Inspect both sides. Choose Merge or Rebase. Review the refreshed state before confirming integration. |
| **Resolve conflicts** | Open [Resolve](conflicts.md). Check the resulting files and index before continuing. |

If the branches change during a fetch, review the available actions again. Cancelling integration keeps the fetched data. After a successful merge or rebase ForkRock marks that method as **preferred** for this project. You still decide when to integrate or push.

[Terminal controls](interface.md) · [Git operations](operations.md)
