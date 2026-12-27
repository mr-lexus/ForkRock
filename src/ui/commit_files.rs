//! Actions are bound to the displayed commit, never to a later HEAD.
use super::*;

#[derive(Clone, Debug)]
pub(super) enum HistoryAction {
    FocusFiles,
    GraphScope,
    FilterFiles,
    Previous,
    Parents,
    Parent(usize),
    Compare(String, String),
    Branch(String),
    CherryPick(Vec<String>, usize),
    Inspect(Vec<String>),
    Mark(String, bool),
    StartBisect,
}

impl App {
    pub(super) fn history_menu(&mut self) -> Result<()> {
        use HistoryAction::*;
        let mut items = vec![];
        let files = self.history_panel() != Panel::Commits;
        if self.selected_path().is_some_and(image_path) {
            items.push((
                format!("{}View image  i", self.icon("  ")),
                Action::File("image"),
            ));
        }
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
            if self.selected_path().is_some() {
                add("  ", "Copy relative path  Y", Action::CopyPath);
            }
            add("  ", "Filter files", Action::History(FilterFiles));
            add(
                "  ",
                "Split / unified diff  D",
                Action::Command("split".into()),
            );
            add("  ", "Wrap long lines  W", Action::Command("wrap".into()));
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
            let span = self.history_span();
            if span.clone().count() == 1 {
                let parent = self.place.history.parent + 1;
                add(
                    "  ",
                    &format!("Cherry-pick {}…", short_id(&oid)),
                    Action::History(CherryPick(vec![oid.clone()], parent)),
                );
                let mut args = vec!["revert".to_owned()];
                if merge {
                    args.extend(["-m".into(), parent.to_string()]);
                }
                args.push(oid.clone());
                add(
                    "  ",
                    &format!("Revert {}…", short_id(&oid)),
                    Action::Run(args),
                );
            } else {
                let mut commits = span
                    .map(|i| match &self.rows[i].target {
                        Target::Commit(e) => Ok(e.oid.clone()),
                        _ => bail!("Select commits in History"),
                    })
                    .collect::<Result<Vec<_>>>()?;
                if !history::parse(&self.place.query)?.oldest {
                    commits.reverse();
                }
                add(
                    "  ",
                    &format!("Cherry-pick {} commits…", commits.len()),
                    Action::History(CherryPick(commits, 1)),
                );
            }
            if self.ws.status.oid != oid && !self.ws.status.oid.is_empty() {
                add(
                    "  ",
                    "Compare with HEAD",
                    Action::History(Compare(oid.clone(), self.ws.status.oid.clone())),
                );
            }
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
        add("  ", "Toggle graph  g", Action::Command("graph".into()));
        if self.place.graph {
            add(
                "  ",
                if self.place.query == "scope:all" {
                    "Graph of HEAD"
                } else {
                    "Graph of all refs"
                },
                Action::History(GraphScope),
            );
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
            HistoryAction::GraphScope => {
                self.record();
                self.place = Place {
                    tab: Tab::History,
                    graph: true,
                    split: self.place.split,
                    wrap: self.place.wrap,
                    zoom: self.place.zoom,
                    history_limit: self.place.history_limit,
                    filter: self.place.filter.clone(),
                    query: if self.place.query == "scope:all" {
                        String::new()
                    } else {
                        "scope:all".into()
                    },
                    selected_oid: self.current_oid(),
                    ..Default::default()
                };
                self.populate();
            }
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
            HistoryAction::Branch(oid) => self.new_branch_from(oid),
            HistoryAction::CherryPick(commits, parent) => self.start_pick(commits, parent)?,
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
            assert_eq!(app.areas.files_divider.width, 0);
            assert!(app.areas.files.width > 0 && app.areas.list.width > 0);
            app.enter()?;
            draw(&mut app, width, 24)?;
            assert_eq!(app.areas.list.width, 0);
            assert!(app.areas.files.width > 0 && app.areas.detail.width > 0);
            assert_eq!(app.areas.files_divider.width, 2);
            app.history_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT), 1)?;
        }
        let frame = draw(&mut app, 40, 10)?;
        assert!(frame.contains("Commits") && !frame.contains("Changed files"));
        app.graph();
        ready(&mut app)?;
        let appearance = (app.icons, app.profile.light);
        for icons in [true, false] {
            app.icons = icons;
            app.profile.light = !icons;
            for (width, height) in [(40, 10), (120, 25), (180, 34)] {
                let text = draw(&mut app, width, height)?;
                assert!(text.contains("Graph · HEAD") && text.contains("●"));
                assert_eq!(text.contains(''), icons);
                if height > 10 {
                    assert!(text.contains("Alice") && text.contains(short_id(&head)));
                    assert!(text.contains("All refs") && text.contains('◆'));
                }
            }
        }
        (app.icons, app.profile.light) = appearance;
        app.graph();
        ready(&mut app)?;
        assert_eq!(app.current_oid().as_deref(), Some(head.as_str()));
        app.enter()?;
        assert!(draw(&mut app, 97, 24)?.contains("Changed files"));
        assert_eq!(app.areas.detail.width, 0);
        assert_eq!(app.areas.files_divider.width, 0);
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
        app.mouse(event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: app.areas.list.x,
            row: app.areas.list.y,
            modifiers: KeyModifiers::NONE,
        })?;
        choose(&mut app, "Cherry-pick 2 commits")?;
        let picker = app.picker.take().context("Missing branch picker")?;
        assert_eq!(picker.commits.len(), 2);
        assert_eq!(picker.commits[1], head);
        assert!(app.confirm.is_none());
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
        app.context_menu()?;
        choose(&mut app, "Cherry-pick")?;
        assert!(app.confirm.is_none());
        assert!(draw(&mut app, 40, 10)?.contains("Target branch"));
        assert_eq!(app.areas.menu.height, 1);
        app.mouse(event::MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: app.areas.menu.x,
            row: app.areas.menu.y,
            modifiers: KeyModifiers::NONE,
        })?;
        draw(&mut app, 40, 10)?;
        assert_eq!(app.areas.menu_first, 1);
        assert_eq!(app.picker.as_ref().unwrap().selected, 0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.picker.as_ref().unwrap().result.is_none() {
            app.tick()?;
            ensure!(
                Instant::now() < deadline,
                "{}",
                app.picker.as_ref().unwrap().text
            );
            thread::sleep(Duration::from_millis(10));
        }
        let panel = draw(&mut app, 120, 24)?;
        assert!(panel.contains("No conflicts predicted") && panel.contains("+third"));
        let ok = app.areas.pick_ok;
        app.mouse(mouse(ok.x, ok.y, KeyModifiers::NONE))?;
        let prompt = app
            .confirm
            .as_ref()
            .context("Missing target confirmation")?;
        assert_eq!(prompt.args, ["cherry-pick", "published"]);
        assert!(prompt.message.contains(short_id(&head)));
        app.action(Action::Cancel)?;
        assert!(app.picker.is_some());
        app.pick_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))?;
        assert!(app.picker.is_none());
        for (label, cmd) in [("Copy SHA", "project"), ("Revert", "revert")] {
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
    fn history_list_scrollbars() -> Result<()> {
        use crate::ui::tests::{isolated_ui_test, ready, screen};
        use MouseButton::Left;
        use MouseEventKind::{Down, Drag, ScrollDown, ScrollUp, Up};

        if !isolated_ui_test("ui::commit_files::tests::history_list_scrollbars")? {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let git = |args: &[&str]| forkrock::repository::output(root, args);
        git(&["init", "-q", "--template="])?;
        git(&["config", "user.name", "Test"])?;
        git(&["config", "user.email", "test@example.invalid"])?;
        for i in 0..40 {
            fs::write(root.join(format!("{i:02}.txt")), format!("line {i}\n"))?;
        }
        git(&["add", "."])?;
        git(&["commit", "-qm", "many files"])?;

        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.tab(Tab::History);
        ready(&mut app)?;
        // Reuse a real commit so every position has the same file list.
        app.rows.resize(40, app.rows[0].clone());
        app.focus_history(Panel::Patch);
        screen(&mut app, 132, 25)?;
        assert_eq!(app.areas.commit_height, 2);
        let commits = app.areas.list;
        let mouse = |kind, column, row| event::MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let patch = app.preview.lines.clone();
        let check_selection = |app: &App| {
            assert!(app.history_panel() == Panel::Patch);
            assert_eq!((app.place.item, app.place.history.file), (0, 0));
            assert_eq!(app.selected_commit_file().unwrap().path, "00.txt");
            assert_eq!(app.preview.lines, patch);
            assert!(app.busy.is_none() && app.deferred.is_none());
        };
        let drag_to_end = |app: &mut App, area: ratatui::layout::Rect| -> Result<()> {
            app.mouse(mouse(Down(Left), area.right(), area.y))?;
            app.mouse(mouse(Drag(Left), area.right(), area.bottom() - 1))?;
            app.mouse(mouse(Up(Left), area.right(), area.bottom() - 1))?;
            screen(app, 132, 25)?;
            assert!(app.drag.is_none());
            check_selection(app);
            Ok(())
        };

        app.mouse(mouse(ScrollDown, commits.x, commits.y))?;
        screen(&mut app, 132, 25)?;
        assert!(app.areas.top > 0);
        check_selection(&app);
        app.mouse(mouse(ScrollUp, commits.x, commits.y))?;
        screen(&mut app, 132, 25)?;
        assert_eq!(app.areas.top, 0);
        drag_to_end(&mut app, commits)?;
        let top = 40 - usize::from(commits.height / 2);
        assert_eq!(app.areas.top, top);
        assert_eq!(app.areas.files_top, 0);
        let files = app.areas.files;

        app.mouse(mouse(ScrollDown, files.x, files.y))?;
        screen(&mut app, 132, 25)?;
        assert!(app.areas.files_top > 0);
        check_selection(&app);
        app.mouse(mouse(ScrollUp, files.x, files.y))?;
        screen(&mut app, 132, 25)?;
        assert_eq!(app.areas.files_top, 0);
        drag_to_end(&mut app, files)?;
        assert_eq!(app.areas.top, top);
        assert_eq!(app.areas.files_top, 40 - usize::from(files.height));

        let file = app.areas.files_top + 1;
        app.mouse(mouse(Down(Left), files.x, files.y + 1))?;
        ready(&mut app)?;
        screen(&mut app, 132, 25)?;
        assert_eq!(app.place.history.file, file);
        assert!(app.preview.lines.contains(&format!("+line {file}")));
        app.mouse(mouse(Down(Left), files.right(), files.y))?;
        app.mouse(mouse(Up(Left), files.right(), files.y))?;
        screen(&mut app, 132, 25)?;
        assert_eq!(app.areas.files_top, 0);
        assert_eq!(app.place.history.file, file);
        app.step(-1);
        ready(&mut app)?;
        screen(&mut app, 132, 25)?;
        let first = app.areas.files_top;
        assert_eq!(app.place.history.file, file - 1);
        assert!((first..first + usize::from(files.height)).contains(&(file - 1)));

        assert_eq!(app.areas.top, top);
        app.mouse(mouse(Down(Left), commits.x, commits.y + 3))?;
        ready(&mut app)?;
        assert_eq!(app.place.item, top + 1);
        app.place.graph = true;
        screen(&mut app, 80, 14)?;
        assert_eq!(app.areas.commit_height, 1);
        let graph = app.areas.list;
        app.mouse(mouse(Down(Left), graph.right(), graph.y))?;
        app.mouse(mouse(Up(Left), graph.right(), graph.y))?;
        screen(&mut app, 80, 14)?;
        assert_eq!(app.areas.top, 0);
        assert_eq!(app.place.item, top + 1);
        app.step(-1);
        ready(&mut app)?;
        screen(&mut app, 80, 14)?;
        let first = app.areas.top;
        assert_eq!(app.place.item, top);
        assert!((first..first + usize::from(graph.height)).contains(&top));
        Ok(())
    }

    #[test]
    fn resize_history_files_without_a_commit_list() -> Result<()> {
        use crate::ui::tests::{isolated_ui_test, screen};
        use MouseEventKind::{Down, Drag, Up};

        if !isolated_ui_test("ui::commit_files::tests::resize_history_files_without_a_commit_list")?
        {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        forkrock::repository::output(temp.path(), &["init", "-q", "--template="])?;
        let mut app = App::open(Workspace::open(Repo::discover(temp.path())?)?)?;
        app.place.tab = Tab::History;
        app.place.history.pair = Some(("a".into(), "b".into(), "range".into()));
        app.focus_history(Panel::Files);
        screen(&mut app, 100, 24)?;
        assert!(app.areas.divider.is_none());
        let edge = app.areas.files_divider;
        let mouse = |kind, column, row| event::MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        let left = MouseButton::Left;
        app.mouse(mouse(Down(left), edge.x, edge.y - 1))?;
        assert!(app.drag.is_none());
        app.mouse(mouse(Down(left), edge.x, edge.y))?;
        app.mouse(mouse(Drag(left), 99, edge.y))?;
        screen(&mut app, 100, 24)?;
        assert_eq!(app.areas.detail.width + 2, 37);
        app.mouse(mouse(Drag(left), 0, edge.y))?;
        screen(&mut app, 100, 24)?;
        assert_eq!(app.areas.files.width + 2, 24);
        app.mouse(mouse(Drag(left), edge.x + 10, edge.y))?;
        app.mouse(mouse(Up(left), edge.x + 10, edge.y))?;
        app.profile = Profile::load(&app.ws.repo)?;
        screen(&mut app, 200, 24)?;
        assert_eq!(app.areas.files.width + 2, 70);
        assert!(app.history_panel() == Panel::Files);

        let edge = app.areas.files_divider;
        app.mouse(mouse(Down(left), edge.x, edge.y))?;
        app.mouse(mouse(Drag(left), 0, edge.y))?;
        app.interrupt_gesture();
        screen(&mut app, 200, 24)?;
        assert_eq!(app.areas.files.width + 2, 70);
        app.command("layout reset")?;
        screen(&mut app, 200, 24)?;
        assert_eq!(app.areas.files.width + 2, 50);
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
