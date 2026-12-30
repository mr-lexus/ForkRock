use super::*;

impl App {
    pub(super) fn open_discard_all(&mut self) {
        self.discard_options(false);
    }

    pub(super) fn discard_options(&mut self, include: bool) {
        let changes = &self.ws.status.changes;
        let untracked = changes.iter().filter(|c| c.xy == "??").count();
        let mark = if include { "x" } else { " " };
        let mut items = vec![(
            format!("[{mark}] Untracked files ({untracked})  Space"),
            Action::ToggleUntracked(!include),
        )];
        let plan = self
            .ws
            .validate()
            .and_then(|_| ops::prepare_discard_all(&self.ws.repo.root, include));
        match plan {
            Ok(plan) => {
                items.push((
                    format!("Review discard ({})…", plan.files.len()),
                    Action::Run(plan.args),
                ));
                items.push(("Cancel".into(), Action::Cancel));
                items.extend(plan.files.into_iter().map(|name| {
                    (
                        format!("  · {name}"),
                        Action::Unavailable("Included in discard"),
                    )
                }));
            }
            Err(reason) => {
                items.push((
                    clean(&reason.to_string()),
                    Action::Unavailable("Review file selection"),
                ));
                items.push(("Cancel".into(), Action::Cancel));
            }
        }
        self.menu("Discard all changes", items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{isolated_ui_test, screen};

    #[test]
    fn discard_all_review_and_checkbox_are_local_to_each_open() -> Result<()> {
        if !isolated_ui_test(
            "ui::discard_all::tests::discard_all_review_and_checkbox_are_local_to_each_open",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let git = |args: &[&str]| forkrock::repository::output(root, args);
        git(&["init", "--template=", "-b", "main"])?;
        std::fs::write(root.join("tracked"), "new\n")?;
        git(&["add", "tracked"])?;
        std::fs::write(root.join("extra"), "untracked\n")?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.open_discard_all();
        let narrow = screen(&mut app, 40, 10)?;
        assert!(narrow.contains("[ ] Untracked files (1)"));
        assert!(narrow.contains("Remove added  \"tracked\""));
        assert!(!narrow.contains("Remove untracked"));
        app.menu_key(KeyCode::Char(' ').into())?;
        let full = screen(&mut app, 132, 35)?;
        assert!(full.contains("[x] Untracked files (1)"));
        assert!(full.contains("Remove untracked  \"extra\""));
        app.menu_key(KeyCode::Esc.into())?;
        assert!(app.menu.is_none() && app.confirm.is_none());

        app.open_discard_all();
        assert!(screen(&mut app, 80, 24)?.contains("[ ] Untracked files"));
        let rect = app.areas.menu;
        app.menu_mouse(event::MouseEvent {
            kind: event::MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        })?;
        assert!(screen(&mut app, 80, 24)?.contains("[x] Untracked files"));
        app.menu_key(KeyCode::Down.into())?;
        app.menu_key(KeyCode::Enter.into())?;
        assert!(screen(&mut app, 40, 10)?.contains("[x] Untracked files"));
        let prompt = app
            .confirm
            .as_ref()
            .context("Review confirmation missing")?;
        assert_eq!(prompt.args[0], "discard-all");
        assert!(prompt.message.contains("Remove untracked  \"extra\""));
        assert!(!prompt.accepts(KeyCode::Enter.into()));
        app.action(Action::Cancel)?;
        assert_eq!(std::fs::read(root.join("extra"))?, b"untracked\n");
        assert_eq!(std::fs::read(root.join("tracked"))?, b"new\n");

        app.open_discard_all();
        assert!(screen(&mut app, 80, 24)?.contains("[ ] Untracked files"));
        std::fs::write(root.join("tracked"), "newer\n")?;
        assert!(app.choose_menu(1).is_err());
        assert!(app.confirm.is_none());
        Ok(())
    }
}
