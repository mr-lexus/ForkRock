//! Keep the selected commits fixed while browsing possible destinations.
use super::*;
use branches::Branch;
use history::PickPreview;

pub(super) struct Picker {
    pub commits: Vec<String>,
    parent: usize,
    branches: Vec<Arc<Branch>>,
    pub visible: Vec<Arc<Branch>>,
    pub selected: usize,
    pub list_scroll: ListScroll,
    pub filter: String,
    pub scroll: usize,
    pub syntax: syntax::Cache,
    pub result: Option<PickPreview>,
    pub text: String,
    pending: Option<Task<PickPreview>>,
}

impl Picker {
    fn preview(&mut self, repo: &Repo) {
        self.pending = None;
        self.result = None;
        self.scroll = 0;
        self.syntax = Default::default();
        let Some(branch) = self.visible.get(self.selected).cloned() else {
            self.text = "No matching local branches".into();
            return;
        };
        let repo = repo.clone();
        let commits = self.commits.clone();
        let parent = self.parent;
        self.text = "Checking for conflicts…".into();
        self.pending = Some(Task::start(false, move |cancel| {
            history::preview_pick(&repo, branch.name(), &branch.oid, &commits, parent, cancel)
        }));
    }

    pub fn poll(&mut self) -> bool {
        let Some(task) = &self.pending else {
            return self.syntax.poll();
        };
        match task.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => self.text = "Preview worker stopped".into(),
            Ok(Err(err)) => self.text = clean(&format!("{err:#}")),
            Ok(Ok(plan)) => {
                self.syntax = Default::default();
                self.text = format!("{}\n\n{}", plan.summary, plan.patch);
                self.result = Some(plan);
            }
        }
        self.pending = None;
        true
    }

    fn filter(&mut self, repo: &Repo) {
        let query = self.filter.to_lowercase();
        self.visible = self
            .branches
            .iter()
            .filter(|b| b.name().to_lowercase().contains(&query))
            .cloned()
            .collect();
        self.selected = 0;
        self.list_scroll.follow_selection();
        self.preview(repo);
    }

    fn select(&mut self, repo: &Repo, index: usize) {
        self.list_scroll.follow_selection();
        if index != self.selected && index < self.visible.len() {
            self.selected = index;
            self.preview(repo);
        }
    }
}

impl App {
    pub(super) fn start_pick(&mut self, commits: Vec<String>, parent: usize) -> Result<()> {
        self.ws.repo.verify()?;
        ensure!(!commits.is_empty(), "Select a commit");
        let mut branches = branches::read_branches(&self.ws.repo)?;
        branches.retain(|b| b.local());
        ensure!(!branches.is_empty(), "Cherry-pick needs a local branch");
        branches.sort_by_key(|b| {
            (
                commits.contains(&b.oid),
                self.last_pick_branch.as_deref() != Some(b.name()),
                b.name() == self.ws.status.branch,
            )
        });
        let mut picker = Picker {
            commits,
            parent,
            branches,
            visible: vec![],
            selected: 0,
            list_scroll: ListScroll::default(),
            filter: String::new(),
            scroll: 0,
            syntax: Default::default(),
            result: None,
            pending: None,
            text: String::new(),
        };
        picker.filter(&self.ws.repo);
        self.picker = Some(picker);
        Ok(())
    }

    fn review_pick(&mut self) {
        if self.areas.pick_ok.width == 0 {
            return;
        }
        let Some(p) = self
            .picker
            .as_ref()
            .and_then(|picker| picker.result.as_ref())
        else {
            return;
        };
        self.confirm = Some(Confirmation {
            project: None,
            syntax: Default::default(),
            message: format!(
                "{}\n\nApply to {}?  Y confirm · Esc back to branches\n\n{}",
                p.summary,
                p.branch(),
                p.patch
            ),
            scroll: 0,
            args: vec!["cherry-pick".into(), p.branch().to_owned()],
            preview: p.summary.clone(),
        });
    }

    pub(super) fn confirm_pick(
        &mut self,
        screen: &mut Screen,
        confirmation: Confirmation,
    ) -> Result<()> {
        let plan = self
            .picker
            .take()
            .and_then(|picker| picker.result)
            .context("Review the target again")?;
        ensure!(
            confirmation.args == ["cherry-pick", plan.branch()]
                && confirmation.preview == plan.summary,
            "Target changed · review again"
        );
        let applied = screen.suspend(|| ops::apply_pick(&plan));
        self.monitor.refresh();
        match applied {
            Ok(report) => {
                self.last_pick_branch = Some(plan.branch().to_owned());
                self.notice = clean(&report);
            }
            Err(err) => self.page("Cherry-pick", &format!("{err:#}")),
        }
        Ok(())
    }

    pub(super) fn pick_key(&mut self, key: KeyEvent) -> Result<()> {
        use KeyCode::*;
        let picker = self.picker.as_mut().unwrap();
        let repo = &self.ws.repo;
        let page = usize::from(self.areas.detail.height.saturating_sub(1).max(1));
        match key.code {
            Esc => self.picker = None,
            Enter if confirmation_press(key) => self.review_pick(),
            Up => picker.select(repo, picker.selected.saturating_sub(1)),
            Down => picker.select(repo, picker.selected + 1),
            Home => picker.select(repo, 0),
            End => picker.select(repo, picker.visible.len().saturating_sub(1)),
            PageUp => picker.scroll = picker.scroll.saturating_sub(page),
            PageDown => picker.scroll = picker.scroll.saturating_add(page),
            Backspace => {
                picker.filter.pop();
                picker.filter(repo);
            }
            Char('r') if key.modifiers == KeyModifiers::CONTROL => {
                let commits = picker.commits.clone();
                let parent = picker.parent;
                self.start_pick(commits, parent)?;
            }
            Char(ch) if (key.modifiers - KeyModifiers::SHIFT).is_empty() && !ch.is_control() => {
                picker.filter.push(ch);
                picker.filter(repo);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn pick_mouse(&mut self, event: event::MouseEvent) -> Result<()> {
        use MouseEventKind::*;
        let pos = Position::new(event.column, event.row);
        let picker = self.picker.as_mut().unwrap();
        let repo = &self.ws.repo;
        match event.kind {
            Down(MouseButton::Left) if self.areas.pick_ok.contains(pos) => self.review_pick(),
            Down(MouseButton::Left) if self.areas.pick_cancel.contains(pos) => self.picker = None,
            Down(MouseButton::Left) if self.areas.menu.contains(pos) => {
                picker.select(
                    repo,
                    self.areas.menu_first + usize::from(event.row - self.areas.menu.y),
                );
            }
            ScrollUp if self.areas.detail.contains(pos) => {
                picker.scroll = picker.scroll.saturating_sub(3)
            }
            ScrollDown if self.areas.detail.contains(pos) => {
                picker.scroll = picker.scroll.saturating_add(3)
            }
            _ => {}
        }
        Ok(())
    }
}
