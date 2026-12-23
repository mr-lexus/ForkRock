//! Actions are bound to the displayed commit, never to a later HEAD.
use super::*;

#[derive(Clone, Debug)]
pub(super) enum HistoryAction {
    FocusFiles,
    FilterFiles,
    Previous,
    Parents,
    Parent(usize),
    Compare(String, String),
    Branch(String),
    Inspect(Vec<String>),
    Mark(String, bool),
    StartBisect,
}

impl App {
    pub(super) fn history_menu(&mut self) -> Result<()> {
        use HistoryAction::*;
        let mut items = vec![];
        let files = self.history_panel() != Panel::Commits;
        let matched_file = matches!(self.target(), Some(Target::Commit(e)) if e.path.is_some());
        if (files && self.selected_commit_file().is_some()) || (!files && matched_file) {
            for (icon, caption, verb) in [
                ("  ", "File history", "versions"),
                ("  ", "Open file", "file"),
                ("  ", "Blame", "blame"),
            ] {
                items.push((format!("{}{caption}", self.icon(icon)), Action::File(verb)));
            }
        }
        let mut add = |icon: &str, caption: &str, action| {
            items.push((format!("{}{caption}", self.icon(icon)), action));
        };
        if files {
            add("  ", "Filter files", Action::History(FilterFiles));
            add(
                "  ",
                "Split / unified diff  D",
                Action::Command("split".into()),
            );
            add("  ", "Back  Ctrl+O", Action::History(Previous));
        }
        if let Some(oid) = self.current_oid() {
            if !files {
                add("  ", "Changed files  Enter", Action::History(FocusFiles));
            }
            let merge = self
                .listing
                .as_ref()
                .is_some_and(|l| l.view.parents.len() > 1);
            if merge {
                add(
                    "  ",
                    &format!("Choose parent · P{}", self.place.history.parent + 1),
                    Action::History(Parents),
                );
            }
            add(
                "  ",
                "Full commit",
                Action::History(Inspect(vec!["show".into(), oid.clone()])),
            );
            add(
                "  ",
                "Copy SHA",
                Action::Run(vec!["project".into(), "copy".into(), oid.clone()]),
            );
            add(
                "  ",
                "New branch from commit…",
                Action::History(Branch(oid.clone())),
            );
            if self.history_span().count() == 1 {
                for (glyph, label, op) in [
                    ("  ", "Cherry-pick", "cherry-pick"),
                    ("  ", "Revert", "revert"),
                ] {
                    let mut args = vec![op.to_owned()];
                    if merge {
                        args.extend(["-m".into(), (self.place.history.parent + 1).to_string()]);
                    }
                    args.push(oid.clone());
                    add(
                        glyph,
                        &format!("{label} {}…", short_id(&oid)),
                        Action::Run(args),
                    );
                }
            }
            if self.ws.status.oid != oid && !self.ws.status.oid.is_empty() {
                add(
                    "  ",
                    "Compare with HEAD",
                    Action::History(Compare(oid.clone(), self.ws.status.oid.clone())),
                );
            }
            add("  ", "Toggle graph  g", Action::Command("graph".into()));
            add(
                "  ",
                "Mark good for bisect  G",
                Action::History(Mark(oid.clone(), true)),
            );
            add(
                "  ",
                "Mark bad for bisect   B",
                Action::History(Mark(oid.clone(), false)),
            );
            if !self.good.is_empty() && !self.bad.is_empty() {
                add(
                    "  ",
                    &format!(
                        "Start bisect · {} → {}",
                        short_id(&self.good),
                        short_id(&self.bad)
                    ),
                    Action::History(StartBisect),
                );
            }
        }
        add(
            "  ",
            "Search history",
            Action::Input(Mode::Search, self.place.query.clone()),
        );
        items.push(self.bisect_entry());
        let title = self.current_oid().map_or_else(
            || "History".to_owned(),
            |id| format!("Commit · {}", short_id(&id)),
        );
        self.menu(title, items);
        Ok(())
    }

    pub(super) fn history_action(&mut self, action: HistoryAction) -> Result<()> {
        match action {
            HistoryAction::FocusFiles => self.focus_history(Panel::Files),
            HistoryAction::FilterFiles => {
                self.focus_history(Panel::Files);
                self.action(Action::Filter)?;
            }
            HistoryAction::Previous => {
                if !self.history_back() {
                    self.restore(true)?;
                }
            }
            HistoryAction::Parent(i) => self.choose_parent(i),
            HistoryAction::Parents => {
                let view = &self.listing.as_ref().context("Wait for files")?.view;
                let choices = view
                    .parents
                    .iter()
                    .enumerate()
                    .map(|(i, id)| {
                        (
                            format!(
                                "P{}  {}{}",
                                i + 1,
                                short_id(id),
                                if self.place.history.parent == i {
                                    " · selected"
                                } else {
                                    ""
                                }
                            ),
                            Action::History(HistoryAction::Parent(i)),
                        )
                    })
                    .collect();
                self.menu("Compare with parent", choices);
            }
            HistoryAction::Compare(from, to) => {
                let label = format!("{} → HEAD · {}", short_id(&from), short_id(&to));
                self.show_range_files(from, to, label);
            }
            HistoryAction::Branch(oid) => {
                self.open_editor(Mode::Command, format!("branch  {oid}"));
                if let Some(editor) = self.editor.as_mut() {
                    editor.cursor = "branch ".len();
                }
            }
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
    fn history_panels_range_and_parent_actions() -> Result<()> {
        use crate::ui::tests::{isolated_ui_test, ready};
        if !isolated_ui_test("ui::commit_files::tests::history_panels_range_and_parent_actions")? {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let git = |args: &[&str]| forkrock::repository::output(root, args);
        git(&["init", "--template=", "-q", "-b", "main"])?;
        git(&["config", "user.name", "Alice"])?;
        git(&["config", "user.email", "alice@example.invalid"])?;
        for (name, version) in [
            ("alpha.rs", "root"),
            ("other.txt", "second"),
            ("other.txt", "third"),
        ] {
            fs::write(root.join(name), format!("{version}\n"))?;
            git(&["add", name])?;
            git(&["commit", "-qm", version])?;
        }
        git(&["branch", "published", "HEAD~1"])?;
        git(&["branch", "--set-upstream-to=published", "main"])?;
        let head = String::from_utf8(git(&["rev-parse", "HEAD"])?)?
            .trim()
            .to_owned();
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.tab(Tab::History);
        ready(&mut app)?;
        let draw = |app: &mut App, w, h| -> Result<String> {
            let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h))?;
            term.draw(|frame| app.draw(frame))?;
            Ok(term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|s| s.symbol())
                .collect())
        };
        for width in [120, 132, 180] {
            let text = draw(&mut app, width, 30)?;
            for label in [
                "Commits",
                "third",
                "Alice",
                "Published",
                "Local",
                "Changed files",
                "+1  -1",
                "other.txt",
                "+third",
                "-second",
            ] {
                assert!(text.contains(label), "{width}: {label}");
            }
            assert!(
                app.areas.detail.width > 0 && app.areas.files.width > 0 && app.areas.list.width > 0
            );
        }
        for width in [98, 119] {
            draw(&mut app, width, 24)?;
            assert_eq!(app.areas.detail.width, 0);
            assert!(app.areas.files.width > 0 && app.areas.list.width > 0);
            app.enter()?;
            draw(&mut app, width, 24)?;
            assert_eq!(app.areas.list.width, 0);
            assert!(app.areas.files.width > 0 && app.areas.detail.width > 0);
            app.history_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT), 1)?;
        }
        let frame = draw(&mut app, 40, 10)?;
        assert!(frame.contains("Commits") && !frame.contains("Changed files"));
        app.enter()?;
        assert!(draw(&mut app, 97, 24)?.contains("Changed files"));
        assert_eq!(app.areas.detail.width, 0);
        app.enter()?;
        assert!(draw(&mut app, 80, 24)?.contains("+third"));
        assert_eq!(app.areas.files.width, 0);
        app.command("split")?;
        assert!(draw(&mut app, 80, 24)?.contains("Before │ After"));
        app.history_back();
        app.history_back();
        app.history_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT), 1)?;
        ready(&mut app)?;
        let combined = draw(&mut app, 132, 35)?;
        assert!(combined.contains("2 commits"));
        assert!(app.preview.lines.iter().any(|s| s == "+third"));
        assert!(!app.preview.lines.iter().any(|s| s == "-second"));
        let mouse = |x, y, modifiers| event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: x,
            row: y,
            modifiers,
        };
        let commits = app.areas.list;
        app.mouse(mouse(commits.x + 1, commits.y + 4, KeyModifiers::SHIFT))?;
        ready(&mut app)?;
        assert_eq!(app.listing.as_ref().unwrap().view.files.len(), 2);
        assert_eq!(app.selected_commit_file().unwrap().path, "alpha.rs");
        assert!(app.preview.lines.iter().any(|s| s == "+root"));
        draw(&mut app, 132, 35)?;
        let files = app.areas.files;
        app.mouse(mouse(files.x + 1, files.y + 1, KeyModifiers::NONE))?;
        ready(&mut app)?;
        assert_eq!(app.selected_commit_file().unwrap().path, "other.txt");
        assert!(app.preview.lines.iter().any(|s| s == "+third"));
        assert!(app.history_back());
        app.select_commit(0, false);
        ready(&mut app)?;
        for (label, cmd) in [
            ("Copy SHA", "project"),
            ("Cherry-pick", "cherry-pick"),
            ("Revert", "revert"),
        ] {
            app.context_menu()?;
            choose(&mut app, label)?;
            let prompt = app.confirm.take().context("missing preview")?;
            assert_eq!(prompt.args[0], cmd);
            assert_eq!(prompt.args.last(), Some(&head));
        }
        git(&["switch", "-qc", "side", "HEAD~1"])?;
        fs::write(root.join("side"), "on side\n")?;
        git(&["add", "side"])?;
        git(&["commit", "-qm", "side"])?;
        git(&["switch", "-q", "main"])?;
        git(&["merge", "--no-ff", "-qm", "joined", "side"])?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.tab(Tab::History);
        ready(&mut app)?;
        assert!(draw(&mut app, 120, 24)?.contains("P1/2"));
        assert_eq!(app.selected_commit_file().unwrap().path, "side");
        app.context_menu()?;
        choose(&mut app, "Choose parent")?;
        choose(&mut app, "P2")?;
        ready(&mut app)?;
        assert!(draw(&mut app, 120, 24)?.contains("P2/2"));
        assert_eq!(app.selected_commit_file().unwrap().path, "other.txt");
        app.context_menu()?;
        choose(&mut app, "Revert")?;
        assert_eq!(
            &app.confirm.take().unwrap().args[..3],
            ["revert", "-m", "2"]
        );
        Ok(())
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
        app.action(Action::Filter)?;
        app.editor.as_mut().unwrap().insert("selected");
        app.save_editor(true)?;
        ready(&mut app)?;
        assert_eq!(app.listing.as_ref().unwrap().visible.len(), 1);
        assert_eq!(app.selected_commit_file().unwrap().path, "selected file.rs");
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24))?;
        term.draw(|frame| app.draw(frame))?;
        let rect = app.areas.files;
        assert!(rect.height > 0);
        app.mouse(event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 3,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        })?;
        ready(&mut app)?;
        assert_eq!(app.place.tab, Tab::History);
        assert!(app.history_panel() == Panel::Patch);
        assert_eq!(app.current_oid().as_ref(), Some(&id));
        assert!(app.preview.lines.iter().any(|s| s == "+keep first"));
        assert!(!app.preview.lines.iter().any(|s| s.contains("not selected")));

        app.context_menu()?;
        choose(&mut app, "File history")?;
        ready(&mut app)?;
        assert_eq!(app.place.cmd, ["versions", "selected file.rs", &id]);
        assert!(app.preview.lines.iter().any(|s| s.starts_with(&id)));
        app.restore(true)?;
        ready(&mut app)?;
        assert!(app.history_panel() == Panel::Patch);
        assert_eq!(app.place.history.filter, "selected");
        assert_eq!(app.selected_commit_file().unwrap().path, "selected file.rs");
        assert!(app.history_back());
        assert!(app.history_back());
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
