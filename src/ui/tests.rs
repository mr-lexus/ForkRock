use super::*;
use ratatui::{Terminal, backend::TestBackend};
use std::process::Command;

fn screen(app: &mut App, w: u16, h: u16) -> Result<String> {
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
fn edit_unicode_message_in_place() {
    use KeyCode::*;
    let mut e = Editor {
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
