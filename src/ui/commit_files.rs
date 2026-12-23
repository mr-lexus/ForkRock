//! The file picker overlays History. Only opening a destination records a
//! navigation entry, so Ctrl+O restores the original filtered list and cursor.
use super::*;

pub(super) struct Listing {
    oid: String,
    files: Vec<history::CommitFile>,
    versions: bool,
}

#[derive(Clone, Debug)]
pub(super) enum HistoryAction {
    Files(String),
    Versions(String),
    Patch(history::CommitFile),
    Inspect(Vec<String>),
    Mark(String, bool),
    StartBisect,
}

impl App {
    pub(super) fn commit_files(&mut self, oid: &str) -> Result<()> {
        self.list_files(oid, false)
    }

    fn list_files(&mut self, oid: &str, versions: bool) -> Result<()> {
        ensure!(!oid.is_empty(), "Select a commit");
        let root = self.ws.repo.root.clone();
        let oid = oid.to_owned();
        self.deferred = None;
        self.job(false, move |cancel| {
            let files = history::commit_files(&root, &oid, cancel)?;
            Ok(Response::CommitFiles(Listing {
                oid,
                files,
                versions,
            }))
        });
        Ok(())
    }

    pub(super) fn show_commit_files(&mut self, listing: Listing) -> Result<()> {
        let Listing {
            oid,
            files,
            versions,
        } = listing;
        // A later click or opening a different menu supersedes this request.
        if self.menu.is_some()
            || self.editor.is_some()
            || self.confirm.is_some()
            || self.current_oid().as_ref() != Some(&oid)
        {
            return Ok(());
        }
        if files.is_empty() {
            self.inspect(vec!["show".into(), oid], 0);
            self.notice = "No changed files in this commit".into();
            return Ok(());
        }
        let title = if versions {
            "File history"
        } else {
            "Changed files"
        };
        let items = files
            .into_iter()
            .map(|file| {
                let mut label = String::new();
                if let Some(side) = file.merge_side {
                    label.push_str(&format!("P{side}  "));
                }
                label.push_str(&format!("{:<4} ", file.status));
                if self.icons {
                    label.push_str(draw::file_icon(&file.path));
                    label.push(' ');
                }
                if file.path != file.old_path {
                    label.push_str(&plain_text(&file.old_path));
                    label.push_str(" → ");
                }
                label.push_str(&plain_text(&file.path));
                let action = if versions {
                    HistoryAction::Inspect(vec![
                        "versions".into(),
                        file.path.clone(),
                        file.source().into(),
                    ])
                } else {
                    HistoryAction::Patch(file)
                };
                (label, Action::History(action))
            })
            .collect();
        self.menu(format!("{title} · {}", short_id(&oid)), items);
        // Enter may have cancelled the debounced preview of the same commit.
        if self.place.tab == Tab::History && self.preview.lines.is_empty() {
            self.preview_now();
        }
        Ok(())
    }

    fn open_patch(&mut self, file: history::CommitFile) {
        let root = self.ws.repo.root.clone();
        let side = file
            .merge_side
            .map_or(String::new(), |n| format!(" · parent {n}"));
        let title = format!(
            "{} · {}{side}",
            plain_text(&file.path),
            short_id(file.oid())
        );
        let split = self.place.split;
        self.page(&title, "Loading…");
        self.place.split = split;
        self.place.cmd = vec![
            "patch".into(),
            file.oid().into(),
            file.source().into(),
            file.path.clone(),
        ];
        self.job(false, move |cancel| {
            Ok(Response::Preview(Preview::from(
                &title,
                &file.patch(&root, cancel)?,
            )))
        });
    }

    pub(super) fn history_menu(&mut self) -> Result<()> {
        use HistoryAction::*;
        let mut items = vec![];
        let is_patch = self.place.cmd.first().is_some_and(|s| s == "patch");
        let matched_file = matches!(self.target(), Some(Target::Commit(e)) if e.path.is_some());
        if is_patch || matched_file {
            for (icon, caption, verb) in [
                ("  ", "File history", "versions"),
                ("  ", "Open file", "file"),
                ("  ", "Blame", "blame"),
            ] {
                items.push((format!("{}{caption}", self.icon(icon)), Action::File(verb)));
            }
        }
        let Some(oid) = self.current_oid() else {
            items.push((
                format!("{}Search history", self.icon("  ")),
                Action::Input(Mode::Search, self.place.query.clone()),
            ));
            items.push(self.bisect_entry());
            self.menu("History", items);
            return Ok(());
        };
        let mut push = |icon: &str, caption: &str, action| {
            items.push((
                format!("{}{caption}", self.icon(icon)),
                Action::History(action),
            ));
        };
        push("  ", "Changed files…", Files(oid.clone()));
        if !is_patch && !matched_file {
            push("  ", "File history…", Versions(oid.clone()));
        }
        push(
            "  ",
            "Full commit",
            Inspect(vec!["show".into(), oid.clone()]),
        );
        if self.ws.status.oid != oid && !self.ws.status.oid.is_empty() {
            push(
                "  ",
                "Compare with HEAD",
                Inspect(vec![
                    "compare".into(),
                    oid.clone(),
                    self.ws.status.oid.clone(),
                ]),
            );
        }
        if self.place.tab == Tab::History {
            push("  ", "Mark good for bisect  G", Mark(oid.clone(), true));
            push("  ", "Mark bad for bisect   B", Mark(oid.clone(), false));
            if !self.good.is_empty() && !self.bad.is_empty() {
                push(
                    "  ",
                    &format!(
                        "Start bisect · {} → {}",
                        short_id(&self.good),
                        short_id(&self.bad)
                    ),
                    StartBisect,
                );
            }
            items.push((
                format!("{}Toggle graph  g", self.icon("  ")),
                Action::Command("graph".into()),
            ));
            items.push((
                format!("{}Search history", self.icon("  ")),
                Action::Input(Mode::Search, self.place.query.clone()),
            ));
        } else {
            items.push((format!("{}Back  Ctrl+O", self.icon("  ")), Action::Back));
        }
        items.push(self.bisect_entry());
        self.menu(format!("Commit · {}", short_id(&oid)), items);
        Ok(())
    }

    pub(super) fn history_action(&mut self, action: HistoryAction) -> Result<()> {
        match action {
            HistoryAction::Files(oid) => self.commit_files(&oid)?,
            HistoryAction::Versions(oid) => self.list_files(&oid, true)?,
            HistoryAction::Patch(file) => self.open_patch(file),
            HistoryAction::Inspect(args) => self.inspect(args, 0),
            HistoryAction::Mark(oid, good) => {
                ensure!(
                    self.current_oid().as_ref() == Some(&oid),
                    "Selection changed · choose a commit again"
                );
                self.mark(good)?;
            }
            HistoryAction::StartBisect => self.bisect("start")?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn choose(app: &mut App, label: &str) -> Result<()> {
        let menu = app.menu.as_ref().context("Missing menu")?;
        let i = (0..menu.visible.len())
            .find(|&i| menu.label(i).contains(label))
            .with_context(|| format!("No item for {label}"))?;
        app.choose_menu(i)
    }

    #[test]
    fn filtered_history_to_patch_and_back() -> Result<()> {
        use crate::ui::tests::{isolated_ui_test, ready};
        if !isolated_ui_test("ui::commit_files::tests::filtered_history_to_patch_and_back")? {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let git = |args: &[&str]| forkrock::repository::output(root, args);
        git(&["init", "-q", "--template="])?;
        git(&["config", "user.name", "Test"])?;
        git(&["config", "user.email", "test@example.invalid"])?;
        for msg in ["keep first", "skip", "keep last"] {
            fs::write(root.join("selected file.rs"), format!("{msg}\n"))?;
            fs::write(root.join("other.txt"), "not selected\n")?;
            git(&["add", "."])?;
            git(&["commit", "-qm", msg])?;
        }

        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.tab(Tab::History);
        app.place.filter = "keep".into();
        ready(&mut app)?;
        assert_eq!(app.rows.len(), 2);
        app.step(1);
        let id = app.current_oid().context("Missing historical revision")?;
        app.enter()?;
        ready(&mut app)?;
        for ch in "selected".chars() {
            app.menu_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))?;
        }
        let menu = app.menu.as_ref().context("Missing file list")?;
        assert_eq!(menu.visible.len(), 1);
        assert!(menu.label(0).contains("selected file.rs"));
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24))?;
        term.draw(|frame| app.draw(frame))?;
        let rect = app.areas.menu;
        assert!(rect.height > 0);
        app.menu_mouse(event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 3,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        })?;
        ready(&mut app)?;
        assert_eq!(app.place.tab, Tab::Page);
        assert_eq!(app.current_oid().as_ref(), Some(&id));
        assert!(app.preview.lines.iter().any(|s| s == "+keep first"));
        assert!(!app.preview.lines.iter().any(|s| s.contains("not selected")));

        app.context_menu()?;
        choose(&mut app, "File history")?;
        ready(&mut app)?;
        assert_eq!(app.place.cmd, ["versions", "selected file.rs", &id]);
        assert!(app.preview.lines.iter().any(|s| s.starts_with(&id)));
        app.restore(true)?;
        assert_eq!(app.place.cmd[0], "patch");
        app.restore(true)?;
        ready(&mut app)?;
        assert_eq!(app.place.tab, Tab::History);
        assert_eq!(app.place.filter, "keep");
        assert_eq!(app.place.item, 1);
        assert_eq!(app.current_oid().as_ref(), Some(&id));

        app.context_menu()?;
        choose(&mut app, "Mark good")?;
        assert_eq!(app.good, id);
        app.context_menu()?;
        choose(&mut app, "Compare with HEAD")?;
        ready(&mut app)?;
        assert!(app.preview.lines.iter().any(|s| s == "+keep last"));
        Ok(())
    }
}
