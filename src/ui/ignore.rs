use super::*;
use ops::ignore::{Scope as Destination, literal, rules};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(super) enum Command {
    Choose,
    Destination(Vec<String>),
    Manage(Destination),
    Row(Vec<String>, String),
    Input(Vec<String>, String),
    Stop,
}

impl App {
    pub(super) fn ignore_action(&mut self, command: Command) -> Result<()> {
        self.ws.validate()?;
        let root = &self.ws.repo.root;
        match command {
            Command::Choose => {
                let mut files = BTreeSet::new();
                let mut folders = BTreeSet::new();
                let mut extensions = BTreeSet::new();
                for c in self.highlighted().into_iter().filter(|c| c.xy == "??") {
                    let path = c.path.to_str().context("Unsupported name")?;
                    files.insert(literal(path)?);
                    if let Some((parent, _)) = path.rsplit_once('/') {
                        folders.insert(format!("{}/", literal(parent)?));
                    }
                    if let Some(ext) = c
                        .path
                        .extension()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                    {
                        extensions.insert(format!("*.{}", &literal(ext)?[1..]));
                    }
                }
                ensure!(
                    !files.is_empty(),
                    "Git still shows tracked files. Use Stop tracking and ignore…"
                );
                let mut items = Vec::new();
                for (title, set) in [
                    ("File", files),
                    ("Folder", folders),
                    ("Extension", extensions),
                ] {
                    if let Some(first) = set.first() {
                        let label = if set.len() == 1 {
                            format!("{title} · {first}")
                        } else {
                            format!("{title} · {} rules", set.len())
                        };
                        items.push((
                            label,
                            Action::Ignore(Command::Destination(set.into_iter().collect())),
                        ));
                    }
                }
                items.push((
                    "Custom pattern…".into(),
                    Action::Input(Mode::Pattern, String::new()),
                ));
                self.menu("Ignore · untracked files", items);
            }
            Command::Destination(patterns) => {
                let mut items = Vec::new();
                for (scope, label) in [
                    (Destination::Project, "Project · .gitignore"),
                    (Destination::Local, "Local · .git/info/exclude"),
                ] {
                    let state = rules(root, scope)?;
                    let mut args = vec![
                        "ignore-rules".into(),
                        scope.name().into(),
                        state.stamp,
                        "add".into(),
                    ];
                    args.extend_from_slice(&patterns);
                    items.push((label.into(), Action::Run(args)));
                }
                self.menu("Ignore · save to", items);
            }
            Command::Manage(scope) => {
                let state = rules(root, scope)?;
                let action = |cmd| Action::Ignore(cmd);
                let mut args = vec![
                    "ignore-rules".to_owned(),
                    scope.name().into(),
                    state.stamp.clone(),
                ];
                let (current, next, label) = match scope {
                    Destination::Project => (
                        "Project · .gitignore",
                        Destination::Local,
                        "Switch to local",
                    ),
                    Destination::Local => (
                        "Local · .git/info/exclude",
                        Destination::Project,
                        "Switch to project",
                    ),
                };
                let mut add = args.clone();
                add.push("add".into());
                let tools = vec![
                    ("+ Add rule", action(Command::Input(add, String::new()))),
                    (label, action(Command::Manage(next))),
                ];
                let mut items = Vec::new();
                for (line, body) in state.rows {
                    args.push(line.to_string());
                    items.push((
                        format!("{line:>3}  {}", plain_text(&body)),
                        action(Command::Row(args.clone(), body)),
                    ));
                    args.pop();
                }
                self.list_menu(
                    format!("Ignore rules · {current}"),
                    "Search rules…",
                    tools,
                    items,
                );
            }
            Command::Row(mut args, body) => {
                let mut remove = args.clone();
                remove.insert(3, "remove".into());
                args.insert(3, "edit".into());
                self.menu(
                    plain_text(&body),
                    vec![
                        (
                            "Edit rule…".into(),
                            Action::Ignore(Command::Input(args, body)),
                        ),
                        ("Remove rule…".into(), Action::Run(remove)),
                    ],
                );
            }
            Command::Input(args, body) => {
                self.rule_input = Some(args);
                self.open_editor(Mode::Rule, body);
            }
            Command::Stop => {
                let name = self.selected_path().context("Select a tracked file")?;
                self.request(ops::ignore::stop_args(root, name)?)?;
            }
        }
        Ok(())
    }
}
