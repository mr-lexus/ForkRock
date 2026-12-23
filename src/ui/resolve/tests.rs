use super::*;
use ratatui::{Terminal, backend::TestBackend};
use std::path::Path;

fn git(root: &Path, args: &[&str]) -> Result<String> {
    Ok(
        String::from_utf8(forkrock::repository::output(root, args)?)?
            .trim()
            .to_owned(),
    )
}
fn make_conflict(root: &Path, op: &str) -> Result<App> {
    let commit = |line: &str| -> Result<()> {
        std::fs::write(root.join("test"), format!("{line}\n"))?;
        git(root, &["add", "test"])?;
        git(root, &["commit", "-qm", line])?;
        Ok(())
    };
    git(root, &["init", "--template=", "-b", "main"])?;
    git(root, &["config", "user.name", "Test"])?;
    git(root, &["config", "user.email", "resolve@test.invalid"])?;
    git(root, &["config", "core.autocrlf", "false"])?;
    commit("start")?;
    git(root, &["checkout", "-qb", "side"])?;
    commit("right-content")?;
    git(root, &["checkout", "-q", "main"])?;
    commit("left-content")?;
    assert!(git(root, &[op, "side"]).is_err());
    App::open(Workspace::open(Repo::discover(root)?)?)
}
fn draw(app: &mut App, w: u16, h: u16) -> Result<String> {
    let mut term = Terminal::new(TestBackend::new(w, h))?;
    term.draw(|frame| app.draw(frame))?;
    Ok(term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect())
}
fn apply(app: &mut App) -> Result<()> {
    let confirmation = app.confirm.take().unwrap();
    let report = app
        .resolver
        .as_ref()
        .unwrap()
        .execute(&app.ws.repo, &confirmation);
    app.after_resolution(&confirmation.args[0], report)
}

#[test]
fn rebase_labels_and_index_guard() -> Result<()> {
    if !crate::ui::tests::isolated_ui_test("ui::resolve::tests::rebase_labels_and_index_guard")? {
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut app = make_conflict(root, "rebase")?;
    for (w, h) in [(40, 10), (80, 24), (120, 35)] {
        let view = draw(&mut app, w, h)?;
        assert!(
            view.contains("Resolve")
                && view.contains("New base")
                && view.contains("Replayed commit")
        );
        assert!(view.contains("right-content") && view.contains("left-content"));
    }
    app.resolution_key(KeyCode::Char('e'))?;
    assert_eq!(
        app.confirm.take().unwrap().args,
        ["project", "edit", "test"]
    );
    app.resolution_key(KeyCode::Char('g'))?;
    assert_eq!(app.confirm.take().unwrap().args, ["mergetool", "test"]);
    app.resolution_key(KeyCode::Char('S'))?;
    assert_eq!(app.confirm.take().unwrap().args, ["skip", "rebase"]);
    app.resolution_key(KeyCode::Char('A'))?;
    assert_eq!(app.confirm.as_ref().unwrap().args, ["abort", "rebase"]);
    // Same-size edits made by a second editor invalidate even an abort review.
    let path = root.join("test");
    let mut changed = std::fs::read(&path)?;
    changed[0] = b'!';
    std::fs::write(&path, &changed)?;
    assert!(apply(&mut app).is_err());
    assert_eq!(std::fs::read(&path)?, changed);
    assert_eq!(app.ws.repo.operation(), Some("rebase"));
    app.resolution_key(KeyCode::Char('t'))?;
    assert_eq!(
        app.resolver
            .as_ref()
            .unwrap()
            .file
            .as_ref()
            .unwrap()
            .preview(),
        "left-content\n"
    );
    app.resolution_key(KeyCode::Enter)?;
    apply(&mut app)?;
    assert!(app.resolution_key(KeyCode::Char('c')).is_err());
    app.resolution_key(KeyCode::Char('i'))?;
    app.resolution_key(KeyCode::Char('c'))?;
    std::fs::write(root.join("foreign"), "valuable")?;
    git(root, &["add", "foreign"])?;
    assert!(apply(&mut app).is_err());
    assert_eq!(git(root, &["show", ":foreign"])?, "valuable");
    assert_eq!(app.ws.repo.operation(), Some("rebase"));
    Ok(())
}

#[test]
fn sequencer_skip_and_abort_require_confirmation() -> Result<()> {
    if !crate::ui::tests::isolated_ui_test(
        "ui::resolve::tests::sequencer_skip_and_abort_require_confirmation",
    )? {
        return Ok(());
    }
    for (op, key, cmd) in [("cherry-pick", 'S', "skip"), ("revert", 'A', "abort")] {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut app = make_conflict(root, op)?;
        assert_eq!(app.resolver.as_ref().unwrap().op, Some(op));
        let before = git(root, &["rev-parse", "HEAD"])?;
        let conflicts = git(root, &["ls-files", "-u"])?;
        app.resolution_key(KeyCode::Esc)?;
        assert!(app.resolver.is_none());
        app.sync_menu()?;
        app.resolution_key(KeyCode::Char(key))?;
        assert_eq!(app.confirm.as_ref().unwrap().args, [cmd, op]);
        assert_eq!(git(root, &["ls-files", "-u"])?, conflicts);
        apply(&mut app)?;
        assert!(app.resolver.is_none());
        assert_eq!(git(root, &["ls-files", "-u"])?, "");
        assert_eq!(git(root, &["rev-parse", "HEAD"])?, before);
        assert_eq!(
            std::fs::read_to_string(root.join("test"))?,
            "left-content\n"
        );
    }
    Ok(())
}
