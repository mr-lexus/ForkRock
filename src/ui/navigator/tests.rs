use super::*;
use crossterm::event::{KeyEvent, MouseEvent};
use ratatui::{Terminal, backend::TestBackend};
use std::fs;

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn click(column: u16, row: u16) -> Event {
    Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn load(picker: &mut Picker) {
    let start = Instant::now();
    while picker.scan.is_some() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "directory worker timed out"
        );
        picker.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn draw(picker: &mut Picker, width: u16, height: u16) -> Result<String> {
    let mut term = Terminal::new(TestBackend::new(width, height))?;
    let palette = Palette::new(Default::default());
    term.draw(|f| picker.draw(f, &palette, false))?;
    Ok(term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect())
}

#[test]
fn filters_and_completes_only_the_final_component() -> Result<()> {
    let root = tempfile::tempdir()?;
    let parent = root.path().join("two words");
    let child = parent.join("Проект β");
    fs::create_dir_all(&child)?;
    fs::create_dir_all(parent.join("Example"))?;
    let mut picker = Picker::new(root.path());
    picker.event(Event::Paste("two words/пркт".into()));
    load(&mut picker);
    assert_eq!(picker.current().unwrap().path, child);
    picker.event(key(KeyCode::Tab));
    assert_eq!(picker.edit.text, "two words/Проект β");
    picker.event(key(KeyCode::Enter));
    assert_eq!(picker.dir, child);
    picker.event(key(KeyCode::Left));
    assert_eq!(picker.dir, parent);
    picker.event(Event::Paste(child.to_string_lossy().into_owned()));
    load(&mut picker);
    assert_eq!(picker.current().unwrap().path, child);
    picker.event(Event::Paste("\nmalformed paste".into()));
    assert_eq!(Path::new(&picker.edit.text), child);
    assert!(picker.checking.is_none());
    Ok(())
}

#[test]
fn recursive_scan_is_scoped_and_cancel_drops_old_results() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join("one/repo/.git/hidden/.git"))?;
    fs::create_dir_all(root.path().join("two/worktree"))?;
    fs::write(root.path().join("two/worktree/.git"), "gitdir: ../metadata")?;
    fs::create_dir_all(root.path().join("three/bare.git/objects"))?;
    fs::create_dir_all(root.path().join("three/bare.git/objects/fake/.git"))?;
    fs::create_dir_all(root.path().join("three/bare.git/refs"))?;
    fs::write(
        root.path().join("three/bare.git/HEAD"),
        "ref: refs/heads/main",
    )?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.path(), root.path().join("one/loop"))?;

    let mut picker = Picker::new(root.path());
    picker.event(key(KeyCode::F(6)));
    load(&mut picker);
    assert_eq!(picker.visible.len(), 3);
    assert!(picker.folders.iter().all(|folder| folder.git));
    picker.event(Event::Paste("wrk".into()));
    assert_eq!(
        picker.current().unwrap().path,
        root.path().join("two/worktree")
    );
    assert!(!picker.event(key(KeyCode::Esc)));
    picker.event(key(KeyCode::F(6)));
    assert!(!picker.event(key(KeyCode::Esc)));
    load(&mut picker);
    assert!(!picker.recursive);
    assert!(picker.visible.is_empty());
    assert!(picker.folders.iter().all(|folder| !folder.git));
    assert!(picker.event(key(KeyCode::Esc)));
    Ok(())
}

#[test]
fn clicking_row_opens_repository_and_arrow_enters_it() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("repo");
    fs::create_dir(&root)?;
    forkrock::repository::output(&root, &["init", "--template=", "-b", "main"])?;
    let mut picker = Picker::new(tmp.path());
    load(&mut picker);
    for (width, height) in [(25, 6), (36, 9), (40, 10), (80, 24), (140, 32)] {
        let text = draw(&mut picker, width, height)?;
        if width >= 36 {
            assert!(text.contains("F6 Find Git"));
            assert!(text.contains("Enter Open"));
            assert_eq!(text.contains("Preview"), width >= 78);
            assert!(
                picker
                    .areas
                    .buttons
                    .iter()
                    .all(|(rect, _)| rect.right() <= width)
            );
        }
    }
    let area = picker.areas.list;
    picker.event(click(area.right() - 2, area.y));
    assert_eq!(picker.dir, root);
    assert!(picker.checking.is_none());
    load(&mut picker);
    draw(&mut picker, 80, 24)?;
    let area = picker.areas.list;
    picker.event(click(area.x, area.y));
    let checked = picker
        .checking
        .as_ref()
        .unwrap()
        .rx
        .recv_timeout(Duration::from_secs(10))??;
    assert_eq!(checked, Repo::discover(&root)?);
    Ok(())
}

#[test]
fn inaccessible_path_does_not_select_another_project() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut picker = Picker::new(tmp.path());
    picker.event(Event::Paste("missing/dir/".into()));
    load(&mut picker);
    assert!(!picker.message.is_empty());
    assert!(picker.current().is_none());
    assert!(!picker.event(key(KeyCode::Enter)));
    assert!(picker.checking.is_none());
    Ok(())
}

#[test]
fn enter_after_paste_waits_for_the_right_directory() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let target = tmp.path().join("two/child");
    fs::create_dir_all(&target)?;
    let mut picker = Picker::new(tmp.path());
    picker.event(Event::Paste("two/child".into()));
    picker.event(key(KeyCode::Enter));
    load(&mut picker);
    assert_eq!(picker.dir, target);
    picker.event(Event::Paste("../../two/child".into()));
    picker.event(key(KeyCode::Enter));
    picker.event(key(KeyCode::Char('x')));
    load(&mut picker);
    assert_eq!(picker.dir, tmp.path().join("two"));
    assert!(picker.current().is_none());
    Ok(())
}
