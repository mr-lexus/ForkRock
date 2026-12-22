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

fn ready(app: &mut App) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(12);
    while app.busy.is_some() || app.deferred.is_some() {
        ensure!(Instant::now() < deadline, "View did not load");
        app.tick()?;
        thread::sleep(Duration::from_millis(15));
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
