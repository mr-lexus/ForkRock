//! The navigation stack keeps the selection and panel, never large file lists.
//! Loading a new selection supersedes the old cancellable preview task.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    Commits,
    Files,
    Patch,
}

#[derive(Default, Clone)]
pub(super) struct Browser {
    pub pair: Option<(String, String, String)>,
    pub anchor: Option<String>,
    pub parent: usize,
    pub filter: String,
    pub file: usize,
    pub selected_file: Option<String>,
    pub files_focused: bool,
}

#[derive(Default)]
pub(super) struct Listing {
    pub view: history::CommitView,
    pub visible: Vec<usize>,
    pub additions: u64,
    pub deletions: u64,
    pub binary: usize,
}

impl Listing {
    fn new(view: history::CommitView) -> Self {
        let mut result = Self::default();
        for file in &view.files {
            if let Some((add, del)) = file.lines {
                result.additions += add;
                result.deletions += del;
            } else {
                result.binary += 1;
            }
        }
        result.view = view;
        result
    }
    fn filter(&mut self, filter: &str) {
        let needle = filter.to_lowercase();
        self.visible = self
            .view
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| {
                needle.is_empty()
                    || file.path.to_lowercase().contains(&needle)
                    || file.old_path.to_lowercase().contains(&needle)
            })
            .map(|(i, _)| i)
            .collect();
    }
}

impl App {
    pub(super) fn history_panel(&self) -> Panel {
        if self.place.focus {
            Panel::Patch
        } else if self.place.history.files_focused {
            Panel::Files
        } else {
            Panel::Commits
        }
    }

    pub(super) fn focus_history(&mut self, panel: Panel) {
        self.place.focus = panel == Panel::Patch;
        self.place.history.files_focused = panel == Panel::Files;
        self.place.anchor = None;
    }

    pub(super) fn history_back(&mut self) -> bool {
        if self.place.tab != Tab::History {
            return false;
        }
        match self.history_panel() {
            Panel::Patch if self.history_has_files() => self.focus_history(Panel::Files),
            Panel::Files if self.place.history.pair.is_some() => return false,
            Panel::Patch | Panel::Files => self.focus_history(Panel::Commits),
            Panel::Commits => return false,
        }
        true
    }

    pub(super) fn history_has_files(&self) -> bool {
        self.place.history.pair.is_some() || self.current_oid().is_some()
    }

    pub(super) fn cycle_history(&mut self, reverse: bool) {
        let panels = if self.place.history.pair.is_some() {
            &[Panel::Files, Panel::Patch][..]
        } else if self.history_has_files() {
            &[Panel::Commits, Panel::Files, Panel::Patch][..]
        } else {
            &[Panel::Commits, Panel::Patch][..]
        };
        let idx = panels
            .iter()
            .position(|p| *p == self.history_panel())
            .unwrap_or_default();
        self.focus_history(
            panels[(idx + if reverse { panels.len() - 1 } else { 1 }) % panels.len()],
        );
    }

    pub(super) fn show_range_files(&mut self, from: String, to: String, title: String) {
        self.record();
        self.place = Place {
            tab: Tab::History,
            split: self.place.split,
            history: Browser {
                pair: Some((from, to, title)),
                files_focused: true,
                ..Default::default()
            },
            ..Default::default()
        };
        self.populate();
    }

    pub(super) fn history_span(&self) -> std::ops::RangeInclusive<usize> {
        let end = self.place.item;
        let start = self
            .place
            .history
            .anchor
            .as_ref()
            .and_then(|oid| {
                self.rows
                    .iter()
                    .position(|r| matches!(&r.target, Target::Commit(e) if &e.oid == oid))
            })
            .unwrap_or(end);
        start.min(end)..=start.max(end)
    }

    pub(super) fn load_listing(&mut self) {
        let root = self.ws.repo.root.clone();
        let selection = self
            .history_span()
            .filter_map(|i| match &self.rows.get(i)?.target {
                Target::Commit(e) => Some(e.oid.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let pair = self.place.history.pair.clone();
        let parent = self.place.history.parent;
        self.preview = Preview::from("Patch", "");
        self.job(false, move |cancel| {
            let view = if let Some((from, to, title)) = pair {
                history::CommitView {
                    message: title,
                    files: history::range_files(&root, &from, &to, cancel)?,
                    ..Default::default()
                }
            } else {
                history::browse_commits(&root, &selection, parent, cancel)?
            };
            Ok(Response::CommitFiles(Listing::new(view)))
        });
    }

    pub(super) fn show_commit_files(&mut self, mut listing: Listing) {
        listing.filter(&self.place.history.filter);
        let preferred = self.place.history.selected_file.clone().or_else(|| {
            if let Some(Target::Commit(e)) = self.target() {
                e.path
            } else {
                None
            }
        });
        if let Some(path) = preferred
            && let Some(i) = listing.visible.iter().position(|&n| {
                let f = &listing.view.files[n];
                f.path == path || f.old_path == path
            })
        {
            self.place.history.file = i;
        }
        self.place.history.file = self
            .place
            .history
            .file
            .min(listing.visible.len().saturating_sub(1));
        self.listing = Some(listing);
        self.load_patch();
    }

    pub(super) fn selected_commit_file(&self) -> Option<&history::CommitFile> {
        let listing = self.listing.as_ref()?;
        listing
            .view
            .files
            .get(*listing.visible.get(self.place.history.file)?)
    }

    pub(super) fn load_patch(&mut self) {
        self.busy = None;
        self.deferred = None;
        let Some(file) = self.selected_commit_file().cloned() else {
            let msg = if self.place.history.filter.is_empty() {
                "No changed files"
            } else {
                "No matching files · / to filter"
            };
            self.preview = Preview::from("Patch", msg);
            return;
        };
        let root = self.ws.repo.root.clone();
        let title = plain_text(&file.path);
        self.place.history.selected_file = Some(file.path.clone());
        self.preview = Preview::from(&title, "");
        self.job(false, move |cancel| {
            let body = file.patch(&root, cancel)?;
            Ok(Response::Preview(Preview::from(&title, &body)))
        });
    }

    fn reset_patch(&mut self) {
        self.place.top = 0;
        self.place.cursor = 0;
        self.place.anchor = None;
        self.place.horizontal = 0;
    }

    pub(super) fn filter_files(&mut self, filter: String) {
        self.place.history.filter = filter;
        self.place.history.selected_file = None;
        self.place.history.file = 0;
        self.reset_patch();
        if let Some(listing) = self.listing.as_mut() {
            listing.filter(&self.place.history.filter);
            self.load_patch();
        }
    }

    pub(super) fn step_file(&mut self, delta: isize) {
        let Some(listing) = self.listing.as_ref() else {
            return;
        };
        let pos = self
            .place
            .history
            .file
            .saturating_add_signed(delta)
            .min(listing.visible.len().saturating_sub(1));
        if pos != self.place.history.file {
            self.place.history.file = pos;
            self.reset_patch();
            self.load_patch();
        }
    }

    pub(super) fn choose_parent(&mut self, index: usize) {
        self.place.history.parent = index;
        self.place.history.selected_file = None;
        self.place.history.file = 0;
        self.reset_patch();
        self.listing = None;
        self.deferred = None;
        self.load_listing();
    }

    pub(super) fn select_commit(&mut self, index: usize, extend: bool) {
        if index >= self.rows.len() {
            return;
        }
        let anchor = if extend {
            self.place
                .history
                .anchor
                .clone()
                .or_else(|| self.current_oid())
        } else {
            None
        };
        let changed = self.place.item != index || self.place.history.anchor != anchor;
        self.focus_history(Panel::Commits);
        if changed {
            self.place.item = index;
            self.place.selected_oid = None;
            self.place.history = Browser {
                anchor,
                ..Default::default()
            };
            self.reset_patch();
            self.listing = None;
            self.soon();
        }
    }

    pub(super) fn history_key(&mut self, k: KeyEvent, count: isize) -> Result<bool> {
        use KeyCode::*;
        let panel = self.history_panel();
        match k.code {
            Tab | BackTab => self.cycle_history(k.code == BackTab),
            Up | Down if panel == Panel::Commits && k.modifiers.contains(KeyModifiers::SHIFT) => {
                let pos = self.place.item.saturating_add_signed(if k.code == Up {
                    -count
                } else {
                    count
                });
                self.select_commit(pos.min(self.rows.len().saturating_sub(1)), true);
            }
            Right | Char('l') if panel != Panel::Patch => self.cycle_history(false),
            Left | Char('h') if panel == Panel::Files => {
                if !self.history_back() {
                    self.restore(true)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn history_mouse(&mut self, m: event::MouseEvent, pos: Position) -> Result<bool> {
        use MouseEventKind::*;
        let files = self.areas.files.contains(pos);
        let commits = self.areas.list.contains(pos);
        if !files && !commits {
            return Ok(false);
        }
        let panel = if files { Panel::Files } else { Panel::Commits };
        match m.kind {
            ScrollUp | ScrollDown => {
                let previous = self.history_panel();
                self.focus_history(panel);
                self.step(if m.kind == ScrollUp { -3 } else { 3 });
                self.focus_history(previous);
            }
            Down(button @ (MouseButton::Left | MouseButton::Right)) => {
                let double = self.last_click.take().is_some_and(|(t, x, y)| {
                    x == m.column && y == m.row && t.elapsed() < Duration::from_millis(380)
                });
                if !double && button == MouseButton::Left {
                    self.last_click = Some((Instant::now(), m.column, m.row));
                }
                if files {
                    let i = usize::from(m.row - self.areas.files.y) + self.areas.files_top;
                    if !self.listing.as_ref().is_some_and(|l| i < l.visible.len()) {
                        return Ok(true);
                    }
                    self.focus_history(panel);
                    self.step_file(i as isize - self.place.history.file as isize);
                } else {
                    let i =
                        usize::from((m.row - self.areas.list.y) / self.areas.commit_height.max(1))
                            + self.areas.top;
                    if i >= self.rows.len() {
                        return Ok(true);
                    }
                    self.select_commit(i, m.modifiers.contains(KeyModifiers::SHIFT));
                }
                if button == MouseButton::Right {
                    self.context_menu()?;
                } else if (double || self.areas.tabs.width < 98)
                    && !m.modifiers.contains(KeyModifiers::SHIFT)
                {
                    self.enter()?;
                }
            }
            _ => {}
        }
        Ok(true)
    }
}
