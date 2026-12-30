//! Resolve is a temporary view of the current worktree. Only Git can tell us
//! which operation is still active, especially after quitting or running a tool.
use super::*;
use forkrock::ops::conflict::{self, Choice, Conflict, Take};
use forkrock::profile::SyncPreference;
use ratatui::layout::Rect;

#[cfg(test)]
mod tests;

pub(super) fn unmerged(change: &Change) -> bool {
    change.xy.contains('U') || matches!(change.xy.as_str(), "AA" | "DD")
}
fn operation(repo: &Repo) -> Option<&'static str> {
    resolve_operation(repo, repo.operation())
}
fn resolve_operation(repo: &Repo, current: Option<&'static str>) -> Option<&'static str> {
    match current {
        Some(op @ ("merge" | "rebase" | "cherry-pick" | "revert")) => Some(op),
        Some("rebase/am") if repo.admin.join("rebase-apply/rebasing").is_file() => Some("rebase"),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    Block,
    Sides,
    Base,
    Result,
    Index,
}
pub(super) struct Resolver {
    pub syntax: syntax::Cache,
    pub op: Option<&'static str>,
    pub paths: Vec<Change>,
    pub file: Option<Conflict>,
    pub issue: String,
    pub selected: usize,
    pub block: usize,
    pub view: View,
    pub columns: Vec<(String, Vec<String>)>,
    pub scroll: usize,
    pub horizontal: u16,
    pub buttons: Vec<(Rect, KeyCode)>,
    pub list: Rect,
    pub list_scroll: ListScroll,
    pub index_stamp: Option<String>,
    pub preference: Option<SyncPreference>,
}
impl Resolver {
    fn new(ws: &Workspace, at: usize, preference: Option<SyncPreference>) -> Self {
        let paths: Vec<_> = ws
            .status
            .changes
            .iter()
            .filter(|c| unmerged(c))
            .cloned()
            .collect();
        let mut this = Self {
            syntax: Default::default(),
            op: operation(&ws.repo),
            selected: at.min(paths.len().saturating_sub(1)),
            paths,
            file: None,
            issue: String::new(),
            block: 0,
            view: View::Block,
            columns: vec![],
            scroll: 0,
            horizontal: 0,
            buttons: vec![],
            list: Rect::default(),
            list_scroll: ListScroll::default(),
            index_stamp: None,
            preference,
        };
        this.load(&ws.repo);
        this
    }

    fn load(&mut self, repo: &Repo) {
        self.syntax = Default::default();
        self.block = 0;
        self.columns.clear();
        self.file = None;
        self.issue.clear();
        self.index_stamp = None;
        let Some(change) = self.paths.get(self.selected) else {
            self.issue = "Conflicts cleared · review the staged result with i".into();
            return;
        };
        match change
            .path
            .to_str()
            .context("Review non-UTF-8 paths in Git")
            .and_then(|path| Conflict::open(repo, path))
        {
            Ok(f) => {
                let view = if f.blocks().is_empty() {
                    View::Sides
                } else {
                    View::Block
                };
                self.file = Some(f);
                self.show(view);
            }
            Err(e) => self.issue = format!("{e:#}"),
        }
    }

    pub fn labels(&self) -> (&'static str, &'static str) {
        match self.op {
            Some("rebase") => ("New base", "Replayed commit"),
            Some("cherry-pick") => ("Current", "Picked commit"),
            Some("revert") => ("Current", "Reverted change"),
            _ => ("Current", "Incoming"),
        }
    }

    fn show(&mut self, view: View) {
        let Some(file) = &self.file else { return };
        self.scroll = 0;
        self.horizontal = 0;
        self.view = view;
        let (left, right) = self.labels();
        let mut columns = Vec::new();
        let mut add = |title: &str, s: &str| {
            let text = if s.is_empty() { "[empty]" } else { s };
            columns.push((
                title.to_owned(),
                clean(text)
                    .lines()
                    .map(|s| s.replace('\t', "    "))
                    .collect(),
            ));
        };
        match view {
            View::Block => {
                if let Some(b) = file.blocks().get(self.block) {
                    add(left, &file.content()[b.left.clone()]);
                    add(right, &file.content()[b.right.clone()]);
                }
            }
            View::Sides => {
                let [_, l, r] = file.views();
                add(left, &l);
                add(right, &r);
            }
            View::Base => add("Base", &file.views()[0]),
            View::Result => {
                let title = match file.choice() {
                    Choice::Blocks => "Result · blocks",
                    Choice::Left => left,
                    Choice::Right => right,
                    Choice::Manual => "Result · working file",
                    Choice::Delete => "Result · delete",
                };
                add(title, &file.preview());
            }
            View::Index => unreachable!(),
        }
        self.columns = columns;
        self.syntax = Default::default();
    }

    fn review_index(&mut self, repo: &Repo) -> Result<()> {
        ensure!(self.paths.is_empty(), "Resolve all files first");
        let stamp = conflict::sequence_stamp(repo)?;
        let patch = conflict::review_index(repo)?;
        ensure!(
            stamp == conflict::sequence_stamp(repo)?,
            "Contents changed. Check the index again"
        );
        self.index_stamp = Some(stamp);
        self.view = View::Index;
        self.syntax = Default::default();
        self.columns = vec![(
            "Staged changes · full index".into(),
            clean(&patch).lines().map(str::to_owned).collect(),
        )];
        self.scroll = 0;
        self.horizontal = 0;
        self.issue.clear();
        Ok(())
    }

    fn dirty(&self) -> bool {
        self.file
            .as_ref()
            .is_some_and(|f| f.choice() != Choice::Blocks || f.picks().iter().any(Option::is_some))
    }

    fn move_to(&mut self, repo: &Repo, n: usize) -> Result<()> {
        if n < self.paths.len() && n != self.selected {
            ensure!(
                !self.dirty(),
                "Apply this file or use F5 to discard your selection"
            );
            self.selected = n;
            self.load(repo);
        }
        self.list_scroll.follow_selection();
        Ok(())
    }

    pub(super) fn line_count(&self) -> usize {
        self.columns
            .iter()
            .map(|(_, rows)| rows.len())
            .max()
            .unwrap_or(0)
    }

    fn scroll_by(&mut self, delta: isize) {
        let max = self.line_count();
        self.scroll = self
            .scroll
            .saturating_add_signed(delta)
            .min(max.saturating_sub(1));
    }

    fn review(&self, repo: &Repo, cmd: &str) -> Result<Confirmation> {
        let mut args = vec![cmd.to_owned()];
        let (message, preview) = match cmd {
            "continue" | "abort" | "skip" => {
                let op = self.op.context("No supported Git sequence")?;
                ensure!(
                    operation(repo) == Some(op),
                    "Operation changed. Reload first"
                );
                ensure!(cmd != "skip" || op != "merge", "Merge cannot skip");
                let stamp = conflict::sequence_stamp(repo)?;
                if cmd == "continue" {
                    ensure!(
                        self.paths.is_empty() && self.index_stamp.as_ref() == Some(&stamp),
                        "Resolve all files and review the current index first"
                    );
                }
                args.push(op.to_owned());
                let review = crate::preview(repo, &args)?;
                let warning = match cmd {
                    "abort" => {
                        "Abort the operation and restore the previous checkout. Local changes can be lost."
                    }
                    "skip" => {
                        "Skip the current commit. Git may discard the staged and working changes."
                    }
                    _ => "Continue with the entire reviewed index. Git may open an editor.",
                };
                (
                    format!("{warning}\n\n{review}"),
                    format!("{stamp}\n{review}"),
                )
            }
            "resolve" => {
                let file = self.file.as_ref().context("Select a conflict")?;
                file.validate()?;
                ensure!(
                    file.ready(),
                    "Choose a result for each conflict block or the whole file"
                );
                let choice = match file.choice() {
                    Choice::Blocks => "blocks",
                    Choice::Left => "ours",
                    Choice::Right => "theirs",
                    Choice::Delete => "delete",
                    Choice::Manual => "manual",
                };
                args.extend([file.path().into(), choice.into()]);
                let result = file.preview();
                let (left, right) = self.labels();
                let title = match choice {
                    "ours" => left,
                    "theirs" => right,
                    "delete" => "Delete the path",
                    "manual" => "Stage the working file",
                    _ => "Apply selected blocks",
                };
                (
                    format!(
                        "{title} · {:?}\nThis replaces the conflict in the Git index.\n\n{result}",
                        file.path()
                    ),
                    result,
                )
            }
            "project" | "mergetool" => {
                let f = self.file.as_ref().context("Select a conflict")?;
                f.validate()?;
                if cmd == "project" {
                    ensure!(f.has_file(), "No working file to edit");
                    args.push("edit".into());
                }
                args.push(f.path().into());
                let review = crate::preview(repo, &args)?;
                (
                    format!(
                        "Open the working file with an external tool. Unapplied selections will be cleared.\n\n{review}"
                    ),
                    review,
                )
            }
            _ => bail!("Unknown conflict action"),
        };
        Ok(Confirmation {
            message: clean(&message),
            ..Confirmation::new(args, preview)
        })
    }

    pub(super) fn execute(&self, repo: &Repo, confirmation: &Confirmation) -> Result<String> {
        let check = self.review(repo, &confirmation.args[0])?;
        ensure!(
            check.args == confirmation.args && check.preview == confirmation.preview,
            "State changed. Review again"
        );
        match confirmation.args[0].as_str() {
            "resolve" => self.file.as_ref().context("File unavailable")?.apply(),
            "project" => projects::execute(repo, &confirmation.args[1..]),
            _ => ops::execute(&repo.root, &confirmation.args),
        }
    }
}

impl App {
    // Display only. Actions always validate the live worktree.
    pub(super) fn show_resolution(&self) -> bool {
        !self.ws.repo.bare
            && (resolve_operation(&self.ws.repo, self.operation).is_some()
                || self.ws.status.changes.iter().any(unmerged))
    }
    pub(super) fn resolving(&self) -> bool {
        !self.ws.repo.bare
            && (operation(&self.ws.repo).is_some() || self.ws.status.changes.iter().any(unmerged))
    }
    pub(super) fn enter_resolver(&mut self, at: usize, preference: Option<SyncPreference>) {
        self.menu = None;
        self.prefix = None;
        self.pending_tab = None;
        self.count = 0;
        self.drag = None;
        self.last_click = None;
        self.notice.clear();
        self.resolver = Some(Resolver::new(&self.ws, at, preference));
        self.dirty = true;
    }
    pub(super) fn conflicts_menu(&mut self) -> Result<()> {
        self.ws.validate()?;
        ensure!(self.resolving(), "No active operation or conflicts");
        self.enter_resolver(0, None);
        Ok(())
    }

    pub(super) fn resolve_review(&mut self, cmd: &str) -> Result<()> {
        self.ws.validate()?;
        let state = self.resolver.as_ref().context("Open Resolve first")?;
        self.confirm = Some(state.review(&self.ws.repo, cmd)?);
        Ok(())
    }

    pub(super) fn confirmed_resolution(
        &mut self,
        screen: &mut Screen,
        confirmation: Confirmation,
    ) -> Result<()> {
        self.ws.validate()?;
        let state = self.resolver.as_ref().context("Open Resolve first")?;
        let execute = || state.execute(&self.ws.repo, &confirmation);
        let report = if confirmation.args[0] == "resolve" {
            execute()
        } else {
            screen.suspend(execute)
        };
        self.after_resolution(&confirmation.args[0], report)
    }

    pub(super) fn after_resolution(&mut self, cmd: &str, report: Result<String>) -> Result<()> {
        let previous = self.resolver.take().context("Missing operation")?;
        self.reload_navigation()?;
        self.populate();
        if self.resolving() {
            self.enter_resolver(previous.selected, previous.preference);
        } else {
            if report.is_ok()
                && cmd == "continue"
                && let Some(pref) = previous.preference
            {
                self.save(|p| p.sync_preference = Some(pref))?;
            }
            self.tab(Tab::Changes);
        }
        self.notice = report?;
        Ok(())
    }

    pub(super) fn resolution_mouse(&mut self, m: event::MouseEvent) -> Result<()> {
        let s = self.resolver.as_mut().context("Open Resolve first")?;
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some((_, key)) = s.buttons.iter().find(|(rect, _)| rect.contains(pos)) {
                    let key = *key;
                    return self.resolution_key(key);
                }
                if s.list.contains(pos) {
                    let i = s.list_scroll.top + usize::from(m.row - s.list.y);
                    s.move_to(&self.ws.repo, i)?;
                }
            }
            MouseEventKind::ScrollUp if !s.list.contains(pos) => s.scroll_by(-3),
            MouseEventKind::ScrollDown if !s.list.contains(pos) => s.scroll_by(3),
            _ => (),
        }
        Ok(())
    }

    pub(super) fn resolution_key(&mut self, key: KeyCode) -> Result<()> {
        use KeyCode::*;
        self.notice.clear();
        let s = self.resolver.as_mut().context("Open Resolve first")?;
        match key {
            Esc => {
                self.resolver = None;
            }
            Char('q') => self.quit = true,
            F(5) => {
                let (at, pref) = (s.selected, s.preference);
                self.reload_navigation()?;
                if self.resolving() {
                    self.enter_resolver(at, pref)
                } else {
                    self.resolver = None;
                    self.populate();
                }
            }
            Char('i') => s.review_index(&self.ws.repo)?,
            Char('c') => self.resolve_review("continue")?,
            Char('A') => self.resolve_review("abort")?,
            Char('S') => self.resolve_review("skip")?,
            Char('e') => self.resolve_review("project")?,
            Char('g') => self.resolve_review("mergetool")?,
            Enter => self.resolve_review("resolve")?,
            Down | Char('j') => s.move_to(&self.ws.repo, s.selected + 1)?,
            Up | Char('k') => s.move_to(&self.ws.repo, s.selected.saturating_sub(1))?,
            PageDown => s.scroll_by(8),
            PageUp => s.scroll_by(-8),
            Home => s.scroll = 0,
            End => s.scroll_by(isize::MAX),
            Left => s.horizontal = s.horizontal.saturating_sub(5),
            Right => s.horizontal = s.horizontal.saturating_add(5),
            _ => {
                let Some(f) = &mut s.file else { return Ok(()) };
                match key {
                    Char('[' | ']') if !f.blocks().is_empty() => {
                        s.block = s
                            .block
                            .saturating_add_signed(if key == Char('[') { -1 } else { 1 })
                            .min(f.blocks().len() - 1);
                        s.show(View::Block);
                    }
                    Char('0'..='3') => {
                        let take = match key {
                            Char('1') => Some(Take::Left),
                            Char('2') => Some(Take::Right),
                            Char('3') => Some(Take::Both),
                            _ => None,
                        };
                        f.choose(s.block, take)?;
                        let ready = f.ready();
                        s.show(if ready { View::Result } else { View::Block });
                    }
                    Char('o' | 't' | 'm' | 'd') => {
                        f.select(match key {
                            Char('o') => Choice::Left,
                            Char('t') => Choice::Right,
                            Char('m') => Choice::Manual,
                            _ => Choice::Delete,
                        })?;
                        s.show(View::Result);
                    }
                    Char('v') => s.show(View::Sides),
                    Char('b') => s.show(View::Base),
                    Char('r') => s.show(View::Result),
                    _ => (),
                }
            }
        }
        Ok(())
    }
}
