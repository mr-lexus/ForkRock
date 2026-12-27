use super::*;
use crate::ui::tests::{isolated_ui_test, ready, screen};
use forkrock::repository::output;
use std::fs;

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
