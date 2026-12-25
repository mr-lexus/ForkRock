use super::*;
use ratatui::{Terminal, backend::TestBackend};
use std::process::Command;

pub(super) fn screen(app: &mut App, w: u16, h: u16) -> Result<String> {
    let mut term = Terminal::new(TestBackend::new(w, h))?;
    term.draw(|frame| app.draw(frame))?;
    Ok(term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect())
}

#[test]
fn count_or_tab_and_text_selection() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    assert!(
        Command::new("git")
            .current_dir(root)
            .args(["init", "-q"])
            .status()?
            .success()
    );
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    for (width, height) in [(40, 10), (80, 24), (132, 35)] {
        let frame = screen(&mut app, width, height)?;
        assert!(frame.contains("Actions"));
        assert!(!frame.contains("Bisect") && !frame.contains("Find a regression"));
    }
    app.context_menu()?;
    let menu = app.menu.as_ref().unwrap();
    let action = menu
        .items
        .iter()
        .position(|(label, _)| label.contains("Find a regression · Bisect"))
        .unwrap();
    app.choose_menu(action)?;
    assert_eq!(app.place.tab, Tab::Bisect);
    assert!(screen(&mut app, 80, 24)?.contains("Back"));
    app.restore(true)?;
    assert_eq!(app.place.tab, Tab::Changes);
    let now = Instant::now();
    app.page("sample", "火\té  слова\r\nsecond\r\nthird");
    assert!(app.digit('1', now));
    assert!(app.digit('0', now));
    assert!(app.pending_tab.is_none());
    assert_eq!(std::mem::take(&mut app.count), 10);
    assert_eq!(app.place.tab, Tab::Page);
    for (motion, column) in [('w', 6), ('w', 9), ('$', 13), ('b', 9), ('b', 6), ('0', 0)] {
        app.text_motion(motion);
        assert_eq!(app.place.horizontal, column, "{motion}");
    }
    app.place.anchor = Some(1);
    app.copy_lines()?;
    let prompt = app.confirm.take().unwrap();
    assert_eq!(prompt.args, ["project", "copy", "火\té  слова\nsecond"]);
    app.place.anchor = None;
    assert!(app.digit('4', now - Duration::from_secs(1)));
    app.tick()?;
    assert_eq!(app.place.tab, Tab::Bisect);
    app.restore(true)?;
    assert_eq!(app.place.tab, Tab::Page);
    assert!(app.digit('3', now));
    app.activate_tab();
    assert_eq!(app.place.tab, Tab::Worktrees);
    // A resize/focus event between the digit and the next tick must not
    // swallow the tab switch, even when it interrupts a drag.
    assert!(app.digit('2', now - Duration::from_secs(1)));
    app.drag = Some(42);
    app.interrupt_gesture();
    assert!(app.drag.is_none());
    app.tick()?;
    assert_eq!(app.place.tab, Tab::History);
    assert!(app.digit('1', now));
    assert!(app.digit('0', now));
    app.interrupt_gesture();
    assert_eq!(app.count, 0);
    Ok(())
}

#[test]
fn edit_unicode_message_in_place() {
    use KeyCode::*;
    let mut e = Editor {
        select_all: false,
        choice: 0,
        mode: Mode::Draft,
        text: "цвет\n火".into(),
        cursor: 0,
    };
    e.edit(Right, false);
    e.edit(Down, false);
    e.edit(Backspace, false);
    e.insert("蛙");
    e.edit(Up, false);
    e.edit(Delete, false);
    assert_eq!(e.text, "цет\n蛙");
    e.edit(Left, false);
    e.edit(Backspace, false);
    assert_eq!(e.cursor, 0);
}

#[test]
fn layout_navigation_and_late_disk_changes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    assert!(
        Command::new("git")
            .current_dir(root)
            .args(["init", "-q"])
            .status()?
            .success()
    );
    let file = root.join("sample.txt");
    std::fs::write(&file, "first\n")?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    for (w, h) in [(80, 24), (120, 32), (180, 45)] {
        let text = screen(&mut app, w, h)?;
        assert!(text.contains("FORKROCK") && text.contains("sample.txt"));
        assert_eq!(app.areas.detail.width > 0, w >= 98);
    }
    app.place.focus = true;
    screen(&mut app, 80, 24)?;
    assert_eq!(app.areas.list.width, 0);
    app.open_editor(Mode::Command, "wt-ad".into());
    assert!(screen(&mut app, 120, 32)?.contains("wt-add"));
    app.editor.as_mut().unwrap().complete();
    assert_eq!(app.editor.take().unwrap().text, "wt-add ");
    assert!(app.confirm.is_none());
    app.help();
    assert!(screen(&mut app, 120, 32)?.contains("Ctrl+O"));
    assert!(app.target().is_none());
    app.restore(true)?;
    assert!(app.place.focus);
    std::fs::write(&file, "second revision\n")?;
    app.monitor.refresh();
    let deadline = Instant::now() + Duration::from_secs(12);
    while !app
        .preview
        .lines
        .iter()
        .any(|s| s.contains("second revision"))
    {
        ensure!(Instant::now() < deadline, "Stale diff");
        app.tick()?;
        thread::sleep(Duration::from_millis(25));
    }
    app.place.focus = false;
    app.selected_action("stage")?;
    assert!(screen(&mut app, 120, 32)?.contains("Review action"));
    screen(&mut app, 25, 4)?;
    assert_eq!(app.areas.prompt.width, 0);
    let modal = app.confirm.take().unwrap();
    std::fs::write(&file, "third revision\n")?;
    assert_ne!(modal.preview, crate::preview(&app.ws.repo, &modal.args)?);
    assert_eq!(app.ws.repo.status()?.counts(), (0, 0, 1));
    Ok(())
}

pub(super) fn ready(app: &mut App) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.busy.is_some() || app.deferred.is_some() {
        ensure!(Instant::now() < deadline, "View did not load");
        app.tick()?;
        thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}

// Keep project lists, drafts, journals and linked checkouts in a disposable profile.
pub(super) fn isolated_ui_test(test: &str) -> Result<bool> {
    if std::env::var("FORKROCK_TEST_UI").as_deref() != Ok(test) {
        let temp = tempfile::tempdir()?;
        let mut child = Command::new(std::env::current_exe()?);
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy().to_uppercase();
            if name.starts_with("GIT_") || name.starts_with("FORKROCK_") {
                child.env_remove(key);
            }
        }
        let status = child
            .arg("--exact")
            .arg(if test.contains("::") {
                test.to_owned()
            } else {
                format!("ui::tests::{test}")
            })
            .env("FORKROCK_TEST_UI", test)
            .env("FORKROCK_STATE_DIR", temp.path().join("profile"))
            .env("HOME", temp.path())
            .env("USERPROFILE", temp.path())
            .env("GIT_CONFIG_GLOBAL", temp.path().join("empty-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ALLOW_PROTOCOL", "file")
            .current_dir(temp.path())
            .status()?;
        ensure!(status.success(), "{test} failed");
        return Ok(false);
    }
    Ok(true)
}

#[test]
fn cached_checkout_waits_for_fresh_status_before_preview() -> Result<()> {
    if !isolated_ui_test("cached_checkout_waits_for_fresh_status_before_preview")? {
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let mut repos = Vec::new();
    for name in ["one", "two"] {
        let root = temp.path().join(name);
        std::fs::create_dir(&root)?;
        ensure!(
            Command::new("git")
                .current_dir(&root)
                .args(["init", "-q"])
                .status()?
                .success()
        );
        std::fs::write(root.join("note.txt"), "old\n")?;
        repos.push(Repo::discover(&root)?);
    }
    let mut app = App::open(Workspace::open(repos[0].clone())?)?;
    ready(&mut app)?;
    app.switch(repos[1].clone())?;
    ready(&mut app)?;
    std::fs::write(repos[0].root.join("note.txt"), "latest version\n")?;
    for index in [0, 1, 0] {
        app.switch(repos[index].clone())?;
        assert_eq!(app.ws.repo, repos[index]);
        assert!(app.ws.validate().is_err());
        assert!(app.busy.is_none() && app.preview.lines.is_empty());
        assert!(screen(&mut app, 120, 32)?.contains("note.txt"));
    }
    app.monitor.refresh();
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.ws.unavailable.is_some() {
        ensure!(
            Instant::now() < deadline,
            "Missing status after rapid switching"
        );
        app.tick()?;
        thread::sleep(Duration::from_millis(15));
    }
    ready(&mut app)?;
    app.ws.validate()?;
    assert!(
        app.preview
            .lines
            .iter()
            .any(|line| line.contains("latest version"))
    );
    app.monitor.pause();
    Ok(())
}

#[test]
fn ai_background_result_is_bound_to_the_source_checkout() -> Result<()> {
    if !isolated_ui_test("ai_background_result_is_bound_to_the_source_checkout")? {
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("original");
    let other = temp.path().join("other");
    std::fs::create_dir(&root)?;
    let git = |args: &[&str]| -> Result<()> {
        let status = Command::new("git")
            .current_dir(&root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .status()?;
        ensure!(status.success(), "git {args:?} failed");
        Ok(())
    };
    git(&["init", "--template=", "-q", "-b", "main"])?;
    git(&["commit", "-qm", "base", "--allow-empty"])?;
    git(&["worktree", "add", "-qb", "sibling", "../other", "HEAD"])?;
    std::fs::write(root.join("tracked"), "new\n")?;
    git(&["add", "tracked"])?;
    let origin = Repo::discover(&root)?;
    let mut app = App::open(Workspace::open(origin.clone())?)?;
    let args = shell_words::split("local --model fake --local-only")?;
    let approved = ai::preview(&root, &args)?;
    let key = draft_key(&app.ws);
    app.open_editor(Mode::Draft, "manual\n\nkeep body".into());
    app.save_editor(false)?;
    let suggestion = Suggestion {
        origin: origin.clone(),
        args,
        approved,
        key,
        draft: Some("manual\n\nkeep body".into()),
        text: "proposed\n\nnew body".into(),
    };
    // The test controls completion explicitly, independent of network timing.
    let (release, wait) = mpsc::channel();
    app.ai_task = Some(Task::start(false, move |_| {
        wait.recv_timeout(Duration::from_secs(15))?;
        Ok(suggestion)
    }));
    assert!(app.command("ai local --model fake").is_err());
    app.switch(Repo::discover(&other)?)?;
    ready(&mut app)?;
    assert!(screen(&mut app, 120, 32)?.contains(":stop-ai"));
    app.open_editor(Mode::Draft, "other draft".into());
    release.send(())?;
    let wait_for_response = |app: &mut App| -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.ai_task.is_some() {
            ensure!(Instant::now() < deadline, "AI task did not finish");
            app.tick()?;
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    };
    wait_for_response(&mut app)?;
    assert_eq!(app.place.tab, Tab::Changes);
    assert_eq!(app.editor.as_ref().unwrap().text, "other draft");
    assert!(!screen(&mut app, 120, 32)?.contains("proposed"));
    app.save_editor(false)?;
    assert!(app.command("proposal").is_err());
    assert!(app.command("apply-ai").is_err());
    app.switch(origin)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.ws.unavailable.is_some() {
        ensure!(Instant::now() < deadline, "Checkout did not refresh");
        app.tick()?;
        thread::sleep(Duration::from_millis(20));
    }
    app.command("proposal")?;
    assert!(screen(&mut app, 120, 32)?.contains("proposed"));
    app.command("ai-title")?;
    assert_eq!(app.editor.as_ref().unwrap().text, "proposed\n\nkeep body");
    app.save_editor(false)?;
    assert!(app.command("apply-ai").is_err());
    let late = app.suggestion.take().unwrap();
    app.command("drop-ai")?;
    app.begin_commit();
    assert_eq!(app.editor.as_ref().unwrap().text, "proposed\n\nkeep body");
    // Ignore a result even if the worker has already sent it when Stop arrives.
    app.ai_task = Some(Task::start(false, move |_| Ok(late)));
    app.stop_ai()?;
    wait_for_response(&mut app)?;
    assert!(app.suggestion.is_none());
    assert_eq!(app.editor.as_ref().unwrap().text, "proposed\n\nkeep body");
    Ok(())
}

#[test]
fn bisect_candidates_open_in_history_and_return() -> Result<()> {
    if !isolated_ui_test("bisect_candidates_open_in_history_and_return")? {
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let git = |args: &[&str]| -> Result<String> {
        let out = Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()?;
        ensure!(out.status.success(), "git {args:?} failed");
        Ok(String::from_utf8(out.stdout)?.trim().to_owned())
    };
    git(&["init", "--template=", "-q"])?;
    let mut ids = Vec::new();
    for msg in ["good", "unknown", "bad"] {
        std::fs::write(root.join("tracked"), msg)?;
        git(&["add", "tracked"])?;
        git(&["commit", "-qm", msg])?;
        ids.push(git(&["rev-parse", "HEAD"])?);
    }
    let run = |args: &[&str]| {
        let args = args.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        bisect::execute(root, &args, &AtomicBool::new(false))
    };
    run(&["start", &ids[0], &ids[2]])?;
    run(&["skip"])?;
    let journal = run(&["log"])?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    app.tab(Tab::Bisect);
    ready(&mut app)?;
    app.command("bisect result")?;
    ready(&mut app)?;
    assert_eq!(app.place.tab, Tab::Page);
    assert_eq!(app.preview.lines, [ids[2].clone(), ids[1].clone()]);
    app.step(1);
    app.enter()?;
    ready(&mut app)?;
    assert_eq!(app.place.tab, Tab::History);
    assert_eq!(app.current_oid().as_ref(), Some(&ids[1]));
    app.restore(true)?;
    assert_eq!(app.place.cursor, 1);
    app.restore(true)?;
    ready(&mut app)?;
    assert_eq!(app.place.tab, Tab::Bisect);
    let double = |app: &mut App, x, y| -> Result<()> {
        for _ in 0..2 {
            app.mouse(event::MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            })?;
        }
        Ok(())
    };
    screen(&mut app, 120, 32)?;
    let index = app
        .rows
        .iter()
        .position(|row| row.title == "result")
        .unwrap();
    let list = app.areas.list;
    double(&mut app, list.x + 3, list.y + index as u16)?;
    ready(&mut app)?;
    assert!(screen(&mut app, 80, 24)?.contains("Possible first bad commits"));
    let detail = app.areas.detail;
    double(&mut app, detail.x + 8, detail.y)?;
    ready(&mut app)?;
    assert_eq!(app.place.tab, Tab::History);
    assert_eq!(app.current_oid().as_ref(), Some(&ids[2]));
    app.restore(true)?;
    app.restore(true)?;
    ready(&mut app)?;
    assert_eq!(app.place.tab, Tab::Bisect);
    assert_eq!(app.place.item, index);
    assert_eq!(journal, run(&["log"])?);
    assert_eq!(git(&["rev-parse", "HEAD"])?, ids[2]);
    drop(app);
    run(&["reset"])?;
    run(&["cleanup"])?;
    Ok(())
}

#[test]
fn desktop_selection_and_rename() -> Result<()> {
    if !isolated_ui_test("desktop_selection_and_rename")? {
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let git = |args: &[&str]| -> Result<()> {
        let out = Command::new("git").current_dir(root).args(args).output()?;
        ensure!(
            out.status.success(),
            "{args:?} {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(())
    };
    git(&["init", "--template=", "-q", "-b", "main"])?;
    git(&["config", "user.name", "Test"])?;
    git(&["config", "user.email", "test@example.invalid"])?;
    for (name, data) in [
        ("a.rs", "old\nanchor\n"),
        ("old.txt", "rename\n"),
        ("both.txt", "cached\n"),
    ] {
        std::fs::write(root.join(name), data)?;
    }
    git(&["add", "."])?;
    git(&["commit", "-qm", "initial"])?;
    git(&["mv", "old.txt", "new.txt"])?;
    git(&["rm", "--cached", "both.txt"])?;
    std::fs::write(root.join("mixed.txt"), "staged version\n")?;
    git(&["add", "mixed.txt"])?;
    std::fs::write(root.join("mixed.txt"), "edited again\n")?;
    std::fs::write(root.join("a.rs"), "new\nanchor\nextra\n")?;
    let start = std::fs::read(root.join(".git/index"))?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    ready(&mut app)?;
    assert_eq!(app.picked_count(), 1);
    let pos = |a: &App, name: &str, status: &str| {
        a.rows
            .iter()
            .position(|r| r.title == name && r.key == status)
            .unwrap()
    };
    app.place.item = pos(&app, "both.txt", "D.");
    app.pick_current()?;
    let Target::File(untracked) = &app.rows[pos(&app, "both.txt", "??")].target else {
        unreachable!()
    };
    assert_eq!(app.checked(untracked), 0);
    app.pick_current()?;
    app.change_mode();
    assert!(screen(&mut app, 120, 32)?.contains("1/2 layers"));
    app.change_mode();
    app.place.item = pos(&app, "mixed.txt", "AM");
    app.context_menu()?;
    let staged = app
        .menu
        .as_ref()
        .unwrap()
        .items
        .iter()
        .position(|(title, _)| title.contains("Select only staged changes"))
        .unwrap();
    app.choose_menu(staged)?;
    assert_eq!(app.place.layer, Layer::Index);
    assert_eq!(app.picked_count(), 2);
    app.pick_current()?;
    app.change_mode();
    app.place.item = pos(&app, "new.txt", "R.");
    app.pick_current()?;
    assert_eq!(
        app.confirm.take().unwrap().args,
        ["unstage", "new.txt", "old.txt"]
    );
    app.change_mode();
    app.place.item = pos(&app, "a.rs", ".M");
    app.place.layer = Layer::Disk;
    app.preview_now();
    ready(&mut app)?;
    let title = app.preview.lines.iter().position(|s| s == "-old").unwrap();
    app.place.focus = true;
    app.place.anchor = Some(title);
    app.place.cursor = title + 1;
    app.pick_current()?;
    app.begin_commit();
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.composer.plan.is_none() {
        app.tick()?;
        ensure!(
            Instant::now() < deadline && app.composer.problem.is_empty(),
            "{}",
            app.composer.problem
        );
        thread::sleep(Duration::from_millis(10));
    }
    let plan = app.composer.plan.as_ref().unwrap();
    assert_eq!(plan.files, ["a.rs"]);
    assert!(plan.patch.contains("+new") && !plan.patch.contains("+extra"));
    for (w, h) in [(120, 32), (80, 24), (180, 45)] {
        let text = screen(&mut app, w, h)?;
        assert!(text.contains("Commit message") && text.contains("Commit to main"));
        assert!(app.areas.review_ready);
    }
    screen(&mut app, 45, 10)?;
    assert!(!app.areas.review_ready);
    assert_eq!(std::fs::read(root.join(".git/index"))?, start);
    let original = app.draft_key.clone();
    app.editor.as_mut().unwrap().insert("Draft for main");
    git(&["switch", "-c", "external"])?;
    app.monitor.refresh();
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.ws.status.branch != "external" {
        app.tick()?;
        ensure!(Instant::now() < deadline, "Branch change went unnoticed");
        thread::sleep(Duration::from_millis(15));
    }
    assert!(app.editor.is_none() && app.composer.plan.is_none());
    assert_ne!(app.draft_key, original);
    assert_eq!(app.profile.draft[&original], "Draft for main");
    assert!(!screen(&mut app, 120, 32)?.contains("Draft for main"));
    app.begin_commit();
    assert!(app.editor.as_ref().unwrap().text.is_empty());
    app.save_editor(false)?;
    Ok(())
}

#[test]
fn sample_checkout_frame() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("atlas");
    std::fs::create_dir_all(root.join("src"))?;
    let git = |args: &[&str]| -> Result<()> {
        let out = Command::new("git")
            .current_dir(&root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()?;
        ensure!(out.status.success(), "git {args:?} failed");
        Ok(())
    };
    git(&["init", "--template=", "-q", "-b", "feat/routes"])?;
    let file = root.join("src/routes.rs");
    let source = "pub fn search(routes: Vec<Route>) -> Vec<Route> {\n    let mut paths = Vec::new();\n    for route in routes {\n        paths.push(route);\n    }\n    paths\n}\n";
    std::fs::write(&file, source)?;
    git(&["add", "src/routes.rs"])?;
    git(&["commit", "-qm", "Build routes"])?;
    std::fs::write(
        &file,
        source.replace(
            "paths.push(route);",
            "if route.is_open() {\n            paths.push(route);\n        }",
        ),
    )?;
    std::fs::write(
        root.join("tests.rs"),
        "#[test]\nfn skips_closed_routes() {}\n",
    )?;
    git(&["add", "tests.rs"])?;
    std::fs::write(root.join("travel.md"), "Route notes\n")?;
    let mut app = App::open(Workspace::open(Repo::discover(&root)?)?)?;
    ready(&mut app)?;
    let mut term = Terminal::new(TestBackend::new(120, 25))?;
    term.draw(|frame| app.draw(frame))?;
    let mut snapshot = String::new();
    for row in term.backend().buffer().content.chunks(120) {
        let mut current = None;
        for cell in row {
            let colors = (cell.fg, cell.bg);
            if current != Some(colors) {
                if current.is_some() {
                    snapshot.push_str("</span>");
                }
                let hex = |c| match c {
                    ratatui::style::Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
                    _ => "inherit".into(),
                };
                snapshot += &format!(
                    "<span style=\"color:{};background:{}\">",
                    hex(colors.0),
                    hex(colors.1)
                );
                current = Some(colors);
            }
            snapshot += &cell
                .symbol()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
        }
        snapshot.push_str("</span>\n");
    }
    ensure!(
        snapshot.contains("route.is_open()") && snapshot.contains("feat/routes"),
        "Sample checkout not visible"
    );
    if std::env::var_os("FORKROCK_CAPTURE_SAMPLE").is_some() {
        std::fs::create_dir_all("target")?;
        std::fs::write(
            "target/changes.html",
            format!(
                "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>ForkRock · Changes</title><style>body{{margin:0;display:grid;min-height:100vh;background:#0d131e;color:#dde7f5}}pre{{margin:auto;font:clamp(11px,1.3vw,20px)/1.4 monospace}}</style><pre>{snapshot}</pre></html>\n"
            ),
        )?;
    }
    Ok(())
}

#[test]
fn investigate_line_and_return_to_selection() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let git = |args: &[&str]| -> Result<()> {
        let output = Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()?;
        ensure!(output.status.success(), "git {args:?} failed");
        Ok(())
    };
    git(&["init", "--template=", "-q"])?;
    for version in ["old", "new"] {
        let lines = (1..=80)
            .map(|i| {
                if i == 42 {
                    format!("line {i} {version}\n")
                } else {
                    format!("line {i}\n")
                }
            })
            .collect::<String>();
        std::fs::write(root.join("example.txt"), lines)?;
        git(&["add", "example.txt"])?;
        git(&["commit", "-qm", version])?;
    }
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    app.open_editor(Mode::File, "example.txt#L42".into());
    app.save_editor(true)?;
    ready(&mut app)?;
    assert_eq!(app.place.cursor, 41);
    assert!(screen(&mut app, 80, 24)?.contains("line 42 new"));
    app.file("blame")?;
    ready(&mut app)?;
    assert!(app.ws.status.oid.starts_with(&app.current_oid().unwrap()));
    app.enter()?;
    ready(&mut app)?;
    app.command("parent 1")?;
    ready(&mut app)?;
    let parent = app.current_oid().unwrap();
    assert_ne!(parent, app.ws.status.oid);
    app.graph();
    ready(&mut app)?;
    assert_eq!(app.current_oid(), Some(parent));
    for _ in 0..3 {
        app.restore(true)?;
    }
    assert_eq!(app.place.cursor, 41);
    app.file("versions")?;
    ready(&mut app)?;
    assert!(app.preview.lines.iter().any(|l| l.contains("new")));
    app.restore(true)?;
    app.restore(true)?;
    app.command("42")?;
    app.place.anchor = Some(41);
    app.file("lines")?;
    ready(&mut app)?;
    assert!(app.preview.lines.iter().any(|l| l.contains("line 42 new")));
    app.restore(true)?;
    assert_eq!(app.selection(), (41, 41));
    assert_eq!(app.place.anchor, Some(41));
    Ok(())
}
