//! Modal directory picker shared by startup, Open and Add. Never changes the
//! process directory or reads a checkout's status before the trust decision.
mod scan;
mod view;

use super::{Editor, ListScroll, Mode, Repo, Screen, Task, plain_text, theme::Palette};
use anyhow::{Result, anyhow, ensure};
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::layout::{Position, Rect};
use scan::{Folder, Scan};
use std::{
    path::{Path, PathBuf, is_separator},
    sync::{atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

pub(super) fn browse(
    screen: &mut Screen,
    start: &Path,
    add_only: bool,
    palette: &Palette,
) -> Result<Option<Repo>> {
    let mut picker = Picker::new(start);
    let mut dirty = true;
    loop {
        dirty |= picker.poll();
        if let Some(result) = picker.checking.as_ref().and_then(ready) {
            picker.checking = None;
            match result {
                Ok(repo) => return Ok(Some(repo)),
                Err(e) => picker.message = plain_text(&format!("{e:#}")),
            }
            dirty = true;
        }
        let busy = picker.scan.is_some() || picker.checking.is_some();
        if dirty || busy && picker.drawn.elapsed() >= Duration::from_millis(120) {
            screen
                .terminal
                .draw(|f| picker.draw(f, palette, add_only))?;
            dirty = false;
        }
        let delay = if busy || picker.preview.is_some() || picker.preview_due.is_some() {
            Duration::from_millis(32)
        } else {
            Duration::from_secs(1)
        };
        if let Some(event) = screen.next_event(delay)? {
            if matches!(event, Event::Mouse(m) if m.kind == MouseEventKind::Moved) {
                continue;
            }
            if picker.event(event) {
                return Ok(None);
            }
            dirty = true;
        }
    }
}

fn display(path: &Path) -> String {
    match path.to_str() {
        Some(s) if !s.chars().any(char::is_control) => plain_text(s),
        _ => plain_text(&format!("{path:?}")),
    }
}

fn ready<T>(job: &Task<T>) -> Option<Result<T>> {
    match job.rx.try_recv() {
        Ok(v) => Some(v),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(Err(anyhow!("Directory worker stopped"))),
    }
}

// Complete only the last component. Treat spaces, $, quotes and wildcards
// literally. A path is never executed as a command.
fn split_path<'a>(base: &Path, text: &'a str) -> (PathBuf, &'a str) {
    let (parent, name) = match text.rfind(is_separator) {
        Some(i) => text.split_at(i + 1),
        None if text == "~" => (text, ""),
        None => ("", text),
    };
    let path = Path::new(parent);
    let root = path
        .strip_prefix("~")
        .ok()
        .and_then(|tail| dirs::home_dir().map(|p| p.join(tail)))
        .unwrap_or_else(|| base.join(path));
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        let mut logical = PathBuf::new();
        for component in root.components() {
            if component == std::path::Component::ParentDir {
                logical.pop();
            } else {
                logical.push(component);
            }
        }
        return (logical, name);
    }
    (root, name)
}

#[derive(Clone, Copy)]
enum Action {
    Step(isize),
    Parent,
    Home,
    Find,
    Complete,
    Enter,
    Open,
    Cancel,
}

#[derive(Default)]
struct Areas {
    list: Rect,
    top: usize,
    input: Rect,
    first_byte: usize,
    buttons: Vec<(Rect, Action)>,
}

struct Picker {
    base: PathBuf,
    dir: PathBuf,
    edit: Editor,
    recursive: bool,
    scan: Option<Scan>,
    pending: Option<Action>,
    folders: Vec<Folder>,
    visible: Vec<usize>,
    selected: usize,
    navigating: bool,
    checking: Option<Task<Repo>>,
    preview_due: Option<Instant>,
    preview: Option<Task<Vec<String>>>,
    contents: Vec<String>,
    message: String,
    areas: Areas,
    drawn: Instant,
    started: Instant,
}

impl Picker {
    fn new(start: &Path) -> Self {
        Self {
            base: start.to_owned(),
            dir: start.to_owned(),
            edit: Editor {
                select_all: false,
                choice: 0,
                choice_scroll: ListScroll::default(),
                mode: Mode::File,
                cursor: 0,
                text: String::new(),
            },
            recursive: false,
            scan: Some(Scan::start(start.to_owned(), false)),
            pending: None,
            folders: Vec::new(),
            visible: Vec::new(),
            selected: 0,
            navigating: false,
            checking: None,
            preview_due: None,
            preview: None,
            contents: Vec::new(),
            message: String::new(),
            areas: Areas::default(),
            drawn: Instant::now(),
            started: Instant::now(),
        }
    }

    fn current(&self) -> Option<&Folder> {
        self.visible.get(self.selected).map(|&i| &self.folders[i])
    }

    fn refilter(&mut self) {
        let old = self.visible.get(self.selected).copied();
        let (_, query) = split_path(&self.base, &self.edit.text);
        self.visible = scan::matches(&self.folders, query);
        self.selected = if self.navigating {
            old.and_then(|id| self.visible.iter().position(|&i| i == id))
                .unwrap_or(0)
        } else {
            0
        };
        if old != self.visible.get(self.selected).copied() {
            self.schedule_preview();
        }
    }

    fn schedule_preview(&mut self) {
        self.contents.clear();
        self.preview = None;
        self.preview_due = self
            .current()
            .map(|_| Instant::now() + Duration::from_millis(100));
    }

    fn poll(&mut self) -> bool {
        let mut dirty = false;
        if let Some(scan) = &self.scan {
            let done = ready(&scan.job);
            let before = self.folders.len();
            self.folders.extend(scan.batches.try_iter().flatten());
            if let Some(result) = done {
                self.scan = None;
                self.message = match result {
                    Ok(0) => String::new(),
                    Ok(n) => format!("Skipped {n} inaccessible entries"),
                    Err(e) => plain_text(&e.to_string()),
                };
                dirty = true;
            }
            if before != self.folders.len() {
                self.refilter();
                dirty = true;
            }
            if self.scan.is_none()
                && let Some(action) = self.pending.take()
            {
                self.action(action);
            }
        }
        if self.preview_due.is_some_and(|t| Instant::now() >= t) {
            self.preview_due = None;
            if let Some(folder) = self.current() {
                self.preview = Some(scan::preview(folder.path.clone()));
            }
        }
        if let Some(result) = self.preview.as_ref().and_then(ready) {
            self.preview = None;
            self.contents = result.unwrap_or_else(|e| vec![plain_text(&e.to_string())]);
            dirty = true;
        }
        dirty
    }

    fn reload(&mut self, dir: PathBuf, recursive: bool) {
        self.scan = Some(Scan::start(dir.clone(), recursive));
        self.pending = None;
        self.dir = dir;
        self.recursive = recursive;
        self.folders.clear();
        self.visible.clear();
        self.selected = 0;
        self.navigating = false;
        self.message.clear();
        self.schedule_preview();
    }

    fn go(&mut self, path: PathBuf) {
        self.edit.text.clear();
        self.edit.cursor = 0;
        self.edit.select_all = false;
        self.base.clone_from(&path);
        self.reload(path, false);
    }

    fn edited(&mut self) {
        self.pending = None;
        self.navigating = false;
        let (dir, _) = split_path(&self.base, &self.edit.text);
        if dir != self.dir {
            self.reload(dir, false);
        } else {
            self.refilter();
        }
    }

    fn step(&mut self, delta: isize) {
        self.pending = None;
        self.navigating = true;
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.visible.len().saturating_sub(1));
        self.schedule_preview();
    }

    fn action(&mut self, action: Action) -> bool {
        if self.checking.is_some() {
            if matches!(action, Action::Cancel) {
                self.checking = None;
            }
            return false;
        }
        self.pending = None;
        match action {
            Action::Step(n) => self.step(n),
            Action::Cancel if !self.recursive => return true,
            Action::Cancel | Action::Find => self.reload(self.dir.clone(), !self.recursive),
            Action::Parent => {
                if let Some(parent) = self.dir.parent() {
                    self.go(parent.to_owned());
                }
            }
            Action::Home => {
                if let Some(home) = dirs::home_dir() {
                    self.go(home);
                } else {
                    self.message = "Home directory unavailable".into();
                }
            }
            Action::Open | Action::Complete if self.edit.text == "~" && !self.navigating => {
                self.go(self.dir.clone());
            }
            Action::Open | Action::Complete
                if self.edit.text.rsplit(is_separator).next() == Some("..") =>
            {
                return self.action(Action::Parent);
            }
            Action::Open | Action::Enter | Action::Complete => {
                let Some(folder) = self.current() else {
                    // A pasted path and Enter can arrive before read_dir completes.
                    // Any new edit or navigation discards the queued action.
                    if self.scan.is_some() && !self.recursive && !self.edit.text.is_empty() {
                        self.pending = Some(action);
                    }
                    return false;
                };
                let path = folder.path.clone();
                if matches!(action, Action::Open) && folder.git {
                    self.message.clear();
                    self.checking = Some(Task::start(false, move |_| {
                        let repo = Repo::discover(&path)?;
                        ensure!(
                            repo.root.canonicalize()? == path.canonicalize()?,
                            "This directory is not the Git root. Open {} instead.",
                            display(&repo.root)
                        );
                        Ok(repo)
                    }));
                } else if matches!(action, Action::Complete)
                    && path != self.dir
                    && let Ok(relative) = path.strip_prefix(&self.dir)
                    && let Some(s) = relative
                        .to_str()
                        .filter(|s| !s.chars().any(char::is_control))
                {
                    let prefix = self.edit.text.rfind(is_separator).map_or(0, |i| i + 1);
                    if self.edit.text.get(prefix..) == Some(s) {
                        self.go(path);
                        return false;
                    }
                    self.edit.text.truncate(prefix);
                    self.edit.text.push_str(s);
                    self.edit.cursor = self.edit.text.len();
                    self.edit.select_all = false;
                    self.edited();
                } else {
                    self.go(path);
                }
            }
        }
        false
    }

    fn event(&mut self, event: Event) -> bool {
        use KeyCode::*;
        if self.checking.is_some() && !matches!(event, Event::Mouse(_) | Event::Key(_)) {
            return false;
        }
        match event {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                let page = self.areas.list.height as isize;
                let code = super::keyboard::control_key(k);
                match code {
                    Esc => return self.action(Action::Cancel),
                    Char('c') if ctrl => return true,
                    _ if self.checking.is_some() => {}
                    F(6) if k.kind == KeyEventKind::Press => return self.action(Action::Find),
                    Tab => return self.action(Action::Complete),
                    Enter if k.kind == KeyEventKind::Press => return self.action(Action::Open),
                    Up => self.step(-1),
                    Down => self.step(1),
                    PageUp => self.step(-page),
                    PageDown => self.step(page),
                    Left if self.navigating || self.edit.text.is_empty() => {
                        return self.action(Action::Parent);
                    }
                    Backspace if self.edit.text.is_empty() => return self.action(Action::Parent),
                    Right if self.navigating || self.edit.cursor == self.edit.text.len() => {
                        return self.action(Action::Enter);
                    }
                    _ => {
                        self.edit.edit(code, ctrl);
                        self.edited();
                    }
                }
            }
            Event::Paste(text) => {
                if text == plain_text(&text) {
                    self.edit.insert(&text);
                    self.edited();
                } else {
                    self.message = "Paste a single path without control characters".into();
                }
            }
            Event::Mouse(m) => {
                let pos = Position::new(m.column, m.row);
                let a = &self.areas;
                match m.kind {
                    MouseEventKind::Down(MouseButton::Left) => {
                        if let Some((_, act)) = a.buttons.iter().find(|(r, _)| r.contains(pos)) {
                            return self.action(*act);
                        }
                        if self.checking.is_some() {
                            return false;
                        }
                        if a.input.contains(pos) {
                            self.navigating = false;
                            self.edit.select_all = false;
                            let mut x = usize::from(pos.x - a.input.x);
                            self.edit.cursor = a.first_byte;
                            for c in self.edit.text[a.first_byte..].chars() {
                                let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                                if x < w {
                                    break;
                                }
                                x -= w;
                                self.edit.cursor += c.len_utf8();
                            }
                        } else if a.list.contains(pos) {
                            let index = a.top + usize::from(pos.y - a.list.y);
                            if index < self.visible.len() {
                                self.navigating = true;
                                self.selected = index;
                                return self.action(if pos.x + 3 >= a.list.right() {
                                    Action::Enter
                                } else {
                                    Action::Open
                                });
                            }
                        }
                    }
                    MouseEventKind::ScrollUp if a.list.contains(pos) => {
                        return self.action(Action::Step(-3));
                    }
                    MouseEventKind::ScrollDown if a.list.contains(pos) => {
                        return self.action(Action::Step(3));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        false
    }
}
