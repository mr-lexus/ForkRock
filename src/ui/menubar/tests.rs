use super::*;
use crate::ui::tests::{isolated_ui_test, screen};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn click(app: &mut App, column: u16, row: u16) -> Result<()> {
    app.mouse(event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

#[test]
fn opening_a_project_requires_a_deliberate_confirmation() {
    let mut prompt = Confirmation {
        project: None,
        syntax: Default::default(),
        args: vec!["open".into(), "123".into()],
        message: String::new(),
        scroll: 0,
        preview: String::new(),
    };
    for code in [
        KeyCode::Char('Y'),
        KeyCode::Char('y'),
        KeyCode::Char('н'),
        KeyCode::Char('Н'),
        KeyCode::Enter,
    ] {
        assert_eq!(confirms_trust(key(code)), code != KeyCode::Enter);
        assert!(prompt.accepts(key(code)));
        for event in [
            KeyEvent {
                kind: KeyEventKind::Repeat,
                ..key(code)
            },
            KeyEvent {
                kind: KeyEventKind::Release,
                ..key(code)
            },
            KeyEvent::new(code, KeyModifiers::CONTROL),
            KeyEvent::new(code, KeyModifiers::ALT),
        ] {
            assert!(!confirms_trust(event));
            assert!(!prompt.accepts(event));
        }
    }
    assert!(confirms_trust(KeyEvent::new(
        KeyCode::Char('y'),
        KeyModifiers::SHIFT
    )));
    assert!(prompt.accepts(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::SHIFT)));
    prompt.args[0] = "discard".into();
    assert!(prompt.accepts(key(KeyCode::Char('Y'))));
    for code in [KeyCode::Char('y'), KeyCode::Char('Н'), KeyCode::Enter] {
        assert!(!prompt.accepts(key(code)));
    }
}

#[test]
fn adaptive_menu_keeps_focus_and_draft() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "main"])?;
    let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
    for (width, height) in [(40, 10), (71, 20), (72, 18), (120, 16), (150, 40)] {
        let text = screen(&mut app, width, height)?;
        let wide = width >= 72 && height >= 18;
        assert_eq!(text.contains("Menu ▾"), !wide);
        let mut sections = 0;
        for (r, action) in &app.areas.buttons {
            if let Action::Bar(section) = action {
                sections += 1;
                assert_eq!(r.y, 0);
                assert!(r.right() <= width);
                assert_eq!(matches!(section, Section::Root), !wide);
            }
        }
        assert_eq!(sections, if wide { 6 } else { 1 });
        click(&mut app, 2, 0)?;
        if !wide {
            screen(&mut app, width, height)?;
            assert!(app.menu.as_ref().is_some_and(|m| m.visible.len() == 6));
            app.menu_key(key(KeyCode::Enter))?;
        }
        for section in Section::ALL {
            let frame = screen(&mut app, width, height)?;
            let menu = app.menu.as_ref().unwrap();
            assert!(menu.section == Some(section));
            assert!(frame.contains("Type to filter"));
            assert!(app.areas.menu.bottom() < height);
            app.menu_key(key(KeyCode::Right))?;
        }
        app.menu_key(key(KeyCode::Esc))?;
        assert!(app.menu.is_none());
    }
    app.place.focus = true;
    app.open_editor(Mode::Draft, "Draft ✓".into());
    screen(&mut app, 120, 28)?;
    click(&mut app, 11, 0)?;
    assert!(screen(&mut app, 120, 28)?.contains("Copy text"));
    app.menu_key(key(KeyCode::Esc))?;
    assert_eq!(app.editor.as_ref().unwrap().text, "Draft ✓");
    assert!(app.place.focus);
    app.main_action(Main::SelectAll)?;
    app.editor.as_mut().unwrap().insert("новый");
    assert_eq!(app.editor.as_ref().unwrap().text, "новый");
    Ok(())
}

#[test]
fn repository_actions_review_the_target_without_writing() -> Result<()> {
    if !isolated_ui_test(
        "ui::menubar::tests::repository_actions_review_the_target_without_writing",
    )? {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let git = |args: &[&str]| forkrock::repository::output(root, args);
    git(&["init", "--template=", "-b", "main"])?;
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-m",
        "base",
        "--allow-empty",
    ])?;
    git(&["branch", "feature"])?;
    git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/example/sample.git",
    ])?;
    let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
    projects::remember(&app.ws.repo)?;
    assert_eq!(app.default_branch()?.as_deref(), Some("refs/heads/main"));
    app.main_action(Main::Forget)?;
    assert_eq!(app.confirm.take().unwrap().args[1], "forget");
    app.main_action(Main::Link("issue"))?;
    assert_eq!(
        app.confirm.take().unwrap().preview,
        "https://github.com/example/sample/issues/new"
    );
    app.main_action(Main::Delete)?;
    assert_eq!(app.menu.as_ref().unwrap().visible.len(), 1);
    app.choose_menu(0)?;
    assert_eq!(
        app.confirm.take().unwrap().args,
        ["branch-delete", "feature"]
    );
    for op in ["merge", "squash", "rebase"] {
        app.main_action(Main::Choose(op))?;
        assert!(
            matches!(&app.menu.as_ref().unwrap().items[0].1,Action::Main(Main::Integrate(verb,r)) if *verb==op && r=="refs/heads/feature")
        );
    }
    let clone = root.join("local copy");
    let args = [
        "clone".to_owned(),
        root.display().to_string(),
        clone.display().to_string(),
    ];
    let command = [vec!["project".to_owned()], args.to_vec()].concat();
    let mut invalid = command.clone();
    invalid[2] = "https://secret@example.invalid/n/test.git".into();
    assert!(crate::preview(&app.ws.repo, &invalid).is_err());
    assert!(crate::preview(&app.ws.repo, &command)?.contains("Clone a trusted"));
    app.menu = None;
    projects::execute(&app.ws.repo, &args)?;
    app.after_navigation(&command, true)?;
    assert_eq!(
        app.confirm.take().unwrap().args,
        ["open".to_owned(), args[2].clone()]
    );
    assert!(projects::execute(&app.ws.repo, &args).is_err());
    assert_eq!(Repo::discover(&clone)?.status()?.oid, app.ws.status.oid);
    Ok(())
}

#[test]
fn palette_reuses_the_menu_without_duplicates_or_unavailable_actions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "main"])?;
    let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
    app.open_bar(Section::File)?;
    let palette = app
        .menu
        .as_ref()
        .unwrap()
        .items
        .iter()
        .position(|(label, action)| {
            label.contains("Ctrl+P") && matches!(action, Action::Main(Main::Palette))
        })
        .unwrap();
    app.choose_menu(palette)?;
    let menu = app.menu.as_ref().unwrap();
    assert_eq!(menu.title, "Command palette");
    assert!(matches!(menu.items[0].1, Action::OpenSettings));
    assert!(matches!(menu.items[1].1, Action::ChooseTheme));
    assert!(!menu.items.iter().any(|(_, action)| matches!(
        action,
        Action::Unavailable(_)
            | Action::Main(Main::Palette | Main::Discard)
            | Action::Confirm
            | Action::Submit
            | Action::CopyPath
    )));
    for name in ["repos", "split", "sync"] {
        assert_eq!(
            menu.items
                .iter()
                .filter(|(_, action)| matches!(action, Action::Command(s) if s == name))
                .count(),
            1,
            "{name}"
        );
    }
    for (width, height) in [(40, 10), (80, 24)] {
        let frame = screen(&mut app, width, height)?;
        assert!(frame.contains("Open settings") && frame.contains("Change theme"));
    }
    for c in "CLONE".chars() {
        app.menu_key(key(KeyCode::Char(c)))?;
    }
    assert!(screen(&mut app, 80, 24)?.contains("Clone repository"));
    assert!(app.editor.is_none());
    app.menu_key(key(KeyCode::Enter))?;
    assert!(
        matches!(&app.editor, Some(e) if e.mode == Mode::Command && e.text == "project clone ")
    );
    assert!(app.menu.is_none() && app.confirm.is_none());
    Ok(())
}

#[test]
fn palette_context_action_still_requires_confirmation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "main"])?;
    std::fs::write(tmp.path().join("sample.txt"), "first\n")?;
    let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
    for icons in [true, false] {
        app.icons = icons;
        app.command_palette()?;
        for c in "stage".chars() {
            app.menu_key(key(KeyCode::Char(c)))?;
        }
        let menu = app.menu.as_ref().unwrap();
        assert_eq!(menu.label(0), "Stage\tContext · s");
        screen(&mut app, 80, 24)?;
        app.menu_key(KeyEvent {
            kind: KeyEventKind::Repeat,
            ..key(KeyCode::Enter)
        })?;
        assert!(app.menu.is_some() && app.confirm.is_none());
        if icons {
            app.menu_key(key(KeyCode::Esc))?;
            assert!(app.menu.is_none() && app.confirm.is_none());
        } else {
            let area = app.areas.menu;
            click(&mut app, area.x, area.y)?;
            assert_eq!(app.confirm.as_ref().unwrap().args, ["stage", "sample.txt"]);
            app.action(Action::Cancel)?;
        }
        assert_eq!(app.ws.repo.status()?.counts(), (0, 0, 1));
    }
    Ok(())
}
