use super::{Section, Topic};

impl Topic {
    pub(in crate::ui) fn sections(self) -> &'static [Section] {
        match self {
            Self::Start => &[
                (
                    "Move around",
                    &[
                        ("1", "Review file changes"),
                        ("2", "Browse commit history"),
                        ("3", "Explore branches"),
                        ("4", "Open linked worktrees"),
                        ("5", "Browse stashes · n New · ; Actions"),
                        ("Ctrl+O", "Return to the previous view"),
                    ],
                ),
                (
                    "Everyday actions",
                    &[
                        ("F2", "Open another repository"),
                        ("F3", "Switch branches"),
                        ("F4", "Sync with a remote"),
                        ("F5", "Fetch updates"),
                        ("F7", "Compare branches"),
                    ],
                ),
                (
                    "Inside a view",
                    &[
                        ("↑ / ↓", "Move through a list"),
                        ("j / k", "Move down or up · Russian layout о / л works too"),
                        ("Enter", "Open the selected item"),
                        ("Tab", "Focus the next pane"),
                        ("Ctrl+W z", "Zoom or restore the pane"),
                        ("Esc", "Go back or cancel"),
                    ],
                ),
                (
                    "Find a command",
                    &[
                        ("Ctrl+P", "Search the command palette"),
                        ("F9", "Open the menu bar"),
                        ("Space m", "Open the File menu"),
                        (";", "Show actions for this item"),
                        ("/", "Filter a list or find text"),
                        ("Space /", "Search the full history"),
                        (":", "Type a command, then Tab to fill"),
                    ],
                ),
                (
                    "General",
                    &[
                        ("?", "Open or close Help"),
                        ("Ctrl+I", "Go forward"),
                        ("Ctrl+R", "Refresh the repository"),
                        ("q", "Quit ForkRock"),
                    ],
                ),
                (
                    "Keys and commands",
                    &[
                        ("Shift", "Use Shift for capital letters"),
                        ("Space g", "Press Space, release it, then g"),
                        (":help", "Type the colon too, then Enter"),
                        ("\"a b\"", "Quote paths containing spaces"),
                    ],
                ),
            ],
            Self::Changes => &[
                (
                    "Choose what to commit",
                    &[
                        (
                            "Ctrl+click",
                            "Add or remove a file from the highlighted group",
                        ),
                        ("Shift+click / Shift+↑↓", "Highlight a range of files"),
                        (
                            "Ctrl+A",
                            "Select all filtered files without changing checkboxes",
                        ),
                        (
                            ";",
                            "Stage, unstage, stash, copy, ignore or discard highlighted files",
                        ),
                        (
                            "Ignore…",
                            "Choose a file, folder, extension or custom pattern",
                        ),
                        ("Stop tracking", "Keep file on disk and add a project rule"),
                        (
                            "Settings",
                            "Open Git · Ignore rules to manage project and local patterns",
                        ),
                        ("x", "Toggle a file, block or selection"),
                        ("X", "Toggle all listed files"),
                        ("p", "Toggle one changed line"),
                        ("m", "Switch selection mode"),
                        ("v", "Start or end a line selection"),
                    ],
                ),
                (
                    "Inspect the changes",
                    &[
                        ("d", "Cycle Disk, Index and Total"),
                        ("Disk", "Compare the file with the index"),
                        ("Index", "Compare the index with HEAD"),
                        ("Total", "Compare the file with HEAD"),
                        ("D", "Switch unified and split views"),
                    ],
                ),
                (
                    "Write a commit",
                    &[
                        ("c", "Open the commit message"),
                        ("Enter", "Insert a new line in the draft"),
                        ("Ctrl+S", "Create the reviewed local commit"),
                        ("Esc", "Save the draft and return"),
                        (":drafts", "Inspect saved drafts"),
                    ],
                ),
                (
                    "Stage and unstage",
                    &[
                        ("s", "Stage the disk change"),
                        ("u", "Unstage the index change"),
                        ("Y", "Confirm the displayed action"),
                        ("Esc", "Cancel without applying"),
                        (":recovery", "Inspect the operation journal"),
                    ],
                ),
            ],
            Self::Diff => &[
                (
                    "Read a patch",
                    &[
                        ("D", "Toggle side-by-side diff"),
                        ("W / :wrap", "Toggle wrapping for long lines"),
                        ("L", "Cycle line numbers"),
                        ("Ctrl+↓ / Ctrl+J", "Next change in the diff"),
                        ("Ctrl+↑ / Ctrl+K", "Previous change in the diff"),
                        ("Ctrl+← / Ctrl+H", "Focus the panel on the left"),
                        ("Ctrl+→ / Ctrl+L", "Focus the panel on the right"),
                        ("h / l", "Scroll sideways"),
                        ("Shift+wheel", "Scroll sideways over the diff"),
                        ("> / <", "Show 20 hidden lines from the top / bottom"),
                        ("z", "Expand or fold the nearest block"),
                    ],
                ),
                (
                    "Copy and select",
                    &[
                        ("Y", "Copy the relative file path"),
                        ("v", "Start a line selection"),
                        ("y", "Review the selected text or lines before copying"),
                        ("Double-click", "Select a word in the diff"),
                        ("p", "Pick a changed line for commit"),
                        ("Drag", "Select text or paint checkboxes"),
                    ],
                ),
                (
                    "Trace a file",
                    &[
                        ("Enter / i", "Full screen · p for pixels, Esc to close"),
                        (":image PATH [REV]", "Open a disk, :index or commit image"),
                        ("Space p", "Open a path such as src/lib.rs#L42"),
                        ("Space b", "Toggle file and blame views"),
                        ("Space h", "Show file versions"),
                        ("Space l", "Trace the selected lines"),
                        (":42", "Jump to line 42 in a file"),
                    ],
                ),
                (
                    "Numbering and layout",
                    &[
                        (":numbers focus", "Show numbers when focused"),
                        (":numbers off", "Hide line numbers"),
                        (":numbers always", "Keep line numbers visible"),
                        ("Ctrl+W z", "Zoom the active pane"),
                        ("Wheel", "Scroll the pane under the pointer"),
                    ],
                ),
            ],
            Self::History => &[
                (
                    "Inspect a commit",
                    &[
                        ("Enter", "Open files, then patch, then file"),
                        ("i", "Open the image preview full screen"),
                        ("Tab", "Cycle commits, files and patch"),
                        ("Shift+↑ ↓", "Extend the commit range"),
                        (";", "Show commit or file actions"),
                        (":parent N", "Choose a merge parent"),
                    ],
                ),
                (
                    "Read the graph",
                    &[
                        ("g", "Toggle graph and list in History"),
                        ("Space g", "Toggle the graph from any view"),
                        ("All refs", "Include unmerged branches and tags"),
                        ("HEAD", "Follow the current commit"),
                        (":more", "Load 1,000 more commits"),
                    ],
                ),
                (
                    "Graph symbols",
                    &[
                        ("●", "Ordinary commit"),
                        ("◉", "Merge with multiple parents"),
                        ("◆", "Root commit"),
                        ("◇", "Shallow history boundary"),
                        ("⋮", "Count of hidden commits"),
                    ],
                ),
                (
                    "Move or undo a change",
                    &[
                        (
                            "Cherry-pick",
                            "Choose a target in Actions and preview conflicts",
                        ),
                        ("Revert", "Review a commit that undoes a change"),
                        ("Copy SHA", "Copy the selected commit ID"),
                        ("Ctrl+O", "Return to the previous view"),
                    ],
                ),
            ],
            Self::Search => &[
                (
                    "Find text",
                    &[
                        ("/", "Filter the current list or search a file"),
                        ("n / N", "Next or previous match in text"),
                        ("Space /", "Search across history"),
                        (":search QUERY", "Run a history query"),
                    ],
                ),
                (
                    "Query examples",
                    &[
                        ("path:src/", "Changes under src"),
                        ("author:Alex", "Commits by Alex"),
                        ("diff:\"parse\"", "Changed lines containing parse"),
                        ("scope:all", "Include refs and worktree heads"),
                    ],
                ),
                (
                    "Reuse a query",
                    &[
                        (":save NAME", "Name the current query"),
                        (":load NAME", "Run a saved query"),
                        (":queries", "List saved and recent queries"),
                        (":privacy", "Toggle recent query history"),
                    ],
                ),
                (
                    "Look up a revision",
                    &[
                        (":show OID", "Inspect the commit and patch"),
                        (":contains OID", "Check which refs include it"),
                        (":equivalent OID TARGET", "Look for an equivalent patch"),
                        (":origin REF BASE", "Investigate where a ref diverged"),
                    ],
                ),
            ],
            Self::Branches => &[
                (
                    "In the branch list",
                    &[
                        ("3 / F6", "Open the branch list"),
                        ("n", "Create a local branch"),
                        ("s", "Switch branches"),
                        ("H", "Browse branch history"),
                        ("C", "Compare with the current branch"),
                    ],
                ),
                (
                    "Sync and compare",
                    &[
                        ("F3", "Search branches · Tab for New branch and Actions"),
                        ("F4", "Open sync actions"),
                        ("F5", "Fetch from a remote"),
                        ("F7", "Choose a comparison target"),
                        (":remote-list", "List configured remotes"),
                    ],
                ),
                (
                    "Compare revisions",
                    &[
                        (":compare A B", "Compare two trees"),
                        (":compare-base A B", "Compare from the common base"),
                        (":series A..B C..D", "Compare two commit series"),
                        (":reflog [REF]", "Inspect recent ref changes"),
                    ],
                ),
                (
                    "Integrate changes",
                    &[
                        (":ff REV", "Fast-forward the current branch"),
                        (":merge REV", "Review a merge"),
                        (":squash REV", "Combine changes before committing"),
                        (":rebase REV", "Replay commits on another base"),
                    ],
                ),
            ],
            Self::Worktrees => &[
                (
                    "Navigate checkouts",
                    &[
                        ("4", "Open Worktrees"),
                        ("Space w", "Show all linked checkouts"),
                        ("Enter", "Switch to the selected checkout"),
                        ("Space W", "Return to the previous checkout"),
                    ],
                ),
                (
                    "Organize the list",
                    &[
                        ("/", "Filter worktrees"),
                        (":pin", "Pin or unpin the current selection"),
                        (":alias NAME", "Give a checkout a local name"),
                        (":alias", "Clear its name"),
                    ],
                ),
                (
                    "Manage worktrees",
                    &[
                        (":wt-add DEST BASE [BRANCH]", "Create a linked checkout"),
                        (":wt-move PATH DEST", "Move a checkout"),
                        (":wt-lock PATH [REASON]", "Protect a checkout from pruning"),
                        (":wt-unlock PATH", "Release the lock"),
                    ],
                ),
                (
                    "Repair and clean up",
                    &[
                        (":wt-repair PATH", "Repair the worktree link"),
                        (":wt-remove PATH", "Review checkout removal"),
                        (":wt-prune", "Review stale registrations"),
                    ],
                ),
            ],
            Self::Review => &[
                (
                    "Take notes",
                    &[
                        ("r", "Mark the current change as reviewed"),
                        (":note", "Add a note to the current selection"),
                        (":review TEXT", "Record a review decision"),
                        (":reject TEXT", "Record why a change needs work"),
                    ],
                ),
                (
                    "Revisit a review",
                    &[
                        (":notes", "List review notes"),
                        ("]r", "Go to the next note"),
                        ("[r", "Go to the previous note"),
                        (":since", "Inspect changes since review"),
                    ],
                ),
            ],
            Self::Bisect => &[
                (
                    "Set the range in History",
                    &[
                        ("G", "Mark a known good commit"),
                        ("B", "Mark a known bad commit"),
                        ("Actions → Bisect", "Find a regression and choose Start"),
                        ("Ctrl+O", "Return from a report"),
                    ],
                ),
                (
                    "Classify a candidate",
                    &[
                        ("g", "The bug is absent"),
                        ("b", "The bug reproduced"),
                        ("s", "Skip an untestable revision"),
                        ("o", "Open the result"),
                    ],
                ),
                (
                    "Run a trusted test",
                    &[
                        ("t", "Test one revision"),
                        ("R", "Run a test series"),
                        ("Esc", "Request a stop"),
                        (
                            ":bisect run PROGRAM [ARGS]",
                            "Run the series in a linked checkout",
                        ),
                    ],
                ),
                (
                    "Test exit codes",
                    &[
                        ("0", "Good"),
                        ("1", "Bad"),
                        ("125", "Skip"),
                        ("Other", "Pause for investigation"),
                    ],
                ),
            ],
            Self::Ai => &[
                (
                    "Prepare a suggestion",
                    &[
                        (
                            "Settings → AI",
                            "Connect an account, API key, CLI or local model",
                        ),
                        (
                            "F8 / Space a",
                            "Generate from the Git index or review a suggestion",
                        ),
                        (
                            "Choose a model from server",
                            "Request a list without project data",
                        ),
                        ("Test model", "Send a separate test without project data"),
                        (
                            "API key",
                            "Hidden input, session only unless you select Save next key",
                        ),
                        (":workflow", "Inspect commit message rules"),
                        (":stop-ai", "Stop the current request"),
                        ("Space c", "Compare a ready suggestion"),
                        (":proposal", "Compare the suggestion and draft"),
                    ],
                ),
                (
                    "Use the suggestion",
                    &[
                        (":apply-ai", "Edit the proposed message"),
                        (":ai-title", "Use only the proposed title"),
                        (":ai-body", "Use only the proposed body"),
                        (":append-ai", "Append to the draft"),
                        (":drop-ai", "Dismiss the suggestion"),
                    ],
                ),
                (
                    "Connect a CLI",
                    &[
                        ("Program", "Choose a trusted executable outside the project"),
                        (
                            "Show SHA-256",
                            "Compare with an independently verified build before trusting the CLI",
                        ),
                        (
                            "Claude Code",
                            "Confirm the terms and sign in to Claude.ai in the CLI",
                        ),
                        ("Codex", "Sign in to ChatGPT in the Codex CLI"),
                        (
                            "Check CLI sign-in",
                            "Check the account separately from model access",
                        ),
                    ],
                ),
                (
                    "Profiles",
                    &[
                        (":ai PROFILE", "Review the exact request before sending"),
                        ("local", "Use a verified local model"),
                        ("compatible", "Use a compatible endpoint"),
                        ("openai / anthropic", "Use your own API key and billing"),
                        (
                            "chatgpt / codex / claude",
                            "Choose a connected account or CLI",
                        ),
                    ],
                ),
                (
                    "Options",
                    &[
                        ("--model NAME", "Choose a model"),
                        ("--endpoint URL", "Select the server"),
                        ("--local-only", "Restrict the endpoint to loopback"),
                        ("--intent TEXT", "Describe the goal"),
                        ("--ticket ID", "Add a ticket reference"),
                        ("--workflow ABSOLUTE_PATH", "Use rules from a file"),
                        ("--exclude PATH", "Exclude a path, repeat as needed"),
                        ("--amend [--parent N]", "Suggest an amended message"),
                        ("--trees BEFORE AFTER", "Compare two trees for the request"),
                    ],
                ),
                (
                    "Before sending",
                    &[
                        (
                            "Privacy",
                            "A local server can forward data to a cloud provider",
                        ),
                        ("Accounts", "No automatic fallback to another profile"),
                        ("Manual", "See docs/en/ai.md for setup"),
                    ],
                ),
            ],
            Self::Tools => &[
                (
                    "Open a project",
                    &[
                        ("F2", "Save any commit draft and pick a repository"),
                        (
                            "Enter / click",
                            "Open the selected checkout after checking trust",
                        ),
                        (":revoke-trust", "Ask again next time this checkout opens"),
                        (":projects", "List known repositories"),
                        (":open KEY", "Use a number, exact name or path"),
                        (":project add [PATH]", "Register an existing project"),
                        (":project init NEW_PATH", "Initialize a new repository"),
                        (":project clone URL NEW_PATH", "Clone into a new directory"),
                    ],
                ),
                (
                    "Browse local repositories",
                    &[
                        ("F2 → Open local repository", "Browse and switch projects"),
                        ("File → Add local repository", "Register without opening"),
                        ("Type / paste", "Filter folders or enter a path"),
                        ("↑ ↓ / Tab", "Choose a suggestion and complete the path"),
                        ("Enter / click", "Choose a Git root or enter a folder"),
                        ("→", "Browse inside a repository"),
                        ("Parent / Home", "Go up one level or to your home directory"),
                        ("F6", "Search subfolders for repositories"),
                        ("Esc", "Stop the search or close the browser"),
                    ],
                ),
                (
                    "Organize bookmarks",
                    &[
                        (":project list [QUERY]", "Search known repositories"),
                        (":project alias KEY [NAME]", "Set or clear a name"),
                        (":project pin KEY", "Pin a project"),
                        (":project unpin KEY", "Unpin a project"),
                        (":project relocate KEY PATH", "Update a moved repository"),
                        (":project forget KEY", "Remove only the bookmark"),
                    ],
                ),
                (
                    "External tools",
                    &[
                        (":project edit [FILE [LINE]]", "Open the editor"),
                        (
                            ":project open-with PROGRAM [ARGS]",
                            "Open the repository in a program",
                        ),
                        (":project files [DIR]", "Open the file manager"),
                        (":project shell [DIR]", "Start a shell"),
                        (":project page FILE", "Read a file in the pager"),
                        (":project copy TEXT", "Send text to the clipboard tool"),
                    ],
                ),
                (
                    "Configure a tool",
                    &[
                        (":project tools", "Show configured programs"),
                        (
                            ":project tool KIND PROGRAM [ARGS]",
                            "Set editor, files, shell, pager or clipboard",
                        ),
                        (":project tool KIND", "Restore the system default"),
                        ("{path}", "Absolute file path"),
                        ("{line}", "Line number starting at one"),
                        (":project tmux [new|%PANE]", "List, create or switch panes"),
                    ],
                ),
            ],
            Self::Links => &[
                (
                    "Open a browser link",
                    &[
                        (":link origin repo", "Open the repository"),
                        (":link origin issue", "Start a new issue"),
                        (":link origin commit [REV]", "Open a commit"),
                        (":link origin branch [BRANCH]", "Open a branch"),
                    ],
                ),
                (
                    "Compare and review",
                    &[
                        (":link origin compare [BRANCH [BASE]]", "Compare branches"),
                        (
                            ":link origin pr [BRANCH [BASE]]",
                            "Prepare a GitHub pull request",
                        ),
                        (
                            ":link origin mr [BRANCH [BASE]]",
                            "Prepare a GitLab merge request",
                        ),
                    ],
                ),
                (
                    "Remote and host",
                    &[
                        ("origin", "Replace with the remote name"),
                        ("Defaults", "Use the current branch or HEAD"),
                        (
                            "--host HOST[:HTTPS_PORT] github|gitlab",
                            "Insert before the remote for a custom host",
                        ),
                        ("Preview", "Check the HTTPS address before opening"),
                    ],
                ),
            ],
            Self::Operations => &[
                (
                    "Files and hunks",
                    &[
                        (":stage PATH...", "Add files to the index"),
                        (":stage-ignored PATH...", "Include ignored files"),
                        (":unstage PATH...", "Remove files from the index"),
                        (":stage-hunk PATH INDEX", "Stage one hunk"),
                        (":unstage-hunk PATH INDEX", "Unstage one hunk"),
                        (":discard-hunk PATH INDEX", "Review discarding one hunk"),
                        (":stage-lines PATH HUNK FIRST LAST", "Stage a line range"),
                        (
                            ":unstage-lines PATH HUNK FIRST LAST",
                            "Unstage a line range",
                        ),
                        (":discard PATH", "Review discarding changes"),
                        (":why PATH", "Explain file status"),
                        (":ignore PATH", "Review an ignore rule"),
                    ],
                ),
                (
                    "Commits and recovery",
                    &[
                        (":commit MESSAGE", "Commit the index"),
                        (":amend MESSAGE", "Amend the tip"),
                        (":groups JSON", "Review grouped commits"),
                        (":groups-retry ID", "Retry grouped commits"),
                        (":undo soft|mixed", "Undo a commit"),
                        (":reset soft|mixed|hard REV", "Review a reset"),
                        (":rescue BRANCH [REV]", "Save a revision on a branch"),
                        (":features [PATH]", "Inspect available features"),
                        (":recovery [ID]", "Inspect a recovery record"),
                        (":extract ID DEST", "Extract a saved version"),
                    ],
                ),
                (
                    "Local refs",
                    &[
                        (":branch NAME [BASE]", "Create a branch"),
                        (":branch-rename OLD NEW", "Rename a branch"),
                        (":branch-delete NAME", "Review branch deletion"),
                        (":track BRANCH UPSTREAM", "Set the upstream"),
                        (":switch BRANCH", "Switch to a branch"),
                        (":detach REV", "Check out a revision directly"),
                        (":tag NAME [REV]", "Add a tag"),
                        (":tag-annotate NAME REV MESSAGE", "Add an annotated tag"),
                        (":tag-sign NAME REV MESSAGE", "Create a signed tag"),
                        (":tag-delete NAME", "Review tag deletion"),
                    ],
                ),
                (
                    "Remotes",
                    &[
                        (":remote-add NAME URL", "Register a remote"),
                        (":remote-url NAME URL", "Update a remote URL"),
                        (":remote-rename OLD NEW", "Rename a remote"),
                        (":remote-remove NAME", "Remove a remote"),
                        (":fetch REMOTE [prune]", "Update remote refs"),
                        (":push REMOTE REF [EXPECTED_OID]", "Review a push"),
                        (
                            ":push-delete REMOTE REF EXPECTED_OID",
                            "Review remote ref deletion",
                        ),
                    ],
                ),
                (
                    "Replay and resolve",
                    &[
                        (":rebase-i REV [autosquash]", "Plan an interactive rebase"),
                        (":cherry-pick [-m N] REV...", "Apply commits on this branch"),
                        (":revert [-m N] REV...", "Reverse commits"),
                        (":continue OP", "Resume an operation"),
                        (":skip OP", "Skip a step if supported"),
                        (":abort OP", "Review cancelling an operation"),
                        ("OP", "merge, rebase, cherry-pick or revert"),
                        (":conflict PATH", "Inspect a conflict"),
                        (":mergetool PATH", "Run the configured tool"),
                        (
                            ":resolve PATH ours|theirs|manual|delete",
                            "Choose a resolution",
                        ),
                    ],
                ),
                (
                    "Stashes",
                    &[
                        (":stash-list", "Show stashes"),
                        (
                            ":stash-push [keep-index] [untracked] [-- PATH...]",
                            "Save local edits",
                        ),
                        (":stash-apply OID [index]", "Apply a stash"),
                        (":stash-pop OID [index]", "Apply and remove a stash"),
                        (":stash-drop OID", "Review stash deletion"),
                        (":stash-branch NAME OID", "Restore on a branch"),
                    ],
                ),
                (
                    "Between worktrees",
                    &[
                        (":op compare DEST PATH", "Compare working copies"),
                        (":copy DEST PATH staged|unstaged INDEX", "Copy a change"),
                        (
                            ":move DEST PATH staged|unstaged INDEX [disk|both|keep]",
                            "Move a change",
                        ),
                    ],
                ),
                (
                    "History commands",
                    &[
                        (":log [QUERY]", "Inspect the log"),
                        (":graph", "Toggle graph view"),
                        (":file PATH [REV]", "Open a file"),
                        (":versions PATH [REV]", "List file revisions"),
                        (":blame PATH [REV] [--first-parent]", "Trace line authors"),
                        (":lines PATH FIRST LAST [REV]", "Trace a range"),
                        (":compare A B PATH_A PATH_B", "Compare file versions"),
                    ],
                ),
            ],
            Self::Settings => &[
                (
                    "Settings",
                    &[
                        (":palette", "Open the command palette"),
                        (":settings", "Open File → Preferences"),
                        ("Tab / Scope", "Switch Application and Repository"),
                        ("*", "Override for all linked worktrees"),
                        ("Del", "Remove the selected override"),
                    ],
                ),
                (
                    "Choose a theme",
                    &[
                        (":themes", "Search built-in themes"),
                        ("← / →", "Filter All, Light or Dark themes"),
                        ("Tab", "Change where the theme is saved"),
                        ("↑ / ↓", "Preview colors"),
                        ("Enter / Click", "Save the selected theme"),
                        ("Esc", "Restore previous colors"),
                    ],
                ),
                (
                    "Appearance",
                    &[
                        (
                            ":theme",
                            "Toggle ForkRock Light or Dark for this repository",
                        ),
                        (":icons nerd", "Default to Nerd Fonts icons"),
                        (":icons plain", "Default to text labels"),
                        ("FORKROCK_ICONS", "Override icons at startup"),
                        (":mouse", "Toggle mouse capture for this session"),
                    ],
                ),
                (
                    "Pane layout",
                    &[
                        ("Ctrl+W h", "Focus the left pane"),
                        ("Ctrl+W l", "Focus the right pane"),
                        ("Ctrl+W <", "Make the list narrower"),
                        ("Ctrl+W >", "Make the list wider"),
                        ("Ctrl+W =", "Reset pane widths"),
                    ],
                ),
                (
                    "Custom bindings",
                    &[
                        ("Keyboard shortcuts", "Edit bindings in Settings"),
                        (":keys", "Inspect active bindings"),
                        (":map KEY ACTION-KEY", "Remap a key for this repository"),
                        (":unmap KEY", "Remove a binding"),
                        (":map J j", "Make J move down"),
                    ],
                ),
                (
                    "Text and navigation",
                    &[
                        ("0 / $", "Go to either edge of a line"),
                        ("w / b", "Next or previous word"),
                        ("10j", "Move ten rows down"),
                        ("Ctrl+I", "Go forward"),
                        ("Space →", "Go forward"),
                    ],
                ),
            ],
        }
    }
}
