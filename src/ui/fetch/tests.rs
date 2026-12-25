use super::*;
use crate::ui::tests::isolated_ui_test;
use ratatui::{Terminal, backend::TestBackend};
use std::path::Path;

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = forkrock::repository::output(root, args)?;
    Ok(String::from_utf8(output)?.trim().to_owned())
}

fn header(app: &mut App, width: u16) -> Result<String> {
    let mut term = Terminal::new(TestBackend::new(width, 24))?;
    term.draw(|frame| app.draw(frame))?;
    Ok(term
        .backend()
        .buffer()
        .content
        .iter()
        .skip(usize::from(app.areas.tabs.y - 1) * usize::from(width))
        .take(width as usize)
        .map(|c| c.symbol())
        .collect())
}

fn click(app: &mut App, column: u16, row: u16) -> Result<()> {
    app.mouse(event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn wait_for_fetch(app: &mut App) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(15);
    while app.fetch_running() {
        ensure!(Instant::now() < deadline, "Fetch timed out");
        app.poll_fetch()?;
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

#[test]
fn clickable_counters_and_fetch_fit_narrow_windows() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    git(tmp.path(), &["init", "--template=", "-b", "local"])?;
    let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
    app.ws.status.oid = "a".repeat(40);
    app.ws.status.upstream = "origin/main".into();
    app.ws.status.delta = "+3 -7".into();
    for width in [40, 52, 80, 110, 132, 180] {
        let line = header(&mut app, width)?;
        assert!(
            line.contains("Fetch") && line.contains("Compare ↑3 ↓7"),
            "{line}"
        );
        if width >= 80 {
            assert!(line.contains("F5") && line.contains("never"), "{line}");
        }
        if width >= 110 {
            assert!(line.contains("origin/main"), "{line}");
        }
        for (marker, incoming) in [('↑', false), ('↓', true)] {
            let x = line.chars().position(|c| c == marker).unwrap() as u16;
            let hits = app
                .areas
                .buttons
                .iter()
                .filter(|(area, _)| area.contains(Position::new(x, app.areas.tabs.y - 1)))
                .collect::<Vec<_>>();
            assert_eq!(hits.len(), 1);
            assert!(
                matches!(hits[0].1, Action::Nav(Nav::CompareUpstream(value)) if value == incoming)
            );
        }
    }
    app.ws.status.delta.clear();
    assert!(header(&mut app, 80)?.contains("↑? ↓?"));
    app.ws.status.upstream.clear();
    assert!(header(&mut app, 80)?.contains("Publish"));
    app.ws.status.upstream = format!("{}/main", "長".repeat(90));
    for delta in ["+0 -0", "+5 -0", "+0 -6", "+999999999 -999999999"] {
        app.ws.status.delta = delta.into();
        for width in [40, 52, 80, 100, 110, 132] {
            let line = header(&mut app, width)?;
            assert!(line.ends_with(" ▾ "), "{line}");
            assert!(
                app.areas
                    .buttons
                    .iter()
                    .all(|(rect, _)| rect.right() <= width)
            );
        }
    }
    Ok(())
}

#[test]
fn toolbar_reviews_push_and_pull_and_fetches_independently() -> Result<()> {
    if !isolated_ui_test(
        "ui::fetch::tests::toolbar_reviews_push_and_pull_and_fetches_independently",
    )? {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    git(root, &["init", "--template=", "-b", "local"])?;
    git(root, &["config", "user.email", "fetch@test.invalid"])?;
    git(root, &["config", "user.name", "Fetch"])?;
    git(root, &["commit", "--allow-empty", "-m", "base"])?;
    git(root, &["branch", "main"])?;
    git(root, &["remote", "add", "mirror", "."])?;
    git(root, &["fetch", "mirror"])?;
    git(root, &["branch", "--set-upstream-to", "mirror/main"])?;
    let open = || App::open(Workspace::open(Repo::discover(root)?)?);
    let mut app = open()?;
    let primary = |app: &mut App, label: &str| -> Result<()> {
        let line = header(app, 80)?;
        let (before, _) = line
            .split_once(label)
            .with_context(|| format!("{label} missing in {line}"))?;
        click(app, before.chars().count() as u16, app.areas.tabs.y - 1)
    };
    primary(&mut app, "Fetch mirror")?;
    assert!(app.menu.as_ref().unwrap().label(0).contains("Fetch once"));
    drop(app);

    let base = git(root, &["rev-parse", "main"])?;
    git(root, &["commit", "--allow-empty", "-m", "local work"])?;
    let tip = git(root, &["rev-parse", "local"])?;
    let mut app = open()?;
    primary(&mut app, "Push mirror ↑1 ↓0")?;
    assert_eq!(
        app.confirm.as_ref().unwrap().args,
        ["push", "mirror", "refs/heads/local:refs/heads/main"]
    );
    app.action(Action::Cancel)?;
    assert!(header(&mut app, 40)?.contains("Push ↑1 ↓0"));
    click(&mut app, 38, 0)?;
    assert!(header(&mut app, 40)?.ends_with(" ▴ "));
    assert!(
        app.menu
            .as_ref()
            .unwrap()
            .label(0)
            .contains("Fetch once · mirror")
    );
    let menu = app.areas.menu;
    click(&mut app, menu.x + 4, menu.y)?;
    assert!(app.fetch_running());
    wait_for_fetch(&mut app)?;
    assert!(app.confirm.is_none() && matches!(app.navigation, Pending::None));
    assert_eq!(git(root, &["rev-parse", "mirror/local"])?, tip);
    assert_eq!(git(root, &["rev-parse", "main"])?, base);
    assert_eq!(git(root, &["rev-parse", "HEAD"])?, tip);
    drop(app);

    git(root, &["switch", "main"])?;
    git(root, &["branch", "--set-upstream-to", "mirror/local"])?;
    let mut app = open()?;
    primary(&mut app, "Pull mirror ↑0 ↓1")?;
    assert_eq!(
        app.confirm.as_ref().unwrap().args,
        ["fetch", "mirror", "refs/heads/local"]
    );
    assert!(matches!(app.navigation, Pending::Pull(_, None)));
    assert_eq!(git(root, &["rev-parse", "HEAD"])?, base);
    Ok(())
}

#[test]
fn automatic_fetch_requires_consent_and_preserves_a_failed_refresh() -> Result<()> {
    if !isolated_ui_test(
        "ui::fetch::tests::automatic_fetch_requires_consent_and_preserves_a_failed_refresh",
    )? {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("client");
    let server = tmp.path().join("origin.git");
    git(
        tmp.path(),
        &["init", "--bare", "--template=", "-b", "main", "origin.git"],
    )?;
    git(tmp.path(), &["init", "--template=", "-b", "main", "client"])?;
    git(&root, &["config", "user.email", "fetch@test.invalid"])?;
    git(&root, &["config", "user.name", "Fetch"])?;
    git(&root, &["commit", "--allow-empty", "-m", "base"])?;
    git(
        &root,
        &["remote", "add", "origin", server.to_str().unwrap()],
    )?;
    git(&root, &["push", "-u", "origin", "main"])?;
    git(&root, &["branch", "-m", "local"])?;
    git(&server, &["branch", "topic"])?;
    let head = git(&root, &["rev-parse", "HEAD"])?;
    let open = || App::open(Workspace::open(Repo::discover(&root)?)?);
    let mut app = open()?;
    app.poll_fetch()?;
    assert!(!app.fetch_running());
    app.command("fetch")?;
    app.choose_menu(0)?;
    assert!(app.fetch_running() && app.busy.as_ref().is_none_or(|task| !task.write));
    wait_for_fetch(&mut app)?;
    assert_eq!(git(&root, &["rev-parse", "origin/topic"])?, head);
    assert!(!app.profile.fetch["origin"].automatic);
    assert_eq!(app.fetch_age("origin"), "now");
    app.fetch_menu()?;
    app.choose_menu(1)?;
    assert!(
        app.confirm
            .as_ref()
            .unwrap()
            .message
            .contains("every 5 minutes")
    );
    app.action(Action::Cancel)?;
    assert!(!app.profile.fetch["origin"].automatic);
    app.fetch_menu()?;
    app.choose_menu(1)?;
    app.confirm.take().unwrap();
    let Pending::EnableFetch(source) = std::mem::take(&mut app.navigation) else {
        bail!("Expected consent review");
    };
    app.approve_fetch(source)?;
    wait_for_fetch(&mut app)?;
    assert!(app.profile.fetch["origin"].automatic);
    assert!(app.fetch.due["origin"] > Instant::now() + Duration::from_secs(240));
    header(&mut app, 120)?;
    click(&mut app, 118, 1)?;
    assert!(!app.fetch_running());
    let menu = app.menu.as_ref().unwrap();
    assert!(menu.label(1).contains("Disable automatic Fetch"));
    assert!(menu.label(3).contains("Sync options"));
    app.choose_menu(3)?;
    assert!(!app.menu.as_ref().unwrap().dropdown);
    drop(app);

    git(&server, &["branch", "on-open"])?;
    let mut app = open()?;
    app.poll_fetch()?;
    assert!(app.fetch_running());
    wait_for_fetch(&mut app)?;
    assert_eq!(git(&root, &["rev-parse", "origin/on-open"])?, head);
    assert_eq!(git(&root, &["branch", "--show-current"])?, "local");
    let last = app.profile.fetch["origin"].last_success.unwrap();
    std::fs::rename(&server, tmp.path().join("offline.git"))?;
    app.fetch.due.insert("origin".into(), Instant::now());
    app.poll_fetch()?;
    wait_for_fetch(&mut app)?;
    assert!(app.fetch_failed("origin"));
    assert_eq!(app.profile.fetch["origin"].last_success, Some(last));
    assert!(header(&mut app, 120)?.contains("Retry Fetch"));
    app.fetch_menu()?;
    assert!(app.menu.as_ref().unwrap().label(2).contains("Manual Fetch"));
    app.menu = None;
    git(&root, &["remote", "set-url", "origin", "new-address"])?;
    app.fetch.due.insert("origin".into(), Instant::now());
    app.poll_fetch()?;
    wait_for_fetch(&mut app)?;
    assert!(!app.profile.fetch.contains_key("origin"));
    assert!(app.notice.contains("review access"), "{}", app.notice);
    assert_eq!(git(&root, &["rev-parse", "HEAD"])?, head);
    app.fetch_menu()?;
    assert!(app.menu.as_ref().unwrap().label(1).contains("Enable"));
    Ok(())
}
