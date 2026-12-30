use super::*;
use crate::ui::tests::{isolated_ui_test, ready, screen};
use std::fs;

fn fixture() -> Result<(tempfile::TempDir, App)> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let git = |args: &[&str]| forkrock::repository::output(root, args);
    git(&["init", "--template=", "-q", "-b", "main"])?;
    git(&["config", "user.name", "Test"])?;
    git(&["config", "user.email", "test@example.invalid"])?;
    git(&["config", "core.autocrlf", "false"])?;
    fs::write(root.join("file"), "first\nsecond\nthird\nanchor\n")?;
    git(&["add", "file"])?;
    git(&["commit", "-qm", "base"])?;
    fs::write(root.join("file"), "FIRST\nSECOND\nTHIRD\nanchor\n")?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    ready(&mut app)?;
    Ok((temp, app))
}

fn mouse(app: &mut App, kind: MouseEventKind, x: u16, y: u16) -> Result<()> {
    app.mouse(event::MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    })
}

fn selected(app: &App) -> Vec<&str> {
    let marks = app.line_marks().unwrap();
    app.preview
        .lines
        .iter()
        .enumerate()
        .filter_map(|(i, s)| (marks.at(i, s) == Some(true)).then_some(s.as_str()))
        .collect()
}

#[test]
fn narrow_changes_and_responsive_draft() -> Result<()> {
    if !isolated_ui_test("ui::selection::tests::narrow_changes_and_responsive_draft")? {
        return Ok(());
    }
    use MouseButton::Left;
    use MouseEventKind::{Down, Drag, Up};
    let (_temp, mut app) = fixture()?;
    let text = screen(&mut app, 120, 32)?;
    assert!(text.contains("Summary") && text.contains("Description (optional)"));
    let field = app
        .areas
        .buttons
        .iter()
        .find(|(rect, action)| matches!(action, Action::Draft) && rect.height > 1)
        .unwrap()
        .0;
    assert!(field.height >= 5);
    let row = |y: u16| {
        text.chars()
            .skip(usize::from(y) * 120)
            .take(120)
            .collect::<String>()
    };
    assert!(row(field.y).contains("Summary"));
    assert!(row(field.y + 1).contains("├───"));
    assert!(row(field.y + 2).contains("Description"));
    mouse(&mut app, Down(Left), field.x + 2, field.y + 2)?;
    let e = app.editor.as_mut().unwrap();
    assert_eq!(e.text, "\n\n");
    e.insert("Описание");
    e.cursor = 0;
    e.insert(&"a".repeat(55));
    let original = e.text.clone();
    for (width, height) in [(120, 32), (80, 24), (160, 40)] {
        let frame = screen(&mut app, width, height)?;
        assert!(frame.contains("Описание") && frame.contains("├───"));
        assert_eq!(app.editor.as_ref().unwrap().text, original);
    }
    // The top repository picker remains clickable over the compact editor.
    screen(&mut app, 48, 16)?;
    let repo = app
        .areas
        .buttons
        .iter()
        .find(|(_, action)| matches!(action, Action::Command(cmd) if cmd == "repos"))
        .unwrap()
        .0;
    assert!(repo.width > 0);
    mouse(&mut app, Down(Left), repo.x, repo.y)?;
    assert!(app.editor.is_none());
    assert_eq!(app.menu.take().unwrap().title, "Repositories");
    assert_eq!(app.profile.draft[&app.draft_key], original);

    screen(&mut app, 100, 26)?;
    let x = app.areas.divider.unwrap();
    let y = app.areas.list.y;
    mouse(&mut app, Down(Left), x, y)?;
    mouse(&mut app, Drag(Left), 0, y)?;
    mouse(&mut app, Up(Left), 0, y)?;
    assert_eq!(app.width(), 10);
    assert_eq!(Profile::load(&app.ws.repo)?.widths["Changes"], 10);
    for icons in [true, false] {
        app.icons = icons;
        let frame = screen(&mut app, 100, 26)?;
        assert_eq!(app.areas.divider, Some(11));
        assert!(frame.contains("Pick ▾"));
        for width in 98..=135 {
            screen(&mut app, width, 18)?;
        }
    }
    app.resize_pane(-5)?;
    assert_eq!(app.width(), 10);
    assert_eq!(Tab::Worktrees.pane_width(0), 20);
    assert_eq!(Tab::Changes.pane_width(100), 75);
    Ok(())
}

#[test]
fn click_and_drag_numbers_preserve_independent_patch_rows() -> Result<()> {
    if !isolated_ui_test(
        "ui::selection::tests::click_and_drag_numbers_preserve_independent_patch_rows",
    )? {
        return Ok(());
    }
    use MouseButton::Left;
    use MouseEventKind::{Down, Drag, Up};
    let (temp, mut app) = fixture()?;
    let index = fs::read(temp.path().join(".git/index"))?;
    let unfocused = screen(&mut app, 140, 28)?;
    assert!(!unfocused.contains("1 -first"));
    assert_eq!(app.areas.line_checks[0].0.width, 4);
    // Clickable numbers in an unfocused patch require the Always setting.
    app.command("numbers always")?;
    let view = screen(&mut app, 140, 28)?;
    assert!(view.contains("1 -first"));
    assert!(view.contains("[x]"));
    let checks = &app.areas.line_checks;
    assert_eq!(checks.len(), 6);
    assert!(checks.iter().all(|(_, _, selected)| *selected));
    let (first, last) = (checks[0].0, checks[5].0);
    // Click the number, then extend the gesture across skipped mouse events.
    mouse(&mut app, Down(Left), first.x + 8, first.y)?;
    assert_eq!(
        selected(&app),
        ["-second", "-third", "+FIRST", "+SECOND", "+THIRD"]
    );
    let partial = screen(&mut app, 140, 28)?;
    assert!(partial.contains("[-] "));
    mouse(&mut app, Drag(Left), first.x + 8, last.y)?;
    mouse(&mut app, Up(Left), first.x + 8, last.y)?;
    assert_eq!(app.picked_count(), 0);

    app.place.split = true;
    screen(&mut app, 140, 28)?;
    let checks = &app.areas.line_checks;
    let (left, right, bottom) = (checks[0].0, checks[1].0, checks[5].0);
    assert_eq!(left.y, right.y);
    assert!(left.x < right.x);
    mouse(&mut app, Down(Left), right.x, right.y)?;
    screen(&mut app, 140, 28)?;
    mouse(&mut app, Drag(Left), right.x, bottom.y)?;
    mouse(&mut app, Up(Left), right.x, bottom.y)?;
    assert_eq!(selected(&app), ["+FIRST", "+SECOND", "+THIRD"]);
    screen(&mut app, 140, 28)?;
    mouse(&mut app, Down(Left), left.x + 6, left.y)?;
    mouse(&mut app, Up(Left), left.x + 6, left.y)?;
    assert_eq!(selected(&app), ["-first", "+FIRST", "+SECOND", "+THIRD"]);
    // Keyboard p toggles the cursor's original row, not both sides.
    app.toggle_line()?;
    assert_eq!(selected(&app), ["+FIRST", "+SECOND", "+THIRD"]);
    app.place.cursor += 1;
    app.place.anchor = Some(app.place.cursor + 1);
    app.pick_current()?;
    assert_eq!(
        selected(&app),
        ["-second", "-third", "+FIRST", "+SECOND", "+THIRD"]
    );
    app.toggle_line()?;
    assert_eq!(selected(&app), ["-third", "+FIRST", "+SECOND", "+THIRD"]);
    app.pick_current()?;
    assert_eq!(selected(&app).len(), 6);
    assert_eq!(app.checked(&app.ws.status.changes[0]), 2);
    app.pick_current()?;
    assert_eq!(app.picked_count(), 0);
    app.change_mode();
    screen(&mut app, 140, 28)?;
    assert!(app.areas.line_checks.is_empty());
    assert_eq!(fs::read(temp.path().join(".git/index"))?, index);
    Ok(())
}

#[test]
fn new_files_keep_unpicked_lines_in_their_original_layer() -> Result<()> {
    if !isolated_ui_test(
        "ui::selection::tests::new_files_keep_unpicked_lines_in_their_original_layer",
    )? {
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let git = |args: &[&str]| forkrock::repository::output(root, args);
    git(&["init", "--template=", "-q", "-b", "main"])?;
    git(&["config", "user.name", "Test"])?;
    git(&["config", "user.email", "test@example.invalid"])?;
    git(&["config", "core.autocrlf", "false"])?;
    let data = "first\r\n@@ literal\r\nlast";
    fs::write(root.join("staged"), data)?;
    git(&["add", "staged"])?;
    fs::write(root.join("new"), data)?;
    let original = fs::read(root.join(".git/index"))?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    ready(&mut app)?;
    for (name, split) in [("new", true), ("staged", false)] {
        app.place.item = app.rows.iter().position(|row| row.title == name).unwrap();
        app.default_layer();
        app.preview_now();
        ready(&mut app)?;
        app.place.split = split;
        let text = screen(&mut app, 140, 28)?;
        assert!(text.contains("@@ literal"));
        let checks = &app.areas.line_checks;
        assert_eq!(checks.len(), 3);
        assert!(checks.iter().all(|(_, _, selected)| !selected));
        let (first, last) = (checks[0].1, checks[2].1);
        app.place.cursor = first;
        app.toggle_line()?;
        app.place.cursor = last;
        app.toggle_line()?;
        assert_eq!(app.checked(&app.ws.status.changes[app.place.item]), 1);
    }
    let selected = app.picks()?;
    let plan = ops::prepare_commit(root, Some(&selected.picks))?;
    assert_eq!(fs::read(root.join(".git/index"))?, original);
    assert_eq!(plan.remaining, ["staged"]);
    plan.commit(root, "Keep first and last")?;
    assert_eq!(git(&["show", "HEAD:new"])?, b"first\r\nlast");
    assert_eq!(git(&["show", "HEAD:staged"])?, b"first\r\nlast");
    assert_eq!(git(&["show", ":new"])?, b"first\r\nlast");
    assert_eq!(git(&["show", ":staged"])?, data.as_bytes());
    for path in ["new", "staged"] {
        assert_eq!(fs::read_to_string(root.join(path))?, data);
    }
    Ok(())
}

#[test]
fn external_changes_require_a_fresh_line_selection() -> Result<()> {
    if !isolated_ui_test("ui::selection::tests::external_changes_require_a_fresh_line_selection")? {
        return Ok(());
    }
    let (temp, mut app) = fixture()?;
    let root = temp.path();
    app.place.cursor = app
        .preview
        .lines
        .iter()
        .position(|line| line == "+FIRST")
        .unwrap();
    app.toggle_line()?;
    fs::write(root.join("file"), "different\n")?;
    assert!(app.picks().is_err_and(|e| e.to_string().contains("Ctrl+R")));
    assert!(app.toggle_line().is_err());
    app.refresh_line_picks();
    app.preview_now();
    ready(&mut app)?;
    assert!(selected(&app).is_empty());
    app.place.cursor = app
        .preview
        .lines
        .iter()
        .position(|line| line == "+different")
        .unwrap();
    app.toggle_line()?;
    fs::write(root.join("other"), "external stage\n")?;
    forkrock::repository::output(root, &["add", "other"])?;
    assert!(app.picks().is_err());
    assert_eq!(
        forkrock::repository::output(root, &["show", ":other"])?,
        b"external stage\n"
    );
    Ok(())
}

#[test]
fn file_checkboxes_keep_four_columns_with_and_without_icons() -> Result<()> {
    if !isolated_ui_test(
        "ui::selection::tests::file_checkboxes_keep_four_columns_with_and_without_icons",
    )? {
        return Ok(());
    }
    let (_temp, mut app) = fixture()?;
    for icons in [true, false] {
        app.icons = icons;
        for offset in 0..=4 {
            let frame = screen(&mut app, 120, 26)?;
            let list = app.areas.list;
            let start = usize::from(list.y) * 120 + usize::from(list.x);
            let mark = frame.chars().skip(start).take(4).collect::<String>();
            let before = app.picked_count();
            assert_eq!(mark, if before == 1 { "[x] " } else { "[ ] " });
            mouse(
                &mut app,
                MouseEventKind::Down(MouseButton::Left),
                list.x + offset,
                list.y,
            )?;
            assert_eq!(
                app.picked_count(),
                if offset == 4 { before } else { 1 - before }
            );
        }
    }
    Ok(())
}

#[test]
fn index_checkbox_matches_staged_and_unstaged_content() -> Result<()> {
    if !isolated_ui_test(
        "ui::selection::tests::index_checkbox_matches_staged_and_unstaged_content",
    )? {
        return Ok(());
    }
    let (temp, mut app) = fixture()?;
    app.change_mode();
    app.resize_pane(-100)?;
    for (state, expected) in [("disk", "[ ] "), ("staged", "[x] "), ("mixed", "[-] ")] {
        match state {
            "staged" => {
                forkrock::repository::output(temp.path(), &["add", "file"])?;
            }
            "mixed" => fs::write(temp.path().join("file"), "more changes\n")?,
            _ => {}
        }
        app.reload_navigation()?;
        app.rows();
        ready(&mut app)?;
        for icons in [true, false] {
            app.icons = icons;
            let frame = screen(&mut app, 80, 24)?;
            let list = app.areas.list;
            let start = usize::from(list.y) * 80 + usize::from(list.x);
            assert_eq!(
                frame.chars().skip(start).take(4).collect::<String>(),
                expected
            );
        }
    }
    Ok(())
}
