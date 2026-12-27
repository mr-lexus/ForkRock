use super::{Editor, KeyCode, Mode};

const ACTIONS: &[(&str, &str)] = &[
    ("changes", "Review files"),
    ("actions", "Context actions"),
    ("repos", "Choose a project"),
    ("branches", "Switch or create a branch"),
    ("branch-list", "Manage local and remote branches · F6"),
    ("sync", "Synchronize current branch"),
    ("icons", "Nerd Fonts / text"),
    ("history", "Inspect commits"),
    ("worktrees", "Switch checkout"),
    ("bisect", "Find the first bad commit"),
    ("commit", "Write a message"),
    ("help", "Keyboard and commands"),
    ("search ", "History query"),
    ("graph", "Toggle commit graph"),
    ("parent ", "Merge parent number"),
    ("more", "Load another page"),
    ("queries", "Named and recent searches"),
    ("save ", "Name this search"),
    ("load ", "Run a named search"),
    ("file ", "PATH [REV]"),
    ("blame ", "PATH [REV]"),
    ("lines ", "PATH FIRST LAST [REV]"),
    ("versions ", "PATH [REV]"),
    ("image ", "PATH [REV]"),
    ("link ", "REMOTE ACTION"),
    ("compare ", "A B"),
    ("contains ", "OID"),
    ("show ", "OID"),
    ("why ", "PATH"),
    ("stage ", "PATH"),
    ("unstage ", "PATH"),
    ("split", "Toggle split diff"),
    ("wrap", "Toggle line wrapping in diffs"),
    ("numbers", "Cycle line numbers · focus / off / always"),
    ("discard ", "PATH"),
    ("review ", "Decision"),
    ("note", "Add review note"),
    ("notes", "Review notes"),
    ("since", "Changes since review"),
    ("projects", "Open project list"),
    ("open ", "Project name, path or number"),
    ("project ", "Project tools"),
    ("project clone ", "URL ABSOLUTE_NEW_PATH · trusted source"),
    ("project open-with ", "PROGRAM [ARGS...] · open project"),
    ("wt-add ", "DEST BASE [BRANCH]"),
    ("remote-add ", "NAME URL"),
    ("remote-rename ", "OLD NEW"),
    ("remote-remove ", "NAME"),
    ("remote-url ", "NAME URL"),
    ("project init ", "ABSOLUTE_NEW_PATH"),
    ("project add ", "LOCAL_PATH"),
    ("wt-lock ", "PATH"),
    ("wt-move ", "PATH DEST"),
    ("wt-remove ", "PATH"),
    ("op compare ", "DEST PATH"),
    ("copy ", "DEST PATH staged|unstaged INDEX"),
    ("move ", "DEST PATH staged|unstaged INDEX"),
    ("drafts", "Saved commit messages"),
    ("ai ", "PROFILE --model NAME"),
    ("proposal", "Compare suggestion with the saved draft"),
    ("stop-ai", "Stop the pending request"),
    ("apply-ai", "Edit the proposed message"),
    ("ai-title", "Use the proposed title"),
    ("ai-body", "Use the proposed body"),
    ("append-ai", "Append to the saved draft"),
    ("drop-ai", "Dismiss the proposal"),
    ("workflow", "Commit message rules"),
    ("branch ", "NAME [BASE]"),
    ("switch ", "BRANCH"),
    ("tag ", "NAME [REV]"),
    ("stash-list", "Show stashes"),
    ("remote-list", "Show remotes"),
    ("fetch ", "REMOTE"),
    ("push ", "REMOTE REF [EXPECTED_OID]"),
    ("merge ", "REV"),
    ("rebase ", "REV"),
    ("rebase-i ", "REV"),
    ("cherry-pick ", "REV"),
    ("revert ", "REV"),
    ("conflict ", "PATH"),
    ("resolve ", "PATH ours|theirs|manual|delete"),
    ("recovery", "Operation journal"),
    ("reflog", "Recent ref changes"),
    ("palette", "Command palette · Ctrl+P"),
    ("settings", "Open settings"),
    ("themes", "Preview and choose a theme"),
    ("theme", "Toggle light / dark for this repository"),
    ("mouse", "Toggle mouse capture"),
    ("revoke-trust", "Ask again next time this project opens"),
    ("keys", "Show custom bindings"),
    ("map ", "KEY ACTION-KEY"),
    ("refresh", "Reload Git state"),
];

impl Editor {
    pub(super) fn command_hint(&self) -> Option<&'static str> {
        if self.mode != Mode::Command {
            return None;
        }
        ACTIONS
            .iter()
            .filter(|(cmd, _)| cmd.ends_with(' ') && self.text.starts_with(cmd))
            .max_by_key(|(cmd, _)| cmd.len())
            .map(|(_, hint)| *hint)
    }

    pub(super) fn choices(&self) -> Vec<(&'static str, &'static str)> {
        if self.mode != Mode::Command || self.text.contains(char::is_whitespace) {
            return Vec::new();
        }
        ACTIONS
            .iter()
            .copied()
            .filter(|(cmd, _)| cmd.starts_with(&self.text))
            .collect()
    }

    pub(super) fn complete(&mut self) {
        self.select_all = false;
        if let Some((cmd, _)) = self.choices().get(self.choice) {
            self.text = cmd.to_string();
            self.cursor = self.text.len();
            self.choice = 0;
            self.choice_scroll.follow_selection();
        }
    }
}

impl Editor {
    pub(super) fn insert(&mut self, s: &str) {
        if std::mem::take(&mut self.select_all) {
            self.text.clear();
            self.cursor = 0;
        }
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
    }
    fn left(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }
    fn right(&self) -> usize {
        self.cursor
            + self.text[self.cursor..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(0)
    }
    fn line_start(&self) -> usize {
        self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1)
    }
    fn line_end(&self) -> usize {
        self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |i| self.cursor + i)
    }
    fn vertical(&mut self, down: bool) {
        let col = self.text[self.line_start()..self.cursor].chars().count();
        if down {
            if self.line_end() == self.text.len() {
                return;
            }
            self.cursor = self.line_end() + 1;
        } else {
            if self.line_start() == 0 {
                return;
            }
            self.cursor = self.line_start() - 1;
            self.cursor = self.line_start();
        }
        let line = &self.text[self.cursor..self.line_end()];
        self.cursor += line.char_indices().nth(col).map_or(line.len(), |(i, _)| i)
    }
    pub(super) fn edit(&mut self, code: KeyCode, ctrl: bool) {
        use KeyCode::*;
        if self.select_all && matches!(code, Delete | Backspace) {
            self.insert("");
            return;
        }
        if !matches!(code, Char(_)) || ctrl {
            self.select_all = false;
        }
        match code {
            Char('a') if ctrl => self.select_all = true,
            Home => self.cursor = self.line_start(),
            End => self.cursor = self.line_end(),
            Left => self.cursor = self.left(),
            Right => self.cursor = self.right(),
            Up => self.vertical(false),
            Down => self.vertical(true),
            Backspace if self.cursor > 0 => {
                self.cursor = self.left();
                self.text.remove(self.cursor);
            }
            Delete if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            Char('u') if ctrl => {
                self.text.clear();
                self.cursor = 0;
            }
            Char(c) if !ctrl && !c.is_control() => self.insert(c.encode_utf8(&mut [0; 4])),
            _ => {}
        }
    }
}
