use super::*;

impl App {
    pub(super) fn stash_menu(&mut self) {
        let mut actions = vec![
            (
                "New stash…  n".into(),
                Action::Input(Mode::StashAll, String::new()),
            ),
            ("Filter  /".into(), Action::Filter),
        ];
        if let Some(oid) = self.current_oid() {
            if self.selected_commit_file().is_some() {
                actions.push((
                    "Changed files".into(),
                    Action::History(commit_files::HistoryAction::FocusFiles),
                ));
                actions.push((
                    "View file".into(),
                    Action::File(if self.selected_path().is_some_and(image_path) {
                        "image"
                    } else {
                        "file"
                    }),
                ));
                actions.push(("Copy relative path  Y".into(), Action::CopyPath));
            }
            let run = |op: &str| Action::Run(vec![op.to_owned(), oid.clone()]);
            actions.extend([
                ("Apply · keep stash…".into(), run("stash-apply")),
                ("Pop · remove on success…".into(), run("stash-pop")),
                (
                    "Branch · keep stash…".into(),
                    Action::Input(Mode::StashBranch, String::new()),
                ),
                ("Drop stash…".into(), run("stash-drop")),
            ]);
        }
        actions.push(self.bisect_entry());
        self.menu("Stashes", actions);
    }

    pub(super) fn submit_stash(&mut self, mode: Mode, text: &str) -> Result<()> {
        ensure!(!text.chars().any(char::is_control), "Use one line");
        let text = text.trim();
        if mode == Mode::StashBranch {
            ensure!(!text.is_empty(), "Choose a branch name");
            return self.request(vec![
                "stash-branch".into(),
                text.into(),
                self.current_oid().context("Select a stash")?,
            ]);
        }
        if mode == Mode::StashAll {
            let mut args = vec!["stash-push".into(), "untracked".into()];
            if !text.is_empty() {
                args.push(format!("message={text}"));
            }
            return self.request(args);
        }
        let paths = self.highlighted_paths()?;
        self.ws.validate()?;
        let plan = ops::prepare_discard_selected(&self.ws.repo.root, &paths)?;
        let mut args = vec![
            "stash-selected".into(),
            if text.is_empty() {
                "Selected changes".into()
            } else {
                text.into()
            },
        ];
        args.extend_from_slice(&plan.args[1..]);
        self.request(args)
    }
}
