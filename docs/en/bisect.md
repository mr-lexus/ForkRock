# Find the commit that introduced a regression

[ForkRock](../../README.md) · English / [Русский](../user/bisect.md)

ForkRock uses `git bisect` to narrow the range between a known good commit and a known bad commit. It checks out candidates in a separate Git worktree. Your original branch, index and working files stay in place.

**Use a trusted project.** The test worktree shares Git objects, branches and configuration with the original. Checking out old code can run filters and hooks. Tests run with your permissions and can change files outside the worktree.

## Use the terminal interface

![Bisect with Good and Bad selected before the session starts. The left pane lists start, test and run](../screenshots/bisect.png)

Both endpoints are set in this example. The message `No ForkRock bisect session in this repository` means that you still need to confirm `start`.

1. Open **2 History**. Select the known good commit and press uppercase `G`. Select the known bad commit and press uppercase `B`.
2. Open **Actions** in the top right or press `F10` or `;`. Choose **Find a regression · Bisect**. In normal mode, `4` opens this screen directly. Select `start`, press `Enter`, check both endpoints and confirm with `Y`.
3. Test the candidate in the worktree shown. Use `Ctrl+O` to return from the report. Press lowercase `g` if the candidate is good, `b` if it reproduces the bug or `s` to skip it.
4. Press `t` to run a command once or uppercase `R` to automate the search. Enter the program and arguments, review the command and confirm. Press `Esc` to request cancellation.
5. On the Bisect screen, press `o`, double-click `result` or run `:bisect result`. If Git found one commit, ForkRock opens its details.
6. If skips left multiple candidates, select one with `j` or `k` and press `Enter`, or double-click it. **History** opens with a `rev:` filter. Inspecting a candidate leaves all marks unchanged. The candidate could still be good.
7. Press `Ctrl+O` to return to the same row. Press it again to return to Bisect if you opened the list there.

Read the journal with `:bisect log`. End the session with `:bisect reset`. To remove the clean test worktree, then run `:bisect cleanup`.

## Start from a shell

Verify that the newer version reproduces the bug and the older version does not. If the bug has appeared and disappeared several times, narrow the range first. For an intermittent failure, recheck each candidate manually.

1. Choose two commits. In this example the tag `v1.0` is good and `HEAD` is bad. Substitute your own revisions.
2. Start the search from the project directory. ForkRock takes **good first, bad second**.
3. Read the `Worktree` path and the `Candidate` commit ID. If Git can answer immediately, you will see `First bad commit` instead of `Candidate`.

~~~sh
forkrock bisect start v1.0 HEAD
forkrock bisect status
~~~

From another directory, put the repository path before the command, as in `forkrock --repo "/path/to/project" bisect status`. ForkRock requires a non-shallow repository. The good commit must be an ancestor of the bad one. ForkRock does not fetch missing history for you.

Each user profile supports one active ForkRock bisect session per repository. A regular `git bisect` session in another worktree stays independent.

## Mark a candidate manually

Test the program in the directory shown under `Worktree`. Keep issuing ForkRock commands from the original project. Choose one command for the current candidate.

| Test result | Command |
| --- | --- |
| The bug is absent | `forkrock bisect good` |
| The bug reproduces | `forkrock bisect bad` |
| This version cannot be tested | `forkrock bisect skip` |

ForkRock checks out the next candidate or reports a result. For a single test, try `forkrock bisect test cargo test`. It runs in the test worktree and displays the output. You decide how to mark the commit. Inspect unfamiliar historical code before executing it.

## Automate the search

`run` authorizes repeated calls to one program across different revisions. Check the program's exit code on both endpoints first. Keep the test program outside the repository when possible and pass its path explicitly.

~~~sh
forkrock bisect run --timeout 120 /opt/checks/reproduce
~~~

On Windows, use a command such as `forkrock bisect run --timeout 120 C:\Checks\reproduce.exe`. Substitute a program on your machine. For a script, name its interpreter first. ForkRock passes arguments directly to the program. It does not interpret shell built-ins, redirections or pipelines. A bare program name resolves through absolute `PATH` entries outside the test worktree. Give an explicit relative path to run a program from the checkout itself.

| Exit code or event | ForkRock action |
| --- | --- |
| `0` | Mark good |
| `1` | Mark bad |
| `125` | Skip |
| Any other code, signal, timeout or launch failure | Pause without marking the candidate |

The default timeout is 300 seconds per revision. Allowed values range from 1 to 86,400 seconds. Tests inherit a limited set of environment variables and have no standard input. For a single test, ForkRock displays up to 32 KiB each from stdout and stderr.

A build failure may be unrelated to the bug. For example, exit code `101` from `cargo test` needs investigation. If you are tracking a specific behavior, return `1` only when you reproduce it and `125` for a revision you know you cannot test. If the regression is a broken build, design the check around that failure.

## Read the result and finish

- **First bad commit** identifies the result. It can differ from the last commit you tested. Open the reported ID in [History](history.md).
- **Possible first bad commits** lists the candidates left after skips. For example, if B is the only commit between good A and bad C and you skipped B, either B or C could have introduced the bug.
- `forkrock bisect log` shows the endpoints, marks and test outcomes. Read it before cleanup.

1. Run `forkrock bisect reset` to end the session and keep the test directory.
2. Move any files you need elsewhere. Stop external programs that use this directory.
3. Run `forkrock bisect cleanup` only if you want to remove the clean test worktree. ForkRock preserves a worktree with local edits, untracked files or ignored files. If its detached `HEAD` is the only reference to the commit, save it on a branch first. Starting a new session leaves any previous worktree on disk.

Verifying a large worktree can take time. Filters, line ending conversion or the `ident` attribute can make Git report a clean worktree even after the bytes have changed. ForkRock checks tracked file contents against a saved checksum. If it differs, preserve your edits elsewhere. Remove the worktree only after verifying that all needed files are safe.

## Recover after an interruption

Use `Esc` in the terminal interface to stop a test. In the shell, `Ctrl+C` may stop the client before its child processes exit. Verify that they have stopped. If a session from an older version lacks a checkout checksum, use `recover` before `reset`. ForkRock will leave the old directory in place.

1. Run `forkrock bisect status` and `forkrock bisect log`. A `journal only` warning means the report comes from the last saved record. Check the actual worktree path and Git state.
2. If a file such as a local `.env` blocks checkout, preserve it outside the test worktree. Run `forkrock bisect resume`. ForkRock checks the current step and tries to complete the interrupted operation. Tests do not restart automatically.
3. If the process died during a test, verify that all descendants stopped. If Git state is missing or the directory was replaced, run `forkrock bisect recover`. ForkRock preserves the old directory, creates another and replays confirmed marks until the first mismatch. Keep the previous path for reference.
4. After checking the state, continue manually or explicitly start `run` again.

You can inspect a session from two terminals. Only one command can write to it at a time. Avoid switching commits manually or running `git bisect` yourself inside the test worktree. Verify a worktree's identity before removing it.
