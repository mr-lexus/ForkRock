use super::*;
use crate::ui::tests::{isolated_ui_test, screen};
use KeyCode::{Delete, Down, End, Enter, Esc, Left, Right, Tab};

fn repo() -> Result<(tempfile::TempDir, Repo)> {
    let dir = tempfile::tempdir()?;
    forkrock::repository::output(dir.path(), &["init", "--template=", "-b", "main"])?;
    let repo = Repo::discover(dir.path())?;
    Ok((dir, repo))
}

fn open(repo: &Repo) -> Result<App> {
    App::open(Workspace::open(repo.clone())?)
}

fn press(app: &mut App, code: KeyCode) -> Result<()> {
    app.menu_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn search(app: &mut App, query: &str) -> Result<()> {
    for ch in query.chars() {
        press(app, KeyCode::Char(ch))?;
    }
    assert_eq!(app.menu.as_ref().unwrap().visible.len(), 1, "{query}");
    Ok(())
}

fn mouse(app: &mut App, kind: MouseEventKind) -> Result<()> {
    app.mouse(event::MouseEvent {
        kind,
        column: app.areas.menu.x,
        row: app.areas.menu.y,
        modifiers: KeyModifiers::NONE,
    })
}

#[test]
fn preview_preserves_selection_and_writes_only_on_accept() -> Result<()> {
    if !isolated_ui_test(
        "ui::settings::tests::preview_preserves_selection_and_writes_only_on_accept",
    )? {
        return Ok(());
    }
    let (_dir, repo) = repo()?;
    let mut app = open(&repo)?;
    app.save(|p| {
        p.light = true;
        p.draft.insert("sample".into(), "Keep this".into());
    })?;
    let path = Profile::path(&repo)?;
    let before = std::fs::read(&path)?;
    app.page("Preview", "@@ -1 +1 @@\n-old\n+new");
    app.place.anchor = Some(1);
    app.place.cursor = 2;
    for (width, height) in [(40, 10), (80, 24)] {
        app.command("palette")?;
        search(&mut app, "change theme")?;
        app.choose_menu(0)?;
        assert_eq!(app.menu.as_ref().unwrap().visible.len(), 26);
        assert_eq!(app.theme(), Theme::ForkRockLight);
        press(&mut app, End)?;
        assert!(screen(&mut app, width, height)?.contains("Monokai"));
        assert_eq!(app.theme(), Theme::MonokaiExtended);
        let first = app.areas.menu_first;
        mouse(&mut app, MouseEventKind::ScrollUp)?;
        screen(&mut app, width, height)?;
        assert_eq!(app.areas.menu_first, first - 1);
        mouse(&mut app, MouseEventKind::Moved)?;
        assert_eq!(app.theme(), Theme::MonokaiExtended);
        press(&mut app, KeyCode::Up)?;
        assert_eq!(app.theme(), Theme::GithubLight);
        press(&mut app, Esc)?;
        assert!(app.menu.is_none() && app.place.focus);
        assert_eq!((app.place.anchor, app.place.cursor), (Some(1), 2));
        assert_eq!(app.theme(), Theme::ForkRockLight);
        assert!(Preferences::load(&repo)?.global.theme.is_none());
        assert_eq!(std::fs::read(&path)?, before);
    }

    app.command("themes")?;
    search(&mut app, "nord")?;
    assert_eq!(app.theme(), Theme::Nord);
    screen(&mut app, 40, 10)?;
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left))?;
    assert!(app.menu.is_none());
    assert_eq!(open(&repo)?.theme(), Theme::Nord);
    Ok(())
}

#[test]
fn theme_filters_keep_search_preview_and_scope_independent() -> Result<()> {
    if !isolated_ui_test(
        "ui::settings::tests::theme_filters_keep_search_preview_and_scope_independent",
    )? {
        return Ok(());
    }
    let (_dir, repo) = repo()?;
    let mut app = open(&repo)?;
    for (width, height) in [(40, 10), (100, 26)] {
        app.command("themes")?;
        let all = screen(&mut app, width, height)?;
        assert!(all.contains("[All]") && all.contains("←→ filter"));
        assert!(app.areas.menu.height >= 2);
        press(&mut app, Right)?;
        let light = app.menu.as_ref().unwrap();
        assert_eq!(light.visible.len(), 10);
        assert!(light.visible.iter().all(|&i| Theme::ALL[i].is_light()));
        press(&mut app, Down)?;
        assert_eq!(app.theme(), Theme::WarmPaper);
        press(&mut app, Left)?;
        assert_eq!(app.theme(), Theme::WarmPaper);
        press(&mut app, Left)?;
        let dark = app.menu.as_ref().unwrap();
        assert_eq!(dark.visible.len(), 16);
        assert!(dark.visible.iter().all(|&i| !Theme::ALL[i].is_light()));
        assert!(screen(&mut app, width, height)?.contains("[Dark]"));
        search(&mut app, "plum")?;
        assert_eq!(app.theme(), Theme::PlumRose);
        press(&mut app, Left)?;
        assert!(screen(&mut app, width, height)?.contains("No matches"));
        press(&mut app, Enter)?;
        press(&mut app, Tab)?;
        let empty = screen(&mut app, width, height)?;
        assert!(empty.contains("Theme · Repository") && empty.contains("[Light]"));
        assert!(empty.contains("plum") && empty.contains("No matches"));
        let (button, _) = app
            .areas
            .theme_filters
            .iter()
            .find(|(_, filter)| *filter == ThemeFilter::Dark)
            .unwrap();
        app.mouse(event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: button.x + 1,
            row: button.y,
            modifiers: KeyModifiers::NONE,
        })?;
        assert_eq!(app.theme(), Theme::PlumRose);
        assert!(screen(&mut app, width, height)?.contains("[Dark]"));
        press(&mut app, Esc)?;
        assert_eq!(open(&repo)?.theme(), Theme::ForkRockDark);
    }

    app.command("themes")?;
    press(&mut app, Right)?;
    search(&mut app, "sage")?;
    screen(&mut app, 40, 10)?;
    press(&mut app, Enter)?;
    assert_eq!(open(&repo)?.theme(), Theme::Sage);
    Ok(())
}

#[test]
fn overrides_are_per_repository_and_reset_individually() -> Result<()> {
    if !isolated_ui_test(
        "ui::settings::tests::overrides_are_per_repository_and_reset_individually",
    )? {
        return Ok(());
    }
    let (_one, first) = repo()?;
    let (_two, second) = repo()?;
    let mut app = open(&first)?;
    app.command("themes")?;
    search(&mut app, "tokyo night")?;
    screen(&mut app, 80, 24)?;
    press(&mut app, Enter)?;
    app.command("numbers always")?;
    app.command("settings")?;
    press(&mut app, Tab)?;
    search(&mut app, "appearance theme")?;
    app.choose_menu(0)?;
    search(&mut app, "dracula")?;
    screen(&mut app, 40, 10)?;
    press(&mut app, Enter)?;
    let parent = app.menu.as_ref().unwrap();
    assert!(parent.kind == Kind::Settings(Scope::Repository));
    assert_eq!(parent.query, "appearance theme");
    assert!(parent.label(0).contains("* Dracula"));
    press(&mut app, Esc)?;

    app.switch(second)?;
    assert_eq!(app.theme(), Theme::TokyoNight);
    assert_eq!(app.line_numbers(), LineNumbers::Focus);
    app.switch(first.clone())?;
    assert_eq!(app.theme(), Theme::Dracula);
    app.command("themes")?;
    assert!(app.menu.as_ref().unwrap().kind == Kind::Themes(Scope::Repository, ThemeFilter::All));
    press(&mut app, Tab)?;
    assert_eq!(app.theme(), Theme::TokyoNight);
    press(&mut app, Esc)?;
    assert_eq!(app.theme(), Theme::Dracula);

    app.command("settings")?;
    search(&mut app, "theme")?;
    press(&mut app, Delete)?;
    assert_eq!(app.theme(), Theme::Dracula);
    press(&mut app, Tab)?;
    press(&mut app, Delete)?;
    assert_eq!(app.theme(), Theme::TokyoNight);
    let reopened = open(&first)?;
    assert!(reopened.preferences.local.theme.is_none());
    assert_eq!(reopened.line_numbers(), LineNumbers::Always);
    Ok(())
}

#[test]
fn clearing_recent_searches_requires_an_explicit_choice() -> Result<()> {
    if !isolated_ui_test(
        "ui::settings::tests::clearing_recent_searches_requires_an_explicit_choice",
    )? {
        return Ok(());
    }
    let (_dir, repo) = repo()?;
    let mut app = open(&repo)?;
    app.save(|p| {
        p.remember("recent".into());
        p.queries.insert("saved".into(), "keep".into());
    })?;
    app.command("settings")?;
    search(&mut app, "search history")?;
    app.choose_menu(0)?;
    assert!(screen(&mut app, 80, 24)?.contains("Clear recent searches?"));
    press(&mut app, KeyCode::Char('d'))?;
    press(&mut app, Enter)?;
    assert_eq!(Profile::load(&repo)?.recent, ["recent"]);
    assert!(!app.profile.no_history);
    app.choose_menu(0)?;
    press(&mut app, Down)?;
    screen(&mut app, 80, 24)?;
    press(&mut app, Enter)?;
    let profile = Profile::load(&repo)?;
    assert!(profile.no_history && profile.recent.is_empty());
    assert_eq!(profile.queries["saved"], "keep");
    Ok(())
}

#[test]
fn scoped_toggles_preserve_session_changes_and_legacy_icons() -> Result<()> {
    if !isolated_ui_test(
        "ui::settings::tests::scoped_toggles_preserve_session_changes_and_legacy_icons",
    )? {
        return Ok(());
    }
    let (_dir, repo) = repo()?;
    let state = forkrock::state_dir()?;
    std::fs::write(state.join("plain-icons"), "")?;
    let mut app = open(&repo)?;
    assert!(!app.icons);
    for name in ["icons", "mouse", "default view", "line numbers"] {
        app.command("settings")?;
        search(&mut app, name)?;
        app.choose_menu(0)?;
        assert!(app.menu.as_ref().unwrap().kind == Kind::Settings(Scope::Application));
        press(&mut app, Esc)?;
    }
    let mut app = open(&repo)?;
    assert!(app.icons && !app.mouse_enabled && app.place.split);
    assert_eq!(app.line_numbers(), LineNumbers::Off);
    app.command("history")?;
    assert!(app.place.split);
    app.command("split")?;
    app.command("settings")?;
    press(&mut app, Tab)?;
    search(&mut app, "mouse")?;
    press(&mut app, Delete)?;
    assert!(
        !Profile::path(&repo)?
            .with_extension("preferences.json")
            .exists()
    );
    app.choose_menu(0)?;
    assert!(app.mouse_enabled && !app.place.split);
    assert!(open(&repo)?.mouse_enabled);
    press(&mut app, Delete)?;
    assert!(!open(&repo)?.mouse_enabled);
    Ok(())
}

#[test]
fn wrap_defaults_and_overrides_follow_the_selected_scope() -> Result<()> {
    if !isolated_ui_test(
        "ui::settings::tests::wrap_defaults_and_overrides_follow_the_selected_scope",
    )? {
        return Ok(());
    }
    let (_dir, repo) = repo()?;
    let mut app = open(&repo)?;
    assert!(!app.place.wrap);
    app.place.horizontal = 12;
    app.command("settings")?;
    search(&mut app, "wrap")?;
    app.choose_menu(0)?;
    assert!(app.place.wrap);
    assert_eq!(app.place.horizontal, 0);
    assert!(open(&repo)?.place.wrap);

    press(&mut app, Tab)?;
    app.choose_menu(0)?;
    assert!(!app.place.wrap);
    assert!(!open(&repo)?.place.wrap);
    press(&mut app, Delete)?;
    assert!(app.place.wrap);
    assert!(Preferences::load(&repo)?.local.wrap.is_none());
    Ok(())
}

#[test]
fn failed_write_restores_theme_without_overwriting_other_settings() -> Result<()> {
    if !isolated_ui_test(
        "ui::settings::tests::failed_write_restores_theme_without_overwriting_other_settings",
    )? {
        return Ok(());
    }
    let (_dir, repo) = repo()?;
    let mut app = open(&repo)?;
    app.choose_theme();
    search(&mut app, "nord")?;
    press(&mut app, Tab)?;
    assert_eq!(app.theme(), Theme::Nord);
    let path = Profile::path(&repo)?.with_extension("preferences.json");
    std::fs::write(&path, "invalid")?;
    assert!(app.choose_menu(0).is_err());
    assert_eq!(app.theme(), Theme::ForkRockDark);
    assert_eq!(std::fs::read(path)?, b"invalid");
    Ok(())
}

#[test]
fn repository_shortcut_shadows_application_binding() -> Result<()> {
    if !isolated_ui_test("ui::settings::tests::repository_shortcut_shadows_application_binding")? {
        return Ok(());
    }
    let (_dir, repo) = repo()?;
    let mut app = open(&repo)?;
    app.command("settings")?;
    search(&mut app, "keyboard shortcuts")?;
    app.choose_menu(0)?;
    app.choose_menu(0)?;
    let editor = app.editor.as_mut().unwrap();
    assert!(editor.mode == Mode::Binding(Scope::Application));
    editor.insert("q j");
    app.notice = app.save_editor(true).unwrap_err().to_string();
    assert!(screen(&mut app, 40, 10)?.contains("Choose one key"));
    let editor = app.editor.as_mut().unwrap();
    editor.select_all = true;
    editor.insert("J j");
    app.save_editor(true)?;
    assert_eq!(app.effective_bindings()["J"], "j");
    assert!(app.command("map q k").is_err());
    app.command("map J k")?;
    // Saving a binding returns to the searchable settings menu.
    app.menu = None;
    let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
    assert_eq!(app.shortcut(key('О')), KeyCode::Char('k'));
    app.command("map О h")?;
    assert_eq!(app.shortcut(key('О')), KeyCode::Char('h'));
    app.command("unmap О")?;
    app.prefix = Some(' ');
    assert_eq!(app.shortcut(key('ф')), KeyCode::Char('a'));
    assert_eq!(app.shortcut(key('О')), KeyCode::Char('J'));
    app.prefix = None;
    assert_eq!(app.shortcut(key('с')), KeyCode::Char('c'));
    app.open_editor(Mode::Draft, String::new());
    assert_eq!(app.shortcut(key('с')), KeyCode::Char('с'));
    assert_eq!(
        app.shortcut(KeyEvent::new(KeyCode::Char('ы'), KeyModifiers::CONTROL)),
        KeyCode::Char('s')
    );
    app.editor = None;
    app.confirm = Some(Confirmation::new(vec!["discard".into()], String::new()));
    assert_eq!(app.shortcut(key('Н')), KeyCode::Char('Н'));
    let mut reopened = open(&repo)?;
    assert_eq!(reopened.effective_bindings()["J"], "k");
    reopened.command("settings")?;
    assert_eq!(reopened.shortcut(key('о')), KeyCode::Char('о'));
    press(&mut reopened, Tab)?;
    search(&mut reopened, "keyboard")?;
    reopened.choose_menu(0)?;
    search(&mut reopened, "remove J")?;
    reopened.choose_menu(0)?;
    assert_eq!(reopened.effective_bindings()["J"], "j");
    assert!(!Profile::load(&repo)?.keys.contains_key("J"));
    Ok(())
}
