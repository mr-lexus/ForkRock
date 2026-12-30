//! A track spans terminal rows. Its position counts visible items, which
//! may take two rows for commits or combine two source lines in split diffs.
use super::*;

pub(super) fn viewport(top: usize, cursor: usize, total: usize, height: usize) -> usize {
    let cursor = cursor.min(total.saturating_sub(1));
    top.min(cursor)
        .max((cursor + 1).saturating_sub(height))
        .min(total.saturating_sub(height))
}

/// Mouse scrolling can move the selection off screen. Navigation reveals it again.
#[derive(Clone, Default)]
pub(in crate::ui) struct ListScroll {
    pub top: usize,
    manual: bool,
}

impl ListScroll {
    fn scroll_to(&mut self, top: usize) {
        self.top = top;
        self.manual = true;
    }

    pub(in crate::ui) fn follow_selection(&mut self) {
        self.manual = false;
    }

    pub(super) fn position(&mut self, selected: usize, total: usize, height: usize) -> usize {
        self.top = if self.manual {
            self.top.min(total.saturating_sub(height))
        } else {
            viewport(self.top, selected, total, height)
        };
        self.top
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum ScrollPane {
    List,
    Files,
    Detail,
    Menu,
    Choices,
    PickBranches,
    PickPreview,
    Conflicts,
    ConflictPreview,
    Review,
    Confirmation,
    Topics,
}

#[derive(Clone, Copy)]
pub(super) struct Scrollbar {
    pub(super) pane: ScrollPane,
    area: Rect,
    track: Rect,
    thumb: Rect,
    top: usize,
    max: usize,
    visible: usize,
}

impl Scrollbar {
    fn drag(&self, y: u16, grab: u16) -> usize {
        let travel = self.track.height - self.thumb.height;
        if travel == 0 {
            // A one-row pane can still scroll with the wheel.
            return self.top;
        }
        let offset = y.saturating_sub(self.track.y + grab).min(travel);
        (usize::from(offset) * self.max + usize::from(travel) / 2) / usize::from(travel)
    }
}

impl Areas {
    fn list_capacity(&self) -> usize {
        usize::from(self.list.height / self.commit_height.max(1))
    }

    pub(super) fn scrollbar(
        &mut self,
        frame: &mut Frame,
        p: &Palette,
        pane: ScrollPane,
        area: Rect,
        top: usize,
        total: usize,
    ) {
        let h = usize::from(area.height);
        let visible = if pane == ScrollPane::List {
            self.list_capacity()
        } else {
            h
        };
        if h == 0 || total <= visible {
            return;
        }
        let max = total - visible;
        let len = ((h * visible + total / 2) / total).clamp(1, (h - 1).max(1));
        let offset = (top * (h - len) + max / 2) / max;
        // The adjacent pane's left border remains available for resizing.
        let track = Rect::new(area.right(), area.y, 1, area.height);
        let thumb = Rect::new(track.x, track.y + offset as u16, 1, len as u16);
        for y in track.y..track.bottom() {
            let active = (thumb.y..thumb.bottom()).contains(&y);
            let fg = if active { p.accent } else { p.select };
            frame.render_widget(
                Paragraph::new("▐").style(style(fg).bg(p.bg)),
                Rect::new(track.x, y, 1, 1),
            );
        }
        self.scrollbars.push(Scrollbar {
            pane,
            area,
            track,
            thumb,
            top,
            max,
            visible,
        });
    }
}

impl App {
    pub(super) fn draw_list_scrollbar(&mut self, frame: &mut Frame, p: &Palette) {
        let count = self.rows.len();
        if count == 0 {
            // A restored branch list may still be loading.
            return;
        }
        let top =
            self.place
                .list_scroll
                .position(self.place.item, count, self.areas.list_capacity());
        self.areas.top = top;
        self.areas
            .scrollbar(frame, p, ScrollPane::List, self.areas.list, top, count);
    }

    fn scroll_to(&mut self, bar: Scrollbar, top: usize) {
        match bar.pane {
            ScrollPane::List | ScrollPane::Topics => self.place.list_scroll.scroll_to(top),
            ScrollPane::Files => self.place.history.files_scroll.scroll_to(top),
            ScrollPane::Detail => {
                let last = top + bar.visible - 1;
                if self.areas.text_view {
                    self.preview.view.scroll(&mut self.place, top, last);
                } else {
                    self.place.top = top;
                    if self.place.tab != Tab::Branches && self.place.help.is_none() {
                        self.place.cursor = self.place.cursor.clamp(top, last);
                    }
                }
            }
            ScrollPane::Menu => {
                if let Some(menu) = &mut self.menu {
                    menu.scroll.scroll_to(top);
                }
            }
            ScrollPane::Choices => {
                if let Some(editor) = &mut self.editor {
                    editor.choice_scroll.scroll_to(top);
                }
            }
            ScrollPane::PickBranches => {
                if let Some(picker) = &mut self.picker {
                    picker.list_scroll.scroll_to(top);
                }
            }
            ScrollPane::PickPreview => {
                if let Some(picker) = &mut self.picker {
                    picker.scroll = top;
                }
            }
            ScrollPane::Conflicts => {
                if let Some(s) = &mut self.resolver {
                    s.list_scroll.scroll_to(top);
                }
            }
            ScrollPane::ConflictPreview => {
                if let Some(s) = &mut self.resolver {
                    s.scroll = top;
                }
            }
            ScrollPane::Review => self.composer.scroll = top,
            ScrollPane::Confirmation => {
                if let Some(prompt) = &mut self.confirm {
                    prompt.scroll = top;
                }
            }
        }
    }

    pub(in crate::ui) fn scroll_drag(&mut self, pane: ScrollPane, y: u16, grab: u16) {
        if let Some(&bar) = self.areas.scrollbars.iter().find(|bar| bar.pane == pane) {
            self.scroll_to(bar, bar.drag(y, grab));
        } else {
            self.drag = None;
        }
    }

    pub(in crate::ui) fn scroll_mouse(&mut self, m: event::MouseEvent, pos: Position) -> bool {
        use MouseEventKind::*;
        let wheel = matches!(m.kind, ScrollUp | ScrollDown);
        if !wheel && m.kind != Down(MouseButton::Left) {
            return false;
        }
        let Some(&bar) = self
            .areas
            .scrollbars
            .iter()
            .find(|bar| bar.track.contains(pos) || (wheel && bar.area.contains(pos)))
        else {
            return false;
        };
        self.end_brush();
        self.last_click = None;
        if wheel {
            let step = match bar.pane {
                ScrollPane::Menu
                | ScrollPane::Choices
                | ScrollPane::PickBranches
                | ScrollPane::Conflicts
                | ScrollPane::Topics => 1,
                _ => 3.min(bar.visible as isize),
            };
            let delta = if m.kind == ScrollUp { -step } else { step };
            let top = bar.top.saturating_add_signed(delta).min(bar.max);
            self.scroll_to(bar, top);
        } else {
            let grab = if bar.thumb.contains(pos) {
                pos.y - bar.thumb.y
            } else {
                let center = bar.thumb.height / 2;
                self.scroll_to(bar, bar.drag(pos.y, center));
                center
            };
            self.drag = Some(PaneDrag::Scroll(bar.pane, grab));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{isolated_ui_test, screen};

    #[test]
    fn list_scroll_keeps_focus_and_respects_dividers_and_overlays() -> Result<()> {
        if !isolated_ui_test(
            "ui::draw::scroll::tests::list_scroll_keeps_focus_and_respects_dividers_and_overlays",
        )? {
            return Ok(());
        }
        use MouseButton::Left;
        use MouseEventKind::{Down, ScrollDown, Up};

        let tmp = tempfile::tempdir()?;
        forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "local"])?;
        for i in 0..40 {
            std::fs::write(tmp.path().join(format!("file-{i:02}")), "content")?;
        }
        let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
        let mouse = |kind, column, row| event::MouseEvent {
            column,
            row,
            kind,
            modifiers: KeyModifiers::NONE,
        };
        app.place.focus = true;
        let view = screen(&mut app, 120, 22)?;
        let list = app.areas.list;
        assert!(view.contains('▐'));
        app.mouse(mouse(ScrollDown, list.x, list.y))?;
        screen(&mut app, 120, 22)?;
        assert_eq!((app.areas.top, app.place.item), (3, 0));
        assert!(app.place.focus);

        // Only the list's border scrolls. Its neighbour still resizes the panes.
        let divider = app.areas.divider.unwrap();
        assert_eq!(list.right() + 1, divider);
        app.mouse(mouse(Down(Left), divider, list.y))?;
        assert!(matches!(app.drag, Some(PaneDrag::Main(_))));
        app.interrupt_gesture();
        let bottom = list.bottom() - 1;
        app.mouse(mouse(Down(Left), list.right(), bottom))?;
        app.mouse(mouse(Up(Left), list.right(), bottom))?;
        assert!(screen(&mut app, 120, 22)?.contains("file-39"));
        assert_eq!(app.areas.top, 40 - usize::from(list.height));
        assert_eq!(app.place.item, 0);
        assert!(app.place.focus && app.drag.is_none());
        app.mouse(mouse(Down(Left), list.x + 6, bottom))?;
        assert_eq!(app.place.item, 39);

        app.menu(
            "Branches",
            (0..60)
                .map(|i| (format!("branch-{i}"), Action::Back))
                .collect(),
        );
        screen(&mut app, 120, 22)?;
        let menu = app.areas.menu;
        app.mouse(mouse(Down(Left), menu.right(), menu.bottom() - 1))?;
        app.mouse(mouse(Up(Left), menu.right(), menu.bottom() - 1))?;
        assert!(screen(&mut app, 120, 22)?.contains("branch-59"));
        assert_eq!(app.areas.menu_first, 60 - usize::from(menu.height));
        assert_eq!(app.menu.as_ref().unwrap().selected, 0);
        app.mouse(mouse(MouseEventKind::ScrollUp, menu.x, menu.y))?;
        screen(&mut app, 120, 22)?;
        assert_eq!(app.areas.menu_first, 59 - usize::from(menu.height));
        assert_eq!(app.menu.as_ref().unwrap().selected, 0);
        assert_eq!(app.place.item, 39);
        let popup = app.menu.as_mut().unwrap();
        popup.query = "branch-59".into();
        popup.filter();
        screen(&mut app, 120, 22)?;
        assert!(app.areas.scrollbars.is_empty());
        assert_eq!(app.areas.menu_first, 0);
        app.close_menu();
        screen(&mut app, 120, 22)?;
        app.mouse(mouse(MouseEventKind::ScrollUp, list.x, list.y))?;
        screen(&mut app, 120, 22)?;
        assert_eq!(app.place.item, 39);
        app.step(-1);
        screen(&mut app, 120, 22)?;
        assert_eq!(app.place.item, 38);
        assert_eq!(app.areas.top + usize::from(list.height), 39);
        Ok(())
    }

    #[test]
    fn branch_list_preserves_scroll_while_loading_and_clamps_after_resize() -> Result<()> {
        if !isolated_ui_test(
            "ui::draw::scroll::tests::branch_list_preserves_scroll_while_loading_and_clamps_after_resize",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "local"])?;
        let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
        app.place.tab = Tab::Branches;
        let branches = (0..40)
            .map(|i| {
                Arc::new(crate::ui::branches::Branch {
                    reference: format!("refs/heads/topic-{i:02}"),
                    oid: "a".repeat(40),
                    date: String::new(),
                    subject: String::new(),
                    upstream: String::new(),
                    tracking: String::new(),
                })
            })
            .collect::<Vec<_>>();
        app.install_branches(branches.clone());
        screen(&mut app, 80, 18)?;
        let area = app.areas.list;
        app.mouse(event::MouseEvent {
            column: area.right(),
            row: area.y,
            kind: MouseEventKind::ScrollDown,
            modifiers: KeyModifiers::NONE,
        })?;
        let view = screen(&mut app, 80, 18)?;
        assert!(view.contains("topic-03") && !view.contains("topic-00"));
        assert_eq!((app.areas.top, app.place.item), (3, 0));
        app.rows.clear();
        screen(&mut app, 80, 18)?;
        assert!(app.areas.scrollbars.is_empty());
        app.install_branches(branches);
        screen(&mut app, 80, 18)?;
        assert_eq!(app.areas.top, 3);
        screen(&mut app, 80, 60)?;
        assert_eq!(app.areas.top, 0);
        assert!(app.areas.scrollbars.is_empty());
        app.mouse(event::MouseEvent {
            column: area.x,
            row: area.y,
            kind: MouseEventKind::ScrollDown,
            modifiers: KeyModifiers::NONE,
        })?;
        assert_eq!(app.place.item, 0);

        let short = screen(&mut app, 100, 10)?;
        assert!(!short.contains("Delete merged branch"));
        let detail = app.areas.detail;
        app.mouse(event::MouseEvent {
            column: detail.x,
            row: detail.y,
            kind: MouseEventKind::ScrollDown,
            modifiers: KeyModifiers::NONE,
        })?;
        app.mouse(event::MouseEvent {
            column: detail.x,
            row: detail.y,
            kind: MouseEventKind::ScrollDown,
            modifiers: KeyModifiers::NONE,
        })?;
        assert!(screen(&mut app, 100, 10)?.contains("Delete merged branch"));
        assert_eq!(app.place.item, 0);
        assert!(!app.place.focus);

        let list = app.areas.list;
        app.mouse(event::MouseEvent {
            column: list.x,
            row: list.y,
            kind: MouseEventKind::ScrollDown,
            modifiers: KeyModifiers::NONE,
        })?;
        screen(&mut app, 100, 10)?;
        assert_eq!((app.areas.top, app.place.item), (3, 0));
        app.mouse(event::MouseEvent {
            column: list.x,
            row: list.y + 1,
            kind: MouseEventKind::Down(MouseButton::Left),
            modifiers: KeyModifiers::NONE,
        })?;
        assert_eq!(app.place.item, 4);
        assert!(screen(&mut app, 100, 10)?.contains("refs/heads/topic-04"));
        Ok(())
    }

    #[test]
    fn file_scrollbar_handles_drag_resize_and_short_previews() -> Result<()> {
        if !isolated_ui_test(
            "ui::draw::scroll::tests::file_scrollbar_handles_drag_resize_and_short_previews",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "local"])?;
        let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
        let text = (1..=100).map(|i| format!("line {i}\n")).collect::<String>();
        app.page("Help", &text);
        screen(&mut app, 80, 20)?;
        assert_eq!(app.areas.scrollbars.len(), 1);
        app.preview.source = syntax::Source::File("test.txt".into(), 0);
        let initial = screen(&mut app, 80, 20)?;
        assert!(initial.contains("    1 line 1"));
        let bar = &app.areas.scrollbars[0];
        let x = bar.track.x;
        assert_eq!(x, app.areas.detail.right());
        let mouse = |kind, row| event::MouseEvent {
            column: x,
            row,
            kind,
            modifiers: KeyModifiers::NONE,
        };
        use MouseButton::Left;
        use MouseEventKind::{Down, Drag, Up};
        app.mouse(mouse(Down(Left), bar.thumb.y))?;
        app.mouse(mouse(Drag(Left), 19))?;
        app.mouse(mouse(Up(Left), 19))?;
        assert!(screen(&mut app, 80, 20)?.contains("100 line 100"));
        assert_eq!(app.place.top, 100 - usize::from(app.areas.detail.height));
        assert!(app.place.anchor.is_none() && app.drag.is_none());
        let bar = &app.areas.scrollbars[0];
        assert_eq!(bar.track.bottom(), bar.thumb.bottom());
        screen(&mut app, 80, 120)?;
        assert!(app.areas.scrollbars.is_empty());
        assert_eq!(app.place.top, 0);
        Ok(())
    }
}
