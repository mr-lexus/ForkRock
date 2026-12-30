# Suggest a commit message

[ForkRock](../../README.md) · English / [Русский](../user/ai.md)

ForkRock can draft a message from staged changes. Generation is off by default. You can write a message offline without an account. ForkRock treats the model's response as text. Creating a commit takes a separate action.

## Connect through Settings

Open **Settings → AI** or press `F8` in the commit editor. Choose **ChatGPT** for browser sign-in. Choose **Codex CLI** or **Claude Code CLI** to use an installed client. Opening the list does not run a client or send requests.

- **Claude Code CLI** and **Codex CLI**. Check the detected path or use **Browse for executable**. Windows requires the native `.exe` file outside the project. ForkRock rejects `.cmd` and `.bat` launchers. Follow the [verification steps](#external-clients) below.
- **ChatGPT**. Sign in through your browser, check the session or sign out. This session is independent of Codex CLI.
- **OpenAI API** and **Anthropic API**. Select the environment key or enter a key in the masked **API key (BYOK)** field. API usage has separate billing.
- **Compatible API**. Enter an HTTPS address and an optional key. Changing the address requires selecting a key source again.
- **Local model**. Use an address on `127.0.0.1` or `[::1]`. Check that the server handles requests locally. Setting `FORKROCK_AI_LOCAL_ONLY` restricts the menu to this profile.

Entered keys last until you exit. To keep a key, enable **Save next key in system store** before entering it. If the store is unavailable, enter the key again for the current session. To delete a saved key, select **Use saved key**, then **Forget saved key**.

### Choose and test a model

1. For ChatGPT, OpenAI API, Anthropic API, Compatible API and Local model, select **Choose a model from server**. Check the destination and confirm **Load models**. ForkRock requests the catalog from the selected server without sending project data. Type to filter the results.
2. If the server does not list your model, enter its ID in **Model**. For Codex CLI and Claude Code, use the model ID shown by the client.
3. To verify actual access, choose **Test model**. Once you confirm, ForkRock sends a short test without project data. The provider may charge for it. A model listing or successful sign-in alone does not confirm generation access.
4. Select **Save & use this connection** to remember the profile and model across projects. Testing is optional. Sending a patch requires separate approval.

## Review a suggestion in ForkRock

1. Open **Changes** and check the selection mode. If it says **For commit**, press `m` to switch to **Git index**. Stage the files, hunks, or lines you want described. **The default request covers the entire index**, including changes staged by another Git client. The private checkboxes in **For commit** do not affect the request.
2. Run `:workflow`. Read the rules and check their source. A project rule file can change when you switch branches.
3. Press `F8` or `Space a` and choose **Generate from Git index**. You can also use `:ai local --model NAME --local-only` with the ID of an installed local model.
4. Review the destination, model, billing source, rules, patch, and exclusions. Press `Esc` to cancel or `Y` to approve one request. Another request may incur another charge.
5. You can browse history and switch files or worktrees while generation runs. Use `:stop-ai` to stop waiting. In normal mode, `Esc` also works if no other task is active. The provider may still charge for a request it received.
6. When the status bar shows **AI ready**, return to the original worktree and branch. Use `Space c` or `:proposal` to compare the suggestion with your saved draft. Pressing `c` alone opens your regular draft.
7. Choose a command from the table below. The edit commands open the commit editor. Review the final text, selection mode, and patch together.
8. **Pressing `Ctrl+S` or clicking Commit to … creates a local commit immediately.** Press `Esc` in the editor to save just the draft.

| Command | Effect |
| --- | --- |
| `:apply-ai` | Edit the full suggestion. |
| `:ai-title` | Use the suggested subject and keep the draft body. |
| `:ai-body` | Keep the draft subject and use the suggested body. The suggestion must include a body. |
| `:append-ai` | Add the full suggestion after the draft. |
| `:drop-ai` | Dismiss the suggestion and leave the saved draft alone. |

ForkRock runs one request at a time. The result stays in memory until you quit or run `:drop-ai`. A reply arriving in the background leaves your current view and text alone. If the saved draft, index, rules, or request details change, ForkRock rejects the stale suggestion. Dismiss it with `:drop-ai` and review a fresh preview.

If the index is empty, stage changes first. Resolve any [index conflicts](conflicts.md) before generating a message. If the model returns `NEEDS_CONTEXT`, ForkRock reports that it received no usable suggestion. Add a short goal with `--intent` or revise the staged patch. An authentication error, interrupted stream, or usage limit stops the request. ForkRock never switches billing profiles automatically.

## Preview and approve from a shell

This example uses a Chat Completions server on your machine. Replace `NAME` with your model ID. The first invocation prints a preview without contacting the provider.

```sh
forkrock --trust ai local --model NAME --local-only --ticket PP-418 --intent "Fix body search"
```

Read the entire preview. To send it once, replace `HASH` with the approval hash printed at the end. Keep the profile and all options identical.

```sh
forkrock --trust --yes ai --approve HASH local --model NAME --local-only --ticket PP-418 --intent "Fix body search"
```

If the hash differs, review the new preview. Never pipe the hash into the approval command automatically. The CLI writes the suggestion to the terminal. Treat scrollback and CI logs as possible copies of the displayed content.

| Option | Meaning |
| --- | --- |
| `--model NAME` | Model ID. Set a default with `FORKROCK_AI_MODEL`. |
| `--intent TEXT` | Brief reason for the change. Omit confidential details. |
| `--ticket ID` | Confirmed issue ID. ForkRock does not send the full branch name automatically. |
| `--exclude PATH` | Omit an exact path from the request and keep it staged. Repeat for more paths. For a rename, either path works. |
| `--amend` | Describe the proposed replacement commit relative to the original commit's parent. For a merge, add `--parent N`. Parent numbers start at 1. |
| `--trees BEFORE AFTER` | Describe one group of changes using the two full tree object IDs from its plan. Verify the group before sending. Incompatible with `--amend`. |
| `--workflow ABSOLUTE_PATH` | Choose a rules file for this request. |
| `--endpoint URL` | Set the server for `local` or `compatible`. Built-in providers have fixed endpoints. |
| `--local-only` | Restrict generation to the `local` profile. To enforce this across invocations, set `FORKROCK_AI_LOCAL_ONLY`. Even an empty value enables it. |

## Choose a provider and billing source

The `local` profile defaults to `http://127.0.0.1:11434/v1`. For `local` or `compatible`, set a base URL with `--endpoint` or `FORKROCK_AI_ENDPOINT`. ForkRock appends `/chat/completions` if missing. The HTTP client disables proxies and redirects.

| Profile | Access and usage |
| --- | --- |
| `local` | HTTP or HTTPS on `127.0.0.1` or `[::1]` only. ForkRock sends no key. Check that the server runs the model locally. Even [Ollama can forward requests to the cloud](https://docs.ollama.com/cloud). |
| `compatible` | An HTTPS Chat Completions endpoint with terms and limits set by its operator. If you use `FORKROCK_AI_KEY`, pin the approved URL in `FORKROCK_AI_ENDPOINT`. The CLI rejects a different URL. |
| `openai` | Responses API with `OPENAI_API_KEY`. [API billing is separate from ChatGPT subscriptions](https://help.openai.com/en/articles/9039756-managing-billing-for-chatgpt-and-the-api-platform). |
| `anthropic` | Messages API with `ANTHROPIC_API_KEY` and [Claude Console limits](https://platform.claude.com/docs/en/api/rate-limits). |
| `chatgpt` | [Sign in with ChatGPT](https://developers.openai.com/siwc/quickstart) and grant permission to use your plan or credits. Access depends on your account and permissions. |
| `codex` | A verified external Codex CLI installation signed in with ChatGPT. |
| `claude` | A verified, unmodified Claude Code CLI installation signed in with Claude.ai, with the applicable commercial terms accepted. |

**Keep keys out of arguments, rule files, repositories, and logs.** For shell commands, provide them in a protected process environment. Each API profile uses its own credentials. Never borrow another user's tokens or copy CLI sign-in files.

### Direct ChatGPT sign-in

```sh
forkrock ai login chatgpt
forkrock ai status chatgpt
forkrock ai logout chatgpt
```

Run `login` in an interactive terminal. Open the displayed URL in your own browser and complete sign-in within three minutes. The browser must be able to reach the callback address on `127.0.0.1` on the machine running ForkRock. SSH, WSL, and containers may require additional setup. Keep the login URL private.

Check the permissions you granted and [review ChatGPT usage](https://chatgpt.com/settings/usage). The `status` command reports the local session state. ForkRock checks model access before submitting repository data. Each local profile holds one registration. When finished, use `logout` to remove local tokens. If ForkRock cannot confirm revocation on the server, disconnect the app in ChatGPT settings.

ForkRock stores session data in `forkrock/account/chatgpt.json` under the local application data directory. Typical roots are `%LOCALAPPDATA%` on Windows, `~/Library/Application Support` on macOS, and `$XDG_DATA_HOME` or `~/.local/share` on Linux. ForkRock does not encrypt this file. Restrict access with OS permissions and keep it out of shared or synchronized project directories.

### External clients

ForkRock blocks external clients until the installation is verified. An external program may add its own instructions, use tools, or read files. An empty temporary directory and a read-only mode cannot guarantee isolation.

1. Choose **Show SHA-256** to read the executable without running it. Compare the digest with that of a build independently verified to isolate tools. If it matches, use **Enter trusted SHA-256** to enter the verified value. Changing the path clears this value.
2. For Claude Code, confirm the applicable terms if accepted. Sign in through the CLI.
3. Choose **Check CLI sign-in** to verify the account without calling a model. If a configuration conflict occurs, check the named environment variable and the billing source. Administrator overrides still apply.

Verify the exact installation and organization policies with synthetic data. Check billing, hooks, MCP connections, project reads, command execution, and session persistence. Repeat the checks after configuration changes. A file hash only confirms that the executable has not changed.

- For [Codex CLI](https://learn.chatgpt.com/docs/non-interactive-mode), the administrator sets `FORKROCK_CODEX_BIN` to the absolute path and `FORKROCK_CODEX_VERIFIED_SHA256` to the SHA-256 of the verified executable. ForkRock checks the sign-in type and the options for an ephemeral run. API keys and provider overrides can block this profile.
- For [Claude Code](https://code.claude.com/docs/en/legal-and-compliance), review Anthropic's terms first. Once the applicable agreement is in place, configure `FORKROCK_CLAUDE_COMMERCIAL_TERMS=accepted`, `FORKROCK_CLAUDE_BIN`, and `FORKROCK_CLAUDE_VERIFIED_SHA256`. The CLI must support disabling built-in tools, MCP, and session persistence. ForkRock rejects conflicting credentials such as `ANTHROPIC_API_KEY` because they can change the billing source.

## Rules, data, and limits

ForkRock checks rule sources in order. An invalid file stops the request.

1. `--workflow` for this request
2. `FORKROCK_WORKFLOW_PATH`
3. `COMMIT_WORKFLOW.md` in the active worktree
4. The built-in template

Use absolute paths for explicitly selected files. The project rules must be a regular UTF-8 file without a symlink. To change the language or conventions, edit the rules and review the next preview.

The default patch includes staged lines and their context. Untracked files and unstaged edits stay out of it. ForkRock may omit generated files, large or binary patches, and content with possible secrets. **Secret detection can miss values.** Read the rules, context, paths, exclusions, and response yourself.

| Limit | Maximum |
| --- | --- |
| Rules file | 64 KiB |
| Patch per file | 128 KiB |
| Request | 256 KiB |
| Protocol response | 1 MiB |
| Suggested message | 16 KiB |

A model may have lower limits. Cancellation stops waiting for a response. It cannot retract data already delivered or reverse charges.

**Test coverage.** Automated tests use synthetic data and a local HTTP server. They cover staged changes, cancellation, blocked redirects, provider errors, and response parsing. Verify actual accounts, billing plans, browser sign-in, installed CLIs, and isolation on your system separately.
