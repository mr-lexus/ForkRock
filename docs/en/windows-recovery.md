# Restore the Windows terminal

[ForkRock](../../README.md) · English / [Русский](../user/windows-recovery.md)

When you quit with `q` or ForkRock handles an error, it restores the console input and output modes and shows the cursor. If the cursor was hidden when you started, use the wrapper below to restore its original state. A process that Windows forcibly terminates cannot run its own cleanup code.

## If ForkRock has already stopped

1. Open a new terminal tab and go to the project directory. Save any output you need from the old tab before closing it.
2. Run `git status` and `forkrock worktrees`. Check that you have the right worktree.
3. In a trusted project, run `forkrock --trust op recovery`. If you were looking for a regression, also run `forkrock bisect status`. Compare the journal with the files, index and history.
4. Check whether Git or an external tool is still running. Leave active lock files in place. Before repeating a commit or push, check whether it already succeeded.

## Protect the next session

In an interactive Windows console, launch ForkRock through [Start-ForkRock.ps1](../../scripts/Start-ForkRock.ps1). The parent PowerShell process saves the console settings, restores them when the child exits and returns the child's exit code.

1. Read the script. Save it alongside a verified `forkrock.exe` in a trusted directory. Follow your organization's script execution policy.
2. Open PowerShell in the project directory. Replace the paths below with the absolute paths on your machine.

~~~powershell
& 'C:\Tools\ForkRock\Start-ForkRock.ps1' -Program 'C:\Tools\ForkRock\forkrock.exe'
~~~

The wrapper must stay running. Closing the terminal, terminating the shell or losing power prevents restoration. Run it outside other full-screen applications, with no input or output redirection. The wrapper does not undo Git operations.

The wrapper was tested in isolated ConPTY sessions on Windows x64 with Windows PowerShell 5.1 and PowerShell 7.7. Checks covered console modes, cursor size and position, screen text and attributes after normal exit and forced termination of the child. The worktrees and indexes were unchanged.
