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
