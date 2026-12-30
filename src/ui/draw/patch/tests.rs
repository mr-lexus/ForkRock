use super::*;
use crate::ui::tests::{isolated_ui_test, ready, screen};
use forkrock::repository::output;
use std::fs;

#[test]
fn expanded_code_keeps_both_parser_states_and_tracks_the_theme() -> Result<()> {
    if !isolated_ui_test(
        "ui::draw::patch::tests::expanded_code_keeps_both_parser_states_and_tracks_the_theme",
    )? {
        return Ok(());
    }
    use ratatui::{Terminal, backend::TestBackend};
    let repo = tempfile::tempdir()?;
    let root = repo.path();
    output(root, &["init", "--template=", "-b", "local"])?;
    let code = (1..=42)
        .map(|i| match i {
            10 => "/* old\n".to_owned(),
            30 => "*/\n".to_owned(),
            _ => format!("let value_{i:02} = {i};\n"),
        })
        .collect::<String>();
    let file = root.join("file.rs");
    fs::write(&file, &code)?;
    output(root, &["add", "file.rs"])?;
    fs::write(
        &file,
        code.replace("/* old", "// new").replace("*/", "// end"),
    )?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    ready(&mut app)?;
    let mut term = Terminal::new(TestBackend::new(170, 80))?;
    term.draw(|frame| app.draw(frame))?;
    let original = app.preview.lines.clone();
    assert_eq!(app.preview.view.gaps.len(), 3);
    for id in 0..3 {
        click(&mut app, id, Fold::All)?;
        term.draw(|frame| app.draw(frame))?;
    }
    for split in [false, true] {
        app.place.split = split;
        app.profile.light = split;
        term.draw(|frame| app.draw(frame))?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.preview.syntax.colors.context(2, 0, false).is_empty() {
            assert!(Instant::now() < deadline, "context syntax timeout");
            app.preview.syntax.poll();
            thread::sleep(Duration::from_millis(5));
        }
        term.draw(|frame| app.draw(frame))?;
        let cells = &term.backend().buffer().content;
        for sample in ["let value_01", "let value_20", "let value_42"] {
            let occurrences: Vec<_> = cells
                .windows(sample.len())
                .filter(|window| window.iter().map(|c| c.symbol()).collect::<String>() == sample)
                .collect();
            assert_eq!(occurrences.len(), if split { 2 } else { 1 });
            let right = occurrences.last().unwrap();
            assert_ne!(right[0].fg, right[4].fg, "{sample}");
            if split && sample.ends_with("20") {
                let left = occurrences[0];
                assert_eq!(left[0].fg, left[4].fg);
                assert_ne!(left[0].fg, right[0].fg);
            }
        }
        assert_eq!(app.preview.lines, original);
    }
    Ok(())
}

fn mouse(app: &mut App, kind: MouseEventKind, area: Rect, modifiers: KeyModifiers) -> Result<()> {
    app.mouse(event::MouseEvent {
        kind,
        column: area.x,
        row: area.y,
        modifiers,
    })
}

fn click(app: &mut App, id: usize, action: Fold) -> Result<()> {
    let hit = app
        .areas
        .folds
        .iter()
        .find(|(_, i, a)| *i == id && *a == action)
        .unwrap()
        .0;
    mouse(
        app,
        MouseEventKind::Down(MouseButton::Left),
        hit,
        KeyModifiers::NONE,
    )
}

fn drag_code(app: &mut App, start: Rect, end: Rect) -> Result<()> {
    use MouseButton::Left;
    use MouseEventKind::{Down, Drag, Up};
    mouse(app, Down(Left), start, KeyModifiers::NONE)?;
    mouse(app, Drag(Left), end, KeyModifiers::NONE)?;
    mouse(app, Up(Left), end, KeyModifiers::NONE)
}

#[test]
fn drag_copies_code_bytes_and_only_the_selected_side() -> Result<()> {
    if !isolated_ui_test(
        "ui::draw::patch::tests::drag_copies_code_bytes_and_only_the_selected_side",
    )? {
        return Ok(());
    }
    let repo = tempfile::tempdir()?;
    output(repo.path(), &["init", "--template=", "-b", "local"])?;
    let mut app = App::open(Workspace::open(Repo::discover(repo.path())?)?)?;
    let patch = "@@ -1,2 +1,2 @@\n-older\n-before\n+\t火я e\u{301} sample_id\n+second";
    for split in [false, true] {
        app.page("Patch", patch);
        app.place.split = split;
        screen(&mut app, 140, 24)?;
        let code = |i| {
            app.areas
                .text_hits
                .iter()
                .find(|h| h.line == Content::Patch(i))
                .unwrap()
                .area
        };
        let first = code(3);
        let mut last = code(4);
        last.x += 2;
        drag_code(&mut app, last, first)?;
        assert_eq!(app.place.anchor, None);
        let expected = "\t火я e\u{301} sample_id\nsec";
        assert_eq!(app.preview.selected_text().as_deref(), Some(expected));
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 24))?;
        term.draw(|frame| app.draw(frame))?;
        let palette = Palette::new(app.theme());
        let cells = term.backend().buffer();
        assert_eq!(cells[(last.x, last.y)].bg, palette.accent);
        assert_ne!(cells[(last.x + 1, last.y)].bg, palette.accent);
        app.copy_lines()?;
        assert_eq!(
            app.confirm.take().unwrap().args,
            ["project", "copy", expected]
        );
        mouse(
            &mut app,
            MouseEventKind::Down(MouseButton::Right),
            first,
            KeyModifiers::NONE,
        )?;
        assert!(
            app.menu
                .as_ref()
                .unwrap()
                .label(0)
                .contains("Copy selected text")
        );
        app.choose_menu(0)?;
        assert_eq!(
            app.confirm.take().unwrap().args,
            ["project", "copy", expected]
        );
        assert!(app.preview.view.clear_text());
        assert!(app.preview.selected_text().is_none());
        let mut start = first;
        start.x += 5; // Second cell of 火.
        let mut end = first;
        end.x += 8; // Combined e and acute accent.
        drag_code(&mut app, start, end)?;
        assert_eq!(app.preview.selected_text().as_deref(), Some("火я e\u{301}"));
        assert_eq!(app.preview.lines.join("\n"), patch);
    }
    Ok(())
}

#[test]
fn code_selection_respects_wrapping_and_horizontal_scroll() -> Result<()> {
    if !isolated_ui_test(
        "ui::draw::patch::tests::code_selection_respects_wrapping_and_horizontal_scroll",
    )? {
        return Ok(());
    }
    let repo = tempfile::tempdir()?;
    output(repo.path(), &["init", "--template=", "-b", "local"])?;
    let mut app = App::open(Workspace::open(Repo::discover(repo.path())?)?)?;
    let code = format!("head{}TAIL", "abc".repeat(55));
    for split in [false, true] {
        app.page("Patch", &format!("@@ -1 +1 @@\n-old\n+{code}"));
        app.place.split = split;
        app.place.wrap = true;
        screen(&mut app, 92, 28)?;
        let mut rows = app
            .areas
            .text_hits
            .iter()
            .filter(|h| h.line == Content::Patch(2));
        let mut start = rows.next().unwrap().area;
        let last = rows.next_back().unwrap();
        let mut end = last.area;
        start.x += 2;
        end.x += last.bytes.len() as u16 - 1;
        drag_code(&mut app, start, end)?;
        assert_eq!(app.preview.selected_text().as_deref(), Some(&code[2..]));
        app.place.wrap = false;
        app.place.horizontal = 5;
        screen(&mut app, 92, 28)?;
        let first = app
            .areas
            .text_hits
            .iter()
            .find(|h| h.line == Content::Patch(2))
            .unwrap()
            .area;
        end = first;
        end.x += 2;
        drag_code(&mut app, first, end)?;
        assert_eq!(
            app.preview.selected_text().unwrap(),
            if split { "bca" } else { "abc" }
        );
    }
    Ok(())
}

#[test]
fn double_click_does_not_toggle_a_newly_visible_checkbox() -> Result<()> {
    if !isolated_ui_test(
        "ui::draw::patch::tests::double_click_does_not_toggle_a_newly_visible_checkbox",
    )? {
        return Ok(());
    }
    use MouseButton::Left;
    use MouseEventKind::{Down, Up};
    let repo = tempfile::tempdir()?;
    let root = repo.path();
    output(root, &["init", "--template=", "-b", "local"])?;
    fs::write(root.join("file.rs"), "первая_строка = 2;\n")?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    ready(&mut app)?;
    app.place.focus = false;
    screen(&mut app, 140, 32)?;
    let before = app.picked_count();
    let first = app.areas.text_hits.first().unwrap().area;
    mouse(&mut app, Down(Left), first, KeyModifiers::NONE)?;
    mouse(&mut app, Up(Left), first, KeyModifiers::NONE)?;
    screen(&mut app, 140, 32)?;
    assert!(
        app.areas
            .line_checks
            .iter()
            .any(|(r, ..)| r.contains(Position::new(first.x, first.y)))
    );
    mouse(&mut app, Down(Left), first, KeyModifiers::NONE)?;
    mouse(&mut app, Up(Left), first, KeyModifiers::NONE)?;
    assert_eq!(app.picked_count(), before);
    assert_eq!(
        app.preview.selected_text().as_deref(),
        Some("первая_строка")
    );
    Ok(())
}

#[test]
fn expand_both_ends_all_and_fold_preserves_patch_and_picks() -> Result<()> {
    if !isolated_ui_test(
        "ui::draw::patch::tests::expand_both_ends_all_and_fold_preserves_patch_and_picks",
    )? {
        return Ok(());
    }
    let repo = tempfile::tempdir()?;
    let root = repo.path();
    output(root, &["init", "--template=", "-b", "local"])?;
    let base = (1..=140)
        .map(|i| format!("line-{i:03}\n"))
        .collect::<String>();
    fs::write(root.join("file"), &base)?;
    output(root, &["add", "file"])?;
    let disk = base
        .replace("line-010", "first\nextra")
        .replace("line-110", "second");
    fs::write(root.join("file"), &disk)?;
    let index = fs::read(root.join(".git/index"))?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    ready(&mut app)?;
    app.place.focus = true;
    let original = app.preview.lines.clone();
    let second = original.iter().position(|line| line == "+second").unwrap();
    let view = screen(&mut app, 140, 165)?;
    assert!(view.contains("93 hidden") && !view.contains("line-014"));
    assert_eq!(app.preview.view.gaps.len(), 3);
    assert_eq!(app.preview.view.gaps[1].numbers, [14, 15]);
    click(&mut app, 1, Fold::Top)?;
    let view = screen(&mut app, 140, 165)?;
    assert!(view.contains("73 hidden") && view.contains("line-014") && view.contains("line-033"));
    assert!(!view.contains("line-034"));
    assert!(app.toggle_line().is_err());
    assert!(app.patch_range().is_err());
    let mut start = app
        .areas
        .text_hits
        .iter()
        .find(|h| h.line == Content::Context(1, 0))
        .unwrap()
        .area;
    start.x += 5;
    let mut end = start;
    end.x += 2;
    drag_code(&mut app, start, end)?;
    app.copy_lines()?;
    assert_eq!(app.confirm.take().unwrap().args, ["project", "copy", "014"]);
    assert!(app.toggle_line().is_err());
    assert!(app.patch_range().is_err());
    click(&mut app, 1, Fold::Bottom)?;
    app.command("split")?;
    let view = screen(&mut app, 140, 165)?;
    assert!(view.contains("53 hidden") && !view.contains("line-086"));
    assert!(view.contains("  87  line-087") && view.contains("  88  line-087"));
    // Git may repeat line-106 in the next @@ header.
    assert!(view.contains(" 106  line-106") && view.contains(" 107  line-106"));
    click(&mut app, 1, Fold::All)?;
    let view = screen(&mut app, 140, 165)?;
    assert_eq!(view.matches("line-060").count(), 2);
    assert_eq!(view.matches("93 unchanged lines").count(), 2);
    assert!(!view.contains("line-001") && !view.contains("line-140"));
    assert_eq!(app.areas.line_checks.len(), 5);
    let rect = app
        .areas
        .line_checks
        .iter()
        .find(|(_, i, _)| *i == second)
        .unwrap()
        .0;
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        rect,
        KeyModifiers::NONE,
    )?;
    assert_eq!(app.place.cursor, second);
    screen(&mut app, 140, 165)?;
    let checked = app.line_marks().unwrap().at(second, "+second");
    click(&mut app, 1, Fold::Close)?;
    let view = screen(&mut app, 140, 165)?;
    assert!(view.contains("93 hidden") && !view.contains("line-060"));
    assert_eq!(app.line_marks().unwrap().at(second, "+second"), checked);
    assert_eq!(app.preview.lines, original);
    assert_eq!(fs::read(root.join(".git/index"))?, index);
    assert_eq!(fs::read_to_string(root.join("file"))?, disk);
    Ok(())
}

#[test]
fn wrapped_patch_scrolls_inside_a_single_change_and_keeps_source_hits() -> Result<()> {
    if !isolated_ui_test(
        "ui::draw::patch::tests::wrapped_patch_scrolls_inside_a_single_change_and_keeps_source_hits",
    )? {
        return Ok(());
    }
    use MouseEventKind::*;
    let repo = tempfile::tempdir()?;
    output(repo.path(), &["init", "--template=", "-b", "local"])?;
    let mut app = App::open(Workspace::open(Repo::discover(repo.path())?)?)?;
    let text = format!("@@ -1 +1 @@\n-short\n+\t{}THE-END", "火я".repeat(1500));
    for split in [false, true] {
        app.page("Test patch", &text);
        app.place.split = split;
        let view = screen(&mut app, 100, 16)?;
        assert!(view.contains("Wrap W"));
        let area = app.areas.detail;
        mouse(&mut app, ScrollDown, area, KeyModifiers::SHIFT)?;
        assert_eq!((app.place.horizontal, app.place.top), (5, 0));
        mouse(&mut app, ScrollLeft, area, KeyModifiers::NONE)?;
        assert_eq!(app.place.horizontal, 0);
        mouse(&mut app, ScrollRight, area, KeyModifiers::NONE)?;
        assert_eq!(app.place.horizontal, 5);
        let hit = app
            .areas
            .buttons
            .iter()
            .find(|(_, a)| matches!(a,Action::Command(s) if s=="wrap"))
            .unwrap()
            .0;
        mouse(&mut app, Down(MouseButton::Left), hit, KeyModifiers::NONE)?;
        assert!(screen(&mut app, 100, 16)?.contains("Unwrap W"));
        assert_eq!(app.place.horizontal, 0);
        mouse(&mut app, ScrollDown, area, KeyModifiers::SHIFT)?;
        assert_eq!((app.place.horizontal, app.place.top), (0, 0));
        for _ in 0..4 {
            mouse(&mut app, ScrollDown, area, KeyModifiers::NONE)?;
            screen(&mut app, 100, 16)?;
        }
        assert_eq!((app.place.top, app.place.cursor), (12, 2));
        if split {
            assert_eq!(app.areas.detail_line(area.x, area.y), None);
        }
        assert_eq!(app.areas.detail_line(area.right() - 1, area.y), Some(2));
        app.step_detail(isize::MAX);
        assert!(screen(&mut app, 100, 16)?.contains("THE-END"));
        app.command("wrap off")?;
        screen(&mut app, 100, 16)?;
        assert_eq!((app.place.top, app.place.cursor), (0, 2));
        assert_eq!(app.preview.lines.join("\n"), text);
    }
    Ok(())
}
