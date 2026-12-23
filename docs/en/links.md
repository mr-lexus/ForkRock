# Open a repository in the browser

[ForkRock](../../README.md) · English / [Русский](../user/links.md)

The `link` command builds an HTTPS URL from a Git remote's fetch URL. ForkRock prepares the preview locally. Opening a pull request or merge request form leaves the branch untouched. Publish the branch separately and submit the form in your browser.

## Check the destination

In ForkRock, enter `:link origin repo`. Review the host, project path, and any branch or commit in the URL. Press `Y` to send it to the browser or `Esc` to go back. ForkRock requires another preview if the destination changes before confirmation.

In a shell, run the first command to print the URL. After reviewing it, add `--yes` before `link` to open it.

```sh
forkrock --trust link origin branch feature/search
forkrock --trust --yes link origin branch feature/search
```

Each invocation computes the URL again. The CLI does not retain the previous preview. To approve a specific URL in the same session, use the terminal interface.

| Command in ForkRock | Destination |
| --- | --- |
| `:link origin repo` | Repository home page |
| `:link origin branch` | Current branch |
| `:link origin branch release/1` | A branch specified by its short name |
| `:link origin commit` | The commit at `HEAD` |
| `:link origin commit HEAD~2` | Two commits back along the first parent |
| `:link origin pr feature/search develop` | [GitHub pull request form](https://docs.github.com/en/pull-requests/reference/using-query-parameters-to-create-a-pull-request) from `feature/search` into `develop` |
| `:link origin mr feature/search develop` | [GitLab merge request form](https://docs.gitlab.com/topics/git/merge/) for the same branches |

Replace `origin` with your remote name. For `pr` and `mr`, the source comes first, then the target. You can omit the target or both branches. The default source is the current local branch. If `HEAD` is detached, supply a source branch explicitly. Check the target on the server before submitting the form.

## Use a self-hosted server

ForkRock recognizes `github.com` and `gitlab.com`. For any other host, supply its exact name and the matching template. Approval applies to this invocation only.

```sh
forkrock --trust link --host code.example.org github origin pr fix/parser main
forkrock --trust link --host lab.example.org:8443 gitlab origin mr fix/parser develop
```

The host must match your remote. For an HTTPS remote, the port must also match. For SSH, give the HTTPS port of the web interface. For example, the second command works with an SSH remote at `ssh://git@lab.example.org:2222/group/project.git` and a website on port `8443`.

GitLab permits nested groups. ForkRock encodes special characters, including `/` in branch names. It drops the original URL's username, password, and query parameters.

## Troubleshooting

- Check that the remote has a single fetch URL. Supported forms include HTTPS, SSH, `git@host:group/project.git`, and `git://`. Local paths and unknown templates are unsupported.
- Check that the branch or commit is published and accessible to your account. The preview does not contact the server to check for it.
- ForkRock requests browser navigation through `explorer` on Windows, `open` on macOS, or `xdg-open` on Linux. In WSL it tries `wslview` first. If no window opens, copy the reviewed URL from the preview.

You can browse [history](history.md) and work with Git locally without an account on a hosting service.
