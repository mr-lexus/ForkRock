mod branches;
mod commit_files;
mod compare;
mod discard_all;
mod draw;
mod explorer;
use explorer::Panel;
mod fetch;
mod menu;
mod menubar;
mod navigation;
mod selection;
use menu::{Action, Menu};
use selection::{Choices, Composer};
mod editor;
mod motion;
mod resolve;
mod review;
#[cfg(test)]
mod tests;
use self::draw::Areas;
use anyhow::{Context, Result, bail, ensure};
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use forkrock::{
    ai, bisect, history, ops,
    profile::Profile,
    projects,
    repository::{Change, Layer, Repo, Status, Worktree, clean},
    terminal::Screen,
    workspace::{Monitor, Update, Workspace},
};
use ratatui::layout::Position;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const BISECT_ACTIONS: [&str; 12] = [
    "status", "start", "good", "bad", "skip", "run", "test", "log", "result", "resume", "reset",
    "cleanup",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Changes,
    History,
    Worktrees,
    Branches,
    Bisect,
    Page,
}
impl Tab {
    fn from_index(index: usize) -> Self {
        [Self::Changes, Self::History, Self::Worktrees, Self::Bisect][index.min(3)]
    }
}
#[derive(Clone, Default)]
struct Place {
    history: explorer::Browser,
    comparison: Option<Arc<history::Comparison>>,
    scope: Option<branches::LogScope>,
    selected_oid: Option<String>,
    split: bool,
    history_limit: usize,
    tab: Tab,
    item: usize,
    focus: bool,
    cursor: usize,
    top: usize,
    horizontal: u16,
    query: String,
    filter: String,
    graph: bool,
    layer: Layer,
    zoom: bool,
    anchor: Option<usize>,
    cmd: Vec<String>,
}
impl Place {
    fn caption(&self) -> String {
        let name = match self.tab {
            Tab::Changes => format!("{:?}", self.layer),
            Tab::History => {
                if let Some(scope) = &self.scope {
                    scope.title.clone()
                } else if self.query.is_empty() {
                    "Commits".into()
                } else {
                    self.query.clone()
                }
            }
            Tab::Worktrees => "Checkouts".to_string(),
            Tab::Branches => "Branches".into(),
            Tab::Bisect => "Bisect".into(),
            Tab::Page => "Details".into(),
        };
        if self.filter.is_empty() {
            name
        } else {
            format!("{name} / {}", plain_text(&self.filter))
        }
    }
}

#[derive(Clone)]
enum Target {
    Branch(Arc<branches::Branch>),
    File(Change),
    Commit(history::Entry),
    Tree(Worktree),
    Bisect(&'static str),
}
#[derive(Clone)]
struct Row {
    key: String,
    title: String,
    hint: String,
    target: Target,
}
#[derive(Default, Clone)]
struct Preview {
    title: String,
    lines: Vec<String>,
    additions: std::sync::OnceLock<Vec<String>>,
}
impl Preview {
    fn from(title: &str, text: &str) -> Self {
        Self {
            title: clean(title),
            lines: clean(text).lines().map(str::to_string).collect(),
            additions: Default::default(),
        }
    }

    // Keep review anchors, copy and search on the original untracked text.
    // A display-only hunk gives the same row indices to both diff layouts.
    fn additions(&self) -> &[String] {
        self.additions.get_or_init(|| {
            std::iter::once(format!("@@ -0,0 +1,{} @@ Untracked", self.lines.len() - 1))
                .chain(self.lines.iter().skip(1).map(|s| format!("+{s}")))
                .collect()
        })
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    BranchName,
    Command,
    Search,
    Filter,
    Draft,
    File,
    Note,
    Test,
    Once,
    Find,
}
impl Mode {
    fn title(self) -> &'static str {
        match self {
            Mode::BranchName => "Local branch name",
            Mode::Command => "Command",
            Mode::Search => "Search history",
            Mode::Filter => "Filter list",
            Mode::Draft => "Commit message",
            Mode::File => "File · repository-relative path",
            Mode::Note => "Review note",
            Mode::Test => "Run series · PROGRAM [ARG...]",
            Mode::Once => "Test once · PROGRAM [ARG...]",
            Mode::Find => "Find in view",
        }
    }
}
struct Editor {
    select_all: bool,
    choice: usize,
    mode: Mode,
    text: String,
    cursor: usize,
}
struct Confirmation {
    message: String,
    scroll: u16,
    args: Vec<String>,
    preview: String,
}
impl Confirmation {
    fn opens_project(&self) -> bool {
        self.args.first().is_some_and(|s| s == "open")
    }

    fn accepts(&self, key: KeyEvent) -> bool {
        if key.kind != KeyEventKind::Press || !(key.modifiers - KeyModifiers::SHIFT).is_empty() {
            return false;
        }
        key.code == KeyCode::Char('Y')
            || self.opens_project()
                && matches!(key.code, KeyCode::Enter | KeyCode::Char('y' | 'Н' | 'н'))
    }
}
type JobResult = Result<Response>;
struct Suggestion {
    origin: Repo,
    args: Vec<String>,
    approved: String,
    key: String,
    draft: Option<String>,
    text: String,
}
enum Response {
    Compared(Arc<history::Comparison>, compare::View),
    Forecast(Arc<history::Comparison>, Option<&'static str>, String),
    Branches(Vec<Arc<branches::Branch>>),
    CommitFiles(explorer::Listing),
    Candidates(Vec<String>),
    Log(Vec<history::Entry>),
    Preview(Preview),
    Report(String),
}
struct Task<T = Response> {
    progress: Option<mpsc::Receiver<String>>,
    rx: mpsc::Receiver<Result<T>>,
    cancel: Arc<AtomicBool>,
    write: bool,
}
impl<T: Send + 'static> Task<T> {
    fn start(write: bool, action: impl FnOnce(&AtomicBool) -> Result<T> + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        thread::spawn(move || {
            let _ = tx.send(action(&c));
        });
        Self {
            rx,
            cancel,
            write,
            progress: None,
        }
    }
}
impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}

struct App {
    branches: Vec<Arc<branches::Branch>>,
    branch_input: Option<branches::BranchInput>,
    menu: Option<Menu>,
    navigation: navigation::Pending,
    icons: bool,
    choices: Choices,
    composer: Composer,
    ws: Workspace,
    monitor: Monitor,
    fetch: fetch::Fetcher,
    profile: Profile,
    place: Place,
    rows: Vec<Row>,
    log: Vec<history::Entry>,
    listing: Option<explorer::Listing>,
    preview: Preview,
    back: Vec<(Repo, Place, Preview)>,
    forward: Vec<(Repo, Place, Preview)>,
    previous: Option<Workspace>,
    editor: Option<Editor>,
    confirm: Option<Confirmation>,
    resolver: Option<resolve::Resolver>,
    areas: Areas,
    drag: Option<u16>,
    last_click: Option<(Instant, u16, u16)>,
    notice: String,
    prefix: Option<char>,
    busy: Option<Task>,
    ai_task: Option<Task<Suggestion>>,
    deferred: Option<Instant>,
    good: String,
    bad: String,
    find: String,
    count: usize,
    pending_tab: Option<(usize, Instant)>,
    quit: bool,
    draft_key: String,
    review_cursor: Option<String>,
    suggestion: Option<Suggestion>,
    stamp: Option<FileStamp>,
    dirty: bool,
}
type FileStamp = [Option<(std::time::SystemTime, u64)>; 2];
fn file_stamp(repo: &Repo, c: &Change) -> FileStamp {
    [repo.root.join(&c.path), repo.admin.join("index")].map(|p| {
        let m = p.symlink_metadata().ok()?;
        Some((m.modified().ok()?, m.len()))
    })
}
fn short_id(s: &str) -> &str {
    s.get(..8).unwrap_or(s)
}
fn plain_text(s: &str) -> String {
    clean(s).replace(['\n', '\t'], " ")
}
fn draft_key(ws: &Workspace) -> String {
    format!(
        "{:?}@{}",
        ws.repo.admin,
        if ws.status.branch == "(detached)" {
            &ws.status.oid
        } else {
            &ws.status.branch
        }
    )
}
fn append_history(
    stack: &mut Vec<(Repo, Place, Preview)>,
    ws: &Workspace,
    p: &Place,
    preview: &Preview,
) {
    // A cached comparison could otherwise outlive dismissal or a changed draft.
    if p.cmd == ["proposal"] {
        return;
    }
    if stack.len() >= 32 {
        stack.remove(0);
    }
    stack.push((
        ws.repo.clone(),
        p.clone(),
        if p.tab == Tab::Page {
            preview.clone()
        } else {
            Preview::default()
        },
    ))
}

impl App {
    fn open(ws: Workspace) -> Result<Self> {
        let profile = Profile::load(&ws.repo)?;
        let monitor = Monitor::start(&ws);
        let draft_key = draft_key(&ws);
        let mut app = Self {
            branches: Vec::new(),
            branch_input: None,
            menu: None,
            navigation: Default::default(),
            icons: selection::icons_enabled()?,
            choices: Default::default(),
            composer: Default::default(),
            ws,
            profile,
            monitor,
            fetch: Default::default(),
            place: Place::default(),
            rows: vec![],
            log: vec![],
            listing: None,
            preview: Preview::default(),
            back: vec![],
            forward: vec![],
            previous: None,
            editor: None,
            confirm: None,
            resolver: None,
            areas: Areas::default(),
            drag: None,
            last_click: None,
            notice: String::new(),
            prefix: None,
            busy: None,
            ai_task: None,
            deferred: None,
            good: String::new(),
            bad: String::new(),
            find: String::new(),
            count: 0,
            pending_tab: None,
            quit: false,
            draft_key,
            review_cursor: None,
            suggestion: None,
            stamp: None,
            dirty: true,
        };
        if app.ws.repo.bare {
            app.place.tab = Tab::Worktrees;
        }
        app.refresh_selection();
        app.populate();
        if app.resolving() {
            app.enter_resolver(0, None);
        }
        Ok(app)
    }
    fn save(&mut self, f: impl FnOnce(&mut Profile)) -> Result<()> {
        self.profile = Profile::update(&Profile::path(&self.ws.repo)?, f)?;
        Ok(())
    }
    fn width(&self) -> u16 {
        *self
            .profile
            .widths
            .get(&format!("{:?}", self.place.tab))
            .unwrap_or(&38)
    }
    fn set_width(&mut self, n: u16) {
        self.profile
            .widths
            .insert(format!("{:?}", self.place.tab), n.clamp(20, 75));
    }
    fn store_width(&mut self) -> Result<()> {
        let key = format!("{:?}", self.place.tab);
        let val = self.width();
        self.save(|p| {
            p.widths.insert(key, val);
        })
    }
    fn hints(&self) -> &'static str {
        match self.place.tab {
            Tab::Changes
                if self.place.focus && !self.choices.index && self.place.layer != Layer::Total =>
            {
                "  p line   x hunk   v then x range   c commit   d layer   D split   ]c hunk   s stage   u unstage"
            }
            Tab::Changes => {
                "  x pick   X all   m mode   c commit   d layer   v lines   ]c hunk   s stage   u unstage   r reviewed"
            }
            Tab::History => match self.history_panel() {
                Panel::Commits => {
                    "  Enter files   Shift ↑↓ range   / filter   Space / search   g graph   ; actions"
                }
                Panel::Files => {
                    "  Enter patch   / filter files   ; file actions   D split diff   Esc back"
                }
                Panel::Patch => {
                    "  D split diff   / find   n/N next/previous   ]c/[c hunks   Esc back"
                }
            },
            Tab::Worktrees => "  Enter switch   Space W previous   :wt-add   :alias NAME   :pin",
            Tab::Branches => {
                "  Enter actions   / filter   n new   s switch   H history   C compare   F5 fetch"
            }
            Tab::Bisect => "  Enter select   g good   b bad   s skip   R run   t test   o result",
            Tab::Page if self.place.comparison.is_some() => {
                "  Enter actions   ↑↓ scroll   Ctrl+R refresh   Ctrl+O back"
            }
            Tab::Page if self.place.cmd == ["bisect", "result"] => {
                "  j/k choose   Enter or double-click to open History   Ctrl+O back"
            }
            Tab::Page => {
                "  j/k scroll   0/$ edges   w/b words   y copy   / find   Space b blame   Ctrl+O back"
            }
        }
    }
    fn record(&mut self) {
        if let Some(Target::Commit(e)) = self.target()
            && !e.oid.is_empty()
        {
            self.place.selected_oid = Some(e.oid)
        }
        append_history(&mut self.back, &self.ws, &self.place, &self.preview);
        self.forward.clear();
    }
    fn restore(&mut self, back: bool) -> Result<()> {
        let found = if back {
            self.back.pop()
        } else {
            self.forward.pop()
        };
        if let Some((repo, place, preview)) = found {
            let next = if self.ws.repo != repo {
                Some(Workspace::open(repo)?)
            } else {
                None
            };
            append_history(
                if back {
                    &mut self.forward
                } else {
                    &mut self.back
                },
                &self.ws,
                &self.place,
                &self.preview,
            );
            if let Some(ws) = next {
                self.install(ws)?
            }
            self.place = place;
            self.preview = preview;
            self.populate();
        }
        Ok(())
    }
    fn install(&mut self, ws: Workspace) -> Result<()> {
        let profile = Profile::load(&ws.repo)?;
        if ws.repo.common != self.ws.repo.common {
            self.fetch = Default::default();
            self.good.clear();
            self.bad.clear();
        }
        self.draft_key = draft_key(&ws);
        self.monitor = Monitor::start(&ws);
        self.previous = Some(std::mem::replace(&mut self.ws, ws));
        self.profile = profile;
        self.branches.clear();
        self.branch_input = None;
        self.refresh_selection();
        self.log.clear();
        Ok(())
    }
    fn switch(&mut self, repo: Repo) -> Result<()> {
        if repo == self.ws.repo {
            return Ok(());
        }
        let ws = if self.previous.as_ref().is_some_and(|ws| ws.repo == repo) {
            repo.verify()?;
            let mut last = self
                .previous
                .take()
                .context("Previous worktree unavailable")?;
            last.unavailable = Some("Refreshing checkout".into());
            last
        } else {
            Workspace::open(repo)?
        };
        self.record();
        self.install(ws)?;
        if let Err(e) = projects::remember(&self.ws.repo) {
            self.notice = format!("Project list: {e}");
        }
        self.place = Place::default();
        if self.ws.repo.bare {
            self.place.tab = Tab::Worktrees;
        }
        self.populate();
        if self.resolving() && self.ws.unavailable.is_none() {
            self.enter_resolver(0, None);
        }
        Ok(())
    }
    fn tab(&mut self, tab: Tab) {
        self.record();
        self.place = Place {
            tab,
            ..Default::default()
        };
        self.populate()
    }
    fn page(&mut self, title: &str, text: &str) {
        self.record();
        self.busy = None;
        self.deferred = None;
        self.place = Place {
            tab: Tab::Page,
            focus: true,
            ..Default::default()
        };
        self.preview = Preview::from(title, text);
    }
    fn target(&self) -> Option<Target> {
        if self.place.tab == Tab::Page {
            return None;
        }
        self.rows.get(self.place.item).map(|r| r.target.clone())
    }
    fn rows(&mut self) {
        let rows: Vec<Row> = match self.place.tab {
            Tab::Branches => self.branch_rows(),
            Tab::Changes => self
                .ws
                .status
                .changes
                .iter()
                .map(|c| Row {
                    key: c.xy.clone(),
                    title: c.path.to_string_lossy().into_owned(),
                    hint: c
                        .old
                        .as_ref()
                        .map(|s| format!("← {}", s.display()))
                        .unwrap_or_default(),
                    target: Target::File(c.clone()),
                })
                .collect(),
            Tab::History => self
                .log
                .iter()
                .map(|e| Row {
                    key: format!("{}{}", e.graph, short_id(&e.oid)),
                    title: e.title.clone(),
                    hint: e.detail.clone(),
                    target: Target::Commit(e.clone()),
                })
                .collect(),
            Tab::Worktrees => {
                let mut trees: Vec<_> = self.ws.members.iter().collect();
                trees.sort_by_key(|t| !self.profile.pinned.contains(&t.path));
                trees
                    .into_iter()
                    .map(|t| {
                        let name = self.profile.known.get(&t.path).cloned().unwrap_or_else(|| {
                            t.path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        });
                        let label = if t.bare { "bare" } else { t.branch.as_str() };
                        let counts = if t.path == self.ws.repo.root {
                            Some(self.ws.status.counts())
                        } else {
                            self.ws
                                .summaries
                                .get(&t.path)
                                .and_then(|s| s.state.as_ref().ok())
                                .map(Status::counts)
                        };
                        Row {
                            key: if t.stale {
                                "!"
                            } else if t.path == self.ws.repo.root {
                                "*"
                            } else if t.lock.is_some() {
                                "L"
                            } else {
                                " "
                            }
                            .into(),
                            title: format!("{name}  {label}"),
                            hint: counts
                                .map(|(i, d, n)| format!("{i}/{d}/{n}"))
                                .unwrap_or_else(|| "…".into()),
                            target: Target::Tree(t.clone()),
                        }
                    })
                    .collect()
            }
            Tab::Bisect => BISECT_ACTIONS
                .iter()
                .map(|&name| Row {
                    key: "·".into(),
                    title: name.to_string(),
                    hint: String::new(),
                    target: Target::Bisect(name),
                })
                .collect(),
            Tab::Page => vec![],
        };
        let f = self.place.filter.to_lowercase();
        self.rows = rows
            .into_iter()
            .filter(|r| {
                f.is_empty()
                    || format!(
                        "{} {} {} {}",
                        r.key,
                        r.title,
                        r.hint,
                        match &r.target {
                            Target::Tree(t) => t.path.to_string_lossy(),
                            _ => "".into(),
                        }
                    )
                    .to_lowercase()
                    .contains(&f)
            })
            .collect();
        self.place.item = self.place.item.min(self.rows.len().saturating_sub(1));
    }
    fn populate(&mut self) {
        self.listing = None;
        self.busy = None;
        self.deferred = None;
        if self.place.tab == Tab::Page {
            return;
        }
        self.preview = Preview::default();
        if self.place.tab == Tab::Branches {
            if !self
                .rows
                .iter()
                .any(|r| matches!(r.target, Target::Branch(_)))
            {
                self.rows.clear();
            }
            self.load_branches();
            return;
        }
        if self.place.tab == Tab::History {
            self.log.clear();
            self.rows.clear();
            if self.place.history.pair.is_some() {
                self.load_listing();
                return;
            }
            let query = self.place.query.clone();
            let scope = self.place.scope.clone();
            let limit = self.place.history_limit.max(1000);
            let graph = self.place.graph;
            let root = self.ws.repo.root.clone();
            self.job(false, move |cancel| {
                let mut entries = if let Some(scope) = scope {
                    history::tip_log(
                        &root,
                        &scope.tip,
                        scope.exclude.as_deref(),
                        limit,
                        graph,
                        cancel,
                    )?
                } else {
                    history::log(
                        &root,
                        &query,
                        graph,
                        if query.is_empty() { limit } else { usize::MAX },
                        cancel,
                    )?
                };
                history::mark_publication(&root, &mut entries, cancel)?;
                Ok(Response::Log(entries))
            });
        } else {
            self.rows();
            self.default_layer();
            // Do not start a potentially expensive diff on a stale snapshot.
            // The first successful active update will schedule a fresh one.
            if self.place.tab != Tab::Changes || self.ws.unavailable.is_none() {
                self.preview_now();
            }
        }
    }
    fn job(&mut self, write: bool, action: impl FnOnce(&AtomicBool) -> JobResult + Send + 'static) {
        self.busy = Some(Task::start(write, action));
        self.dirty = true;
    }
    fn default_layer(&mut self) {
        if self.place.layer != Layer::Total
            && let Some(Target::File(c)) = self.target()
        {
            if c.staged() && !c.unstaged() {
                self.place.layer = Layer::Index;
            } else if !c.staged() {
                self.place.layer = Layer::Disk;
            }
        }
    }
    fn preview_now(&mut self) {
        self.deferred = None;
        let repo = self.ws.repo.clone();
        let layer = self.place.layer;
        match self.target() {
            Some(Target::Branch(_)) => {}
            Some(Target::File(change)) => {
                self.stamp = Some(file_stamp(&repo, &change));
                self.job(false, move |_| {
                    let text = repo.diff(&change, layer)?;
                    let title = format!("{layer:?} · {}", change.path.display());
                    let message = if text.is_empty() {
                        "No changes on this side · d switches Disk / Index / Total"
                    } else {
                        &text
                    };
                    Ok(Response::Preview(Preview::from(&title, message)))
                });
            }
            Some(Target::Tree(t)) => {
                let mut text = format!(
                    "{}\n{}\n{}  {}\n",
                    t.path.display(),
                    t.oid,
                    t.branch,
                    t.lock.as_deref().unwrap_or("")
                );
                let stat = if t.path == repo.root {
                    Some(&self.ws.status)
                } else if let Some(summary) = self.ws.summaries.get(&t.path) {
                    text += &format!(
                        "Checked {}s ago · {}\n",
                        summary.observed.elapsed().as_secs(),
                        summary.operation.as_deref().unwrap_or("idle")
                    );
                    match &summary.state {
                        Ok(s) => Some(s),
                        Err(e) => {
                            text += e;
                            None
                        }
                    }
                } else {
                    None
                };
                if let Some(s) = stat {
                    let (i, d, n) = s.counts();
                    text += &format!(
                        "Index {i}  Disk {d}  New {n}    {}  {}\n\n",
                        s.upstream, s.delta
                    );
                    for c in &s.changes {
                        text += &format!("{}   {}\n", c.xy, c.path.display())
                    }
                } else if t.stale {
                    text += "Unavailable · inspect repair options"
                }
                self.preview = Preview::from("Worktree", &text);
            }
            Some(Target::Commit(e)) if !e.oid.is_empty() => self.load_listing(),
            Some(Target::Commit(e)) => self.job(false, move |cancel| {
                let root = e.worktree.as_deref().unwrap_or(&repo.root);
                let args = vec![
                    "file".into(),
                    e.path.clone().context("No path")?,
                    e.source.unwrap_or_else(|| ":disk".to_string()),
                ];
                let text = history::execute(root, &args, cancel)?;
                Ok(Response::Preview(Preview::from(&e.title, &text)))
            }),
            Some(Target::Bisect(cmd)) => {
                let good = self.good.clone();
                let bad = self.bad.clone();
                self.job(false,move|cancel|{
                    let report=bisect::execute(&repo.root,&[if cmd=="log"{"log"}else{"status"}.into()],cancel).unwrap_or_else(|e|e.to_string());
                    let text=format!("Good  {good}\nBad   {bad}\n\n{report}\n\nMark endpoints in History with G and B, then choose start.\nRun: 0 good · 1 bad · 125 skip · other exits pause.\nReset keeps the checkout. Cleanup removes a verified clean checkout.");
                    Ok(Response::Preview(Preview::from("Regression finder",&text)))
                });
            }
            None => {
                self.preview = Preview::from(
                    "ForkRock",
                    if self.place.tab == Tab::Changes {
                        "No matching changes.\n\n2  Inspect history\n3  Open worktrees\nF4  Synchronize branch"
                    } else {
                        "No matches"
                    },
                )
            }
        }
    }
    fn soon(&mut self) {
        self.end_brush();
        self.busy = None;
        self.preview = Preview::default();
        self.deferred = Some(Instant::now() + Duration::from_millis(75));
    }
    fn tick(&mut self) -> Result<()> {
        if self
            .pending_tab
            .is_some_and(|(_, until)| Instant::now() >= until)
        {
            self.activate_tab();
        }
        self.poll_ai()?;
        self.poll_fetch()?;
        self.poll_composer()?;
        if let Some(job) = &self.busy {
            if let Some(updates) = &job.progress
                && let Some(message) = updates.try_iter().last()
            {
                self.notice = message;
                self.dirty = true;
            }
            let result = job.rx.try_recv();
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                self.busy = None;
                if self.monitor.paused() {
                    self.monitor = Monitor::start(&self.ws);
                }
                self.dirty = true;
                match result.context("Worker stopped unexpectedly")?? {
                    Response::Compared(c, side) => self.accept_compare(c, side)?,
                    Response::Forecast(c, verb, text) => self.review_integration(c, verb, text)?,
                    Response::Branches(branches) => self.install_branches(branches),
                    Response::CommitFiles(listing) => self.show_commit_files(listing),
                    Response::Candidates(ids) => match ids.as_slice() {
                        [] => bail!("No bisect result yet"),
                        [oid] => self.inspect(vec!["show".into(), oid.clone()], 0),
                        _ => {
                            self.page(
                                "Possible first bad commits · choose a candidate",
                                &ids.join("\n"),
                            );
                            self.place.cmd = vec!["bisect".into(), "result".into()];
                        }
                    },
                    Response::Log(entries) => {
                        self.log = entries;
                        self.rows();
                        if let Some(oid) = self.place.selected_oid.take() {
                            if let Some(i)=self.rows.iter().position(|row|matches!(&row.target,Target::Commit(e) if e.oid.starts_with(&oid))){
                                self.place.item=i;
                            }else{
                                self.notice="Commit outside loaded history · :more or Space /".into();
                            }
                        }
                        self.preview_now();
                    }
                    Response::Preview(p) => {
                        self.preview = p;
                        self.place.cursor = self
                            .place
                            .cursor
                            .min(self.preview.lines.len().saturating_sub(1));
                    }
                    Response::Report(text) => {
                        self.monitor.refresh();
                        self.page("Result", &text);
                    }
                }
            }
        }
        if self.deferred.is_some_and(|t| Instant::now() >= t) {
            self.preview_now()
        }
        if self.busy.as_ref().is_some_and(|j| j.write) {
            return Ok(());
        }
        // Pin the selected path and range until the menu or command closes.
        if self.menu.is_some()
            || self
                .editor
                .as_ref()
                .is_some_and(|e| matches!(e.mode, Mode::Note | Mode::Command))
        {
            return Ok(());
        }
        let updates = self.monitor.updates().collect::<Vec<_>>();
        for update in updates {
            match update {
                Update::Active(Err(e)) => {
                    self.ws.unavailable = Some(e);
                    self.dirty = true;
                }
                Update::Active(Ok((status, trees))) => {
                    let recovered = self.ws.unavailable.is_some();
                    let had_conflicts = self.ws.status.changes.iter().any(resolve::unmerged);
                    let head = self.ws.status.oid != status.oid;
                    let changed = self.ws.status != status;
                    let list = self.ws.members != trees;
                    let modified = self.place.tab == Tab::Changes
                        && self.deferred.is_none()
                        && matches!(self.target(),Some(Target::File(ref c)) if self.stamp!=Some(file_stamp(&self.ws.repo,c)));
                    if self.ws.unavailable.take().is_some() || changed || list || modified {
                        let selected = self.target();
                        self.ws.status = status;
                        self.ws.members = trees;
                        if changed {
                            self.refresh_selection();
                        }
                        let current_key = draft_key(&self.ws);
                        if self.draft_key != current_key {
                            if self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft) {
                                // An external checkout must never retarget an open draft.
                                self.save_editor(false)?;
                            } else {
                                self.draft_key = current_key;
                            }
                        }
                        if self.place.tab == Tab::Changes || self.place.tab == Tab::Worktrees {
                            self.rows();
                            let current =
                                self.rows.iter().position(|r| match (&r.target, &selected) {
                                    (Target::File(a), Some(Target::File(b))) => a.path == b.path,
                                    (Target::Tree(a), Some(Target::Tree(b))) => a.path == b.path,
                                    _ => false,
                                });
                            if let Some(i) = current {
                                self.place.item = i
                            }
                            self.place.anchor = None;
                            self.soon();
                        } else if (head && self.place.tab == Tab::History)
                            || self.place.tab == Tab::Branches
                        {
                            self.place.selected_oid = self.current_oid();
                            self.populate()
                        }
                        if self.resolver.is_none()
                            && self.confirm.is_none()
                            && self.editor.is_none()
                            && ((recovered && self.resolving())
                                || (!had_conflicts
                                    && self.ws.status.changes.iter().any(resolve::unmerged)))
                        {
                            self.enter_resolver(0, None);
                        }
                        self.dirty = true;
                    }
                }
                Update::Other(path, summary) => {
                    self.ws.summaries.insert(path.clone(), summary);
                    if self.place.tab == Tab::Worktrees {
                        self.rows();
                        if matches!(self.target(),Some(Target::Tree(t)) if t.path==path) {
                            self.preview_now()
                        }
                        self.dirty = true;
                    }
                }
            }
        }
        Ok(())
    }

    fn open_editor(&mut self, mode: Mode, text: String) {
        if mode == Mode::Draft {
            self.prepare_composer();
        }
        self.editor = Some(Editor {
            select_all: false,
            choice: 0,
            mode,
            cursor: text.len(),
            text,
        });
    }
    fn start_ai(&mut self, args: Vec<String>, approved: String) -> Result<()> {
        ensure!(self.ai_task.is_none(), "AI already running · :stop-ai");
        let origin = self.ws.repo.clone();
        let key = draft_key(&self.ws);
        let draft = self.profile.draft.get(&key).cloned();
        self.ai_task = Some(Task::start(false, move |cancel| {
            let check_draft = || -> Result<()> {
                origin.verify()?;
                ensure!(
                    Profile::load(&origin)?.draft.get(&key) == draft.as_ref(),
                    "The saved draft changed. Reopen with c."
                );
                Ok(())
            };
            check_draft()?;
            let text = ai::generate(&origin.root, &args, &approved, cancel)?;
            check_draft()?;
            Ok(Suggestion {
                origin,
                args,
                approved,
                key,
                draft,
                text,
            })
        }));
        self.dirty = true;
        Ok(())
    }

    fn stop_ai(&mut self) -> Result<()> {
        let task = self.ai_task.as_ref().context("No active AI request")?;
        task.cancel.store(true, Ordering::Release);
        self.notice = "Stopping AI · an already sent request may be billed".into();
        Ok(())
    }

    fn poll_ai(&mut self) -> Result<()> {
        let Some(task) = &self.ai_task else {
            return Ok(());
        };
        let result = task.rx.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return Ok(());
        }
        let cancelled = task.cancel.load(Ordering::Acquire);
        self.ai_task = None;
        self.dirty = true;
        if cancelled {
            self.notice = "AI stopped · an already sent request may be billed".into();
        } else {
            // The user may be typing or inspecting a different worktree now.
            self.suggestion = Some(result.context("AI worker stopped unexpectedly")??);
        }
        Ok(())
    }

    fn current_suggestion(&self) -> Result<(&Suggestion, Profile)> {
        let s = self.suggestion.as_ref().context("No AI proposal yet")?;
        ensure!(
            s.origin == self.ws.repo && s.key == draft_key(&self.ws),
            "Return to the original checkout and branch to view this proposal"
        );
        self.ws.validate()?;
        ensure!(
            ai::preview(&self.ws.repo.root, &s.args)? == s.approved,
            "Outdated proposal. Review changes and regenerate."
        );
        let profile = Profile::load(&self.ws.repo)?;
        ensure!(
            profile.draft.get(&s.key) == s.draft.as_ref(),
            "The saved draft changed. Reopen with c."
        );
        Ok((s, profile))
    }

    fn show_suggestion(&mut self) -> Result<()> {
        let (s, _) = self.current_suggestion()?;
        let text = format!(
            "Current draft\n{}\n\nProposed message\n{}\n\n:apply-ai  Edit proposal   :append-ai  Add to draft   :drop-ai  Dismiss\nYour saved draft stays unchanged until you save the editor.",
            s.draft.as_deref().unwrap_or("(empty)"),
            s.text
        );
        self.page("Commit suggestion", &text);
        self.place.cmd = vec!["proposal".into()];
        Ok(())
    }

    fn begin_commit(&mut self) {
        if self.resolving() {
            self.enter_resolver(0, None);
            return;
        }
        if self.place.tab != Tab::Changes {
            self.tab(Tab::Changes);
        }
        self.place.focus = false;
        self.draft_key = draft_key(&self.ws);
        self.open_editor(
            Mode::Draft,
            self.profile
                .draft
                .get(&self.draft_key)
                .cloned()
                .unwrap_or_default(),
        );
    }
    fn save_editor(&mut self, submit: bool) -> Result<()> {
        if let Some(editor) = self.editor.as_ref().filter(|e| e.mode == Mode::Draft) {
            let saved = self.profile.save_draft(
                &Profile::path(&self.ws.repo)?,
                &self.draft_key,
                editor.text.clone(),
            )?;
            self.editor = None;
            self.composer = Composer::default();
            let current_key = draft_key(&self.ws);
            self.notice = if !saved {
                "Draft conflict · both texts saved, :drafts to compare"
            } else if self.draft_key != current_key {
                "Branch changed · draft saved on previous branch"
            } else {
                "Draft saved"
            }
            .into();
            self.draft_key = current_key;
            return Ok(());
        }
        let Editor { mode, text, .. } = self.editor.take().context("No active editor")?;
        if !submit {
            return Ok(());
        }
        match mode {
            Mode::BranchName => self.submit_branch_name(text.trim())?,
            Mode::Command => self.command(text.trim())?,
            Mode::Filter
                if self.place.tab == Tab::History && self.history_panel() == Panel::Files =>
            {
                self.filter_files(text)
            }
            Mode::Filter => {
                self.listing = None;
                self.place.history = Default::default();
                self.place.filter = text;
                self.place.item = 0;
                self.rows();
                self.soon();
            }
            Mode::Find => {
                self.find = text;
                self.find_next(false);
            }
            Mode::File => {
                let (file, line) = text
                    .rsplit_once("#L")
                    .and_then(|(name, n)| Some((name, n.parse::<usize>().ok()?.checked_sub(1)?)))
                    .unwrap_or((&text, 0));
                self.inspect(vec!["file".into(), file.to_owned(), ":disk".into()], line)
            }
            Mode::Note => self.review(text, "note")?,
            Mode::Search => {
                self.save(|p| p.remember(text.clone()))?;
                self.record();
                self.place = Place {
                    tab: Tab::History,
                    query: text,
                    ..Default::default()
                };
                self.populate()
            }
            Mode::Test | Mode::Once => {
                let mut args = vec![
                    "bisect".into(),
                    if mode == Mode::Test { "run" } else { "test" }.into(),
                ];
                args.extend(shell_words::split(&text)?);
                ensure!(args.len() > 2, "Choose a test program first");
                self.request(args)?
            }
            Mode::Draft => unreachable!(),
        }
        Ok(())
    }
    fn command(&mut self, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let (verb, tail) = text.split_once(' ').unwrap_or((text, ""));
        match verb {
            "goto" => self.go_to(tail)?,
            n if n.chars().all(|c| c.is_ascii_digit()) => self.go_to(n)?,
            "parent" => {
                let number = if tail.is_empty() {
                    1
                } else {
                    tail.parse::<usize>()?
                };
                ensure!(number > 0, "Parent numbering starts at 1");
                let oid = self
                    .current_oid()
                    .context("Select a commit, version or Blame row")?;
                self.inspect(vec!["show".into(), format!("{oid}^{number}")], 0);
            }
            "changes" => self.tab(Tab::Changes),
            "repos" => self.projects_menu()?,
            "branches" => self.branches_menu()?,
            "branch-list" => self.tab(Tab::Branches),
            "compare" if tail.is_empty() => self.compare_action(compare::Compare::Open)?,
            "sync" => self.sync_menu()?,
            "fetch" if tail.is_empty() => self.fetch_menu()?,
            "icons" => self.set_icons(tail)?,
            "actions" => self.context_menu()?,
            "project" if tail.starts_with("init ") || tail.starts_with("add ") => {
                let (action, path) = tail.split_once(' ').context("Specify a repository path")?;
                self.request(vec![
                    "project".into(),
                    action.into(),
                    path.trim().trim_matches(['\'', '"']).to_owned(),
                ])?
            }
            "link" if tail.is_empty() => self.page("Browser links", forkrock::links::help()),
            "projects" => self.page("Projects · :open NUMBER", &projects::list()?),
            "open" => {
                let key = tail.trim_matches(['\'', '"']);
                ensure!(!key.is_empty(), "Use :open PROJECT");
                self.request(vec!["open".into(), key.into()])?
            }
            "project" if tail.is_empty() => self.page("Project commands", projects::help()),
            "project" if tail == "tools" || tail == "list" || tail.starts_with("list ") => {
                let args = shell_words::split(tail)?;
                self.page("Projects", &projects::execute(&self.ws.repo, &args)?)
            }
            "split" => self.place.split = !self.place.split,
            "history" => self.tab(Tab::History),
            "worktrees" => self.tab(self::Tab::Worktrees),
            "graph" => self.graph(),
            "bisect" if tail.is_empty() => self.tab(Tab::Bisect),
            "help" => self.help(),
            "commit" if tail.is_empty() => self.begin_commit(),
            "ai" if tail.is_empty() => self.page("Commit suggestion", ai::help()),
            "workflow" => self.page("Commit rules", &ai::workflow(&self.ws.repo.root)?),
            "proposal" => self.show_suggestion()?,
            "stop-ai" => self.stop_ai()?,
            "drop-ai" => {
                self.suggestion = None;
                if self.place.cmd == ["proposal"] {
                    self.restore(true)?;
                }
            }
            "apply-ai" | "append-ai" | "ai-title" | "ai-body" => {
                let (s, profile) = self.current_suggestion()?;
                let old = s.draft.as_deref().unwrap_or("");
                let sections = |text: &str| -> (String, String) {
                    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
                    (first.to_owned(), rest.trim_start_matches('\n').to_owned())
                };
                let text = match (&s.draft, verb) {
                    (_, "ai-title") => format!("{}\n\n{}", sections(&s.text).0, sections(old).1)
                        .trim_end()
                        .to_owned(),
                    (_, "ai-body") => {
                        let body = sections(&s.text).1;
                        ensure!(!body.is_empty(), "No proposed body");
                        format!("{}\n\n{body}", sections(old).0)
                    }
                    (Some(old), "append-ai") if !old.is_empty() => format!("{old}\n\n{}", s.text),
                    _ => s.text.clone(),
                };
                self.draft_key = s.key.clone();
                self.profile = profile;
                self.open_editor(Mode::Draft, text);
            }
            "search" => {
                self.open_editor(Mode::Search, tail.to_owned());
                if !tail.is_empty() {
                    self.save_editor(true)?
                }
            }
            "save" => {
                ensure!(!tail.is_empty(), "Use :save NAME");
                let q = self.place.query.clone();
                self.save(|p| {
                    p.queries.insert(tail.into(), q);
                })?;
            }
            "load" => {
                let q = self
                    .profile
                    .queries
                    .get(tail)
                    .context("Unknown search name")?
                    .clone();
                self.open_editor(Mode::Search, q);
                self.save_editor(true)?
            }
            "queries" => self.page(
                "Named and recent queries",
                &format!(
                    "{:#?}\n{}",
                    self.profile.queries,
                    self.profile.recent.join("\n")
                ),
            ),
            "clear-searches" => self.save(|p| {
                p.queries.clear();
                p.recent.clear();
            })?,
            "privacy" => self.save(|p| {
                p.no_history = !p.no_history;
                if p.no_history {
                    p.recent.clear();
                }
            })?,
            "theme" => self.save(|p| p.light = !p.light)?,
            "map" | "unmap" => {
                let mut keys = tail.split_whitespace();
                let key = keys
                    .next()
                    .context("Use :map KEY ACTION-KEY or :unmap KEY")?;
                ensure!(
                    key.chars().count() == 1 && !":?q".contains(key),
                    "Choose one key. Keep :, ? and q available."
                );
                let to = if verb == "map" {
                    Some(
                        keys.next()
                            .filter(|s| s.chars().count() == 1)
                            .context("Choose one action key")?,
                    )
                } else {
                    None
                };
                ensure!(keys.next().is_none(), "Expected a single key");
                self.save(|p| {
                    if let Some(action) = to {
                        p.keys.insert(key.into(), action.into());
                    } else {
                        p.keys.remove(key);
                    }
                })?;
            }
            "keys" => self.page(
                "Normal mode · :map KEY ACTION-KEY · :unmap KEY",
                &format!("{:#?}", self.profile.keys),
            ),
            "more" => {
                ensure!(
                    self.place.tab == Tab::History && self.place.query.is_empty(),
                    "Use :more in History"
                );
                self.place.history_limit = self.place.history_limit.max(1000).saturating_add(1000);
                self.populate();
            }
            "layout" if tail == "reset" => {
                self.place.zoom = false;
                self.set_width(38);
                self.store_width()?;
            }
            "refresh" => {
                self.monitor.refresh();
                self.populate()
            }
            "drafts" => self.page(
                "Drafts · recovery",
                &format!("{:#?}\n{:#?}", self.profile.draft, self.profile.conflicts),
            ),
            "review" => self.review(tail.into(), "reviewed")?,
            "reject" => self.review(tail.into(), "rejected")?,
            "note" => self.open_editor(Mode::Note, tail.into()),
            "notes" => self.notes(tail)?,
            "export-notes" => self.export_notes(tail)?,
            "since" => self.since_review()?,
            "jump-note" => self.jump_note(tail)?,
            "next-review" => self.next_review(false)?,
            "prev-review" => self.next_review(true)?,
            "alias" | "pin" => {
                let Some(Target::Tree(t)) = self.target() else {
                    bail!("Select a worktree")
                };
                self.save(|p| {
                    if verb == "alias" {
                        if tail.is_empty() {
                            p.known.remove(&t.path);
                        } else {
                            p.known.insert(t.path, tail.into());
                        }
                    } else if !p.pinned.remove(&t.path) {
                        p.pinned.insert(t.path);
                    }
                })?;
                self.rows();
            }
            "bisect" if tail == "result" => self.result(),
            "quit" | "q" => self.quit = true,
            _ => {
                let mut args = if verb == "groups" {
                    vec!["groups".into(), tail.into()]
                } else {
                    shell_words::split(text)?
                };
                if verb == "op" {
                    args.remove(0);
                }
                ensure!(!args.is_empty(), "Empty action");
                if (verb != "op" && crate::history_command(&args))
                    || (verb == "bisect" && matches!(tail, "status" | "log"))
                {
                    self.inspect(args, 0)
                } else if crate::read_op(&args[0]) {
                    let root = self.ws.repo.root.clone();
                    self.job(false, move |_| {
                        Ok(Response::Report(ops::execute(&root, &args)?))
                    })
                } else {
                    self.request(args)?;
                }
            }
        }
        Ok(())
    }
    fn selection(&self) -> (usize, usize) {
        let end = self
            .place
            .cursor
            .min(self.preview.lines.len().saturating_sub(1));
        let start = self
            .place
            .anchor
            .unwrap_or(end)
            .min(self.preview.lines.len().saturating_sub(1));
        (start.min(end), start.max(end))
    }
    fn selected_action(&mut self, verb: &str) -> Result<()> {
        let Some(Target::File(c)) = self.target() else {
            bail!("Select a change")
        };
        let path = c
            .path
            .to_str()
            .context("Non-UTF-8 path · use Git for this action")?
            .to_string();
        let mut args = vec![verb.into(), path];
        selection::include_rename(&mut args, &c)?;
        if self.place.focus {
            ensure!(c.old.is_none(), "Use a full file operation for a rename");
            ensure!(
                matches!(
                    (verb, self.place.layer),
                    ("stage" | "discard", Layer::Disk) | ("unstage", Layer::Index)
                ),
                "Choose the correct side with d first"
            );
            ensure!(
                self.preview.lines
                    == Preview::from("", &self.ws.repo.diff(&c, self.place.layer)?).lines,
                "Stale diff. Refresh first."
            );
            let (index, lines) = self.patch_range()?;
            args.push(index.to_string());
            if let Some((start, end)) = lines {
                ensure!(verb != "discard", "Discard needs a whole hunk");
                args[0] = format!("{verb}-lines");
                args.push(start.to_string());
                args.push(end.to_string());
            } else {
                args[0] = format!("{verb}-hunk")
            }
        }
        self.request(args)
    }
    fn request(&mut self, mut args: Vec<String>) -> Result<()> {
        self.navigation = Default::default();
        if args[0] == "ai" {
            ensure!(self.ai_task.is_none(), "AI already running · :stop-ai");
            ensure!(
                self.suggestion.is_none(),
                "Review :proposal or dismiss it with :drop-ai first"
            );
        }
        self.ws.validate()?;
        if args.len() == 4 && args[0] == "bisect" && args[1] == "start" {
            let (good, bad) = bisect::endpoints(&self.ws.repo.root, &args[2], &args[3])?;
            args[2] = good;
            args[3] = bad;
        }
        let preview = crate::preview(&self.ws.repo, &args)?;
        let keys = if args[0] == "open" {
            "Enter or Y (Н)"
        } else {
            "Y"
        };
        self.confirm = Some(Confirmation {
            message: clean(&format!(
                "{}\n\n{preview}\n\nConfirm with {keys}. Esc returns without writing.",
                args[0]
            )),
            args,
            preview,
            scroll: 0,
        });
        Ok(())
    }
    fn confirmed(&mut self, screen: &mut Screen) -> Result<()> {
        let confirmation = self.confirm.take().context("No action")?;
        if self.resolver.is_some() {
            return self.confirmed_resolution(screen, confirmation);
        }
        self.ws.validate()?;
        let args = confirmation.args;
        if matches!(args[0].as_str(), "ff" | "merge" | "rebase" | "squash")
            && let Some(c) = &self.place.comparison
            && args.get(1) == Some(&c.other)
        {
            self.check_remote_branch(&c.reference)?;
            c.validate(&self.ws.repo.root, &AtomicBool::new(false))?;
        }
        ensure!(
            crate::preview(&self.ws.repo, &args)? == confirmation.preview,
            "State changed. Review again."
        );
        let repo = self.ws.repo.clone();
        if args[0] == "fetch"
            && let navigation::Pending::EnableFetch(source) = &self.navigation
        {
            let source = source.clone();
            self.navigation = Default::default();
            self.approve_fetch(source)?;
        } else if args[0] == "image" {
            let report = screen
                .suspend(|| forkrock::media::display(&repo, &args[1..], &confirmation.preview))?;
            self.page("Image", &report);
        } else if args[0] == "link" {
            let report = forkrock::links::execute(&repo, &args[1..], &confirmation.preview)?;
            self.page("Browser", &report);
        } else if args[0] == "open" {
            let target = projects::resolve(&args[1])?;
            ensure!(
                crate::open_preview(&target) == confirmation.preview,
                "Project changed. Review again."
            );
            self.switch(target)?;
        } else if args[0] == "project" {
            let result = screen.suspend(|| projects::execute(&repo, &args[1..]));
            self.monitor.refresh();
            let report = result?;
            if self.editor.is_some() {
                self.notice = report;
            } else {
                self.page("Project", &report);
            }
            self.after_navigation(&args, true)?;
        } else if args[0] == "ai" {
            self.start_ai(args[1..].to_vec(), confirmation.preview)?;
        } else if args[0] == "bisect" {
            if args.get(1).is_some_and(|s| s == "cleanup") {
                self.monitor.pause();
            }
            let (tx, rx) = mpsc::channel();
            self.job(true, move |cancel| {
                Ok(Response::Report(bisect::execute_with_progress(
                    &repo.root,
                    &args[1..],
                    cancel,
                    |n, id| {
                        let _ = tx.send(format!("Testing #{n} · {} · Esc to stop", short_id(id)));
                    },
                )?))
            });
            if let Some(job) = &mut self.busy {
                job.progress = Some(rx);
            }
        } else {
            if matches!(args[0].as_str(), "wt-remove" | "wt-move" | "wt-repair") {
                self.monitor.pause();
            }
            let report = screen.suspend(|| ops::execute(&repo.root, &args));
            if self.monitor.paused() {
                self.monitor = Monitor::start(&self.ws);
            }
            self.monitor.refresh();
            if report.is_ok() && args[0] == "commit" {
                let key = self.draft_key.clone();
                self.save(|p| {
                    if p.draft.get(&key) == args.get(1) {
                        p.draft.remove(&key);
                    }
                })?;
            }
            self.place.anchor = None;
            if report.is_err() {
                self.after_navigation(&args, false)?;
            }
            let report = report?;
            if self.place.tab == Tab::Changes
                && matches!(
                    args[0].as_str(),
                    "stage"
                        | "unstage"
                        | "stage-hunk"
                        | "unstage-hunk"
                        | "stage-lines"
                        | "unstage-lines"
                )
            {
                self.notice = report;
                self.reload_navigation()?;
                self.populate();
                return Ok(());
            }
            self.page("Operation", &report);
            self.after_navigation(&args, true)?;
        }
        Ok(())
    }
    fn inspect(&mut self, args: Vec<String>, cursor: usize) {
        let title = shell_words::join(&args);
        self.page(&title, "Loading…");
        self.place.cmd = args.clone();
        self.place.cursor = cursor;
        let repo = self.ws.repo.clone();
        self.job(false, move |cancel| {
            let text = if args[0] == "bisect" {
                bisect::execute(&repo.root, &args[1..], cancel)?
            } else {
                history::execute(&repo.root, &args, cancel)?
            };
            Ok(Response::Preview(Preview::from(&title, &text)))
        })
    }
    fn result(&mut self) {
        let root = self.ws.repo.root.clone();
        self.deferred = None;
        self.job(false, move |_| {
            Ok(Response::Candidates(bisect::result_oids(&root)?))
        })
    }
    fn file(&mut self, verb: &str) -> Result<()> {
        let (path, source, line) = if self.place.tab == Tab::History
            && self.history_panel() != Panel::Commits
            && self.history_has_files()
        {
            ensure!(
                verb != "lines",
                "Open the file before selecting a line range"
            );
            let file = self.selected_commit_file().context("Select a file first")?;
            (file.path.clone(), file.source().into(), 0)
        } else if self.place.tab == Tab::Page
            && self.place.cmd.first().is_some_and(|s| s == "patch")
        {
            ensure!(
                verb != "lines",
                "Open the file before selecting a line range"
            );
            (self.place.cmd[3].clone(), self.place.cmd[2].clone(), 0)
        } else if self.place.tab == Tab::Page {
            let cmd = &self.place.cmd;
            ensure!(
                cmd.first()
                    .is_some_and(|c| matches!(c.as_str(), "file" | "blame" | "versions" | "lines")),
                "Open a file with Space p first"
            );
            (
                cmd[1].clone(),
                cmd.get(if cmd[0] == "lines" { 4 } else { 2 })
                    .filter(|s| !s.starts_with('-'))
                    .cloned()
                    .unwrap_or_else(|| {
                        if cmd[0] == "versions" {
                            "HEAD".into()
                        } else {
                            ":disk".into()
                        }
                    }),
                self.place.cursor,
            )
        } else {
            match self.target() {
                Some(Target::File(c)) => (
                    c.path.to_str().context("Unsupported name")?.into(),
                    if self.place.layer == Layer::Index {
                        ":index"
                    } else {
                        ":disk"
                    }
                    .into(),
                    0,
                ),
                Some(Target::Commit(e)) => {
                    ensure!(
                        e.worktree.as_ref().is_none_or(|p| *p == self.ws.repo.root),
                        "Switch to the matching worktree first"
                    );
                    (
                        e.path.context("Select a file match")?,
                        e.source.unwrap_or_else(|| e.oid.clone()),
                        e.line.unwrap_or(1).saturating_sub(1),
                    )
                }
                _ => bail!("Select a file"),
            }
        };
        let mut args = vec![verb.into(), path];
        if verb == "lines" {
            let (a, b) = self.selection();
            args.extend([(a + 1).to_string(), (b + 1).to_string()]);
        }
        args.push(
            if verb == "versions" && matches!(source.as_str(), ":disk" | ":index") {
                "HEAD".into()
            } else {
                source
            },
        );
        self.inspect(
            args,
            if matches!(verb, "versions" | "lines") {
                0
            } else {
                line
            },
        );
        Ok(())
    }
    fn go_to(&mut self, n: &str) -> Result<()> {
        let line: usize = n.parse()?;
        ensure!(
            line > 0 && line <= self.preview.lines.len(),
            "Line outside the current view"
        );
        self.place.focus = true;
        self.place.cursor = line - 1;
        Ok(())
    }
    fn current_oid(&self) -> Option<String> {
        if self.place.tab == Tab::Page {
            match self.place.cmd.first()?.as_str() {
                "show" => self.preview.lines.first()?.split_whitespace().next(),
                "patch" => self.place.cmd.get(1).map(String::as_str),
                "versions" | "blame" | "lines" => self
                    .preview
                    .lines
                    .get(self.place.cursor)?
                    .split_whitespace()
                    .next(),
                _ => None,
            }
            .filter(|s| (7..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned)
        } else if let Some(Target::Commit(e)) = self.target()
            && !e.oid.is_empty()
        {
            Some(e.oid)
        } else {
            None
        }
    }
    fn graph(&mut self) {
        let selected = self.current_oid();
        if self.place.tab != Tab::History || self.place.history.pair.is_some() {
            self.record();
            self.place = Place {
                tab: Tab::History,
                ..Default::default()
            };
        }
        self.place.selected_oid = selected;
        self.place.graph = !self.place.graph;
        self.populate();
    }
    fn mark(&mut self, good: bool) -> Result<()> {
        let Some(Target::Commit(e)) = self.target() else {
            bail!("Select a revision from History")
        };
        ensure!(!e.oid.is_empty(), "Select a commit");
        if good {
            self.good = e.oid
        } else {
            self.bad = e.oid
        }
        self.notice = format!(
            "Good {}   Bad {}   ·  Actions → Bisect  4",
            short_id(&self.good),
            short_id(&self.bad)
        );
        Ok(())
    }
    fn bisect(&mut self, action: &str) -> Result<()> {
        let args = vec!["bisect".to_string(), action.into()];
        match action {
            "result" => self.result(),
            "log" | "status" => self.inspect(args, 0),
            "start" => {
                ensure!(
                    !self.good.is_empty() && !self.bad.is_empty(),
                    "Mark good (G) and bad (B) in History or :bisect start GOOD BAD"
                );
                self.request(vec![
                    "bisect".into(),
                    "start".into(),
                    self.good.clone(),
                    self.bad.clone(),
                ])?
            }
            "run" => self.open_editor(Mode::Test, String::new()),
            "test" => self.open_editor(Mode::Once, String::new()),
            _ => self.request(args)?,
        }
        Ok(())
    }
    fn enter(&mut self) -> Result<()> {
        if self.place.comparison.is_some() {
            return self.compare_menu();
        }
        if self.place.tab == Tab::Page {
            let line = self
                .preview
                .lines
                .get(self.place.cursor)
                .context("No selected line")?;
            let oid = line.split_whitespace().next().unwrap_or("");
            ensure!(
                (7..=64).contains(&oid.len()) && oid.bytes().all(|b| b.is_ascii_hexdigit()),
                "No commit on this line"
            );
            if self.place.cmd == ["bisect", "result"] {
                let query = format!("rev:{oid}");
                self.record();
                self.place = Place {
                    tab: Tab::History,
                    query,
                    ..Default::default()
                };
                self.populate();
            } else {
                self.inspect(vec!["show".into(), oid.into()], 0);
            }
        } else {
            match self.target() {
                Some(Target::Branch(_)) => self.branch_actions()?,
                Some(Target::Tree(t)) => self.switch(self.ws.resolve(&t)?)?,
                Some(Target::Bisect(cmd)) => self.bisect(cmd)?,
                _ if self.place.tab == Tab::History && self.history_panel() == Panel::Files => {
                    self.focus_history(Panel::Patch)
                }
                _ if self.place.tab == Tab::History
                    && self.history_panel() == Panel::Patch
                    && self.history_has_files() =>
                {
                    self.file("file")?
                }
                Some(Target::Commit(e)) if e.path.is_some() => self.file("file")?,
                Some(Target::Commit(e)) if !e.oid.is_empty() => self.focus_history(Panel::Files),
                _ => self.place.focus = true,
            }
        }
        Ok(())
    }
    fn help(&mut self) {
        let text = format!(
            "{}\n{}\n\n1 Changes   2 History   F6 Branches   3 Worktrees\nj/k move · Ctrl+O back · Ctrl+I or Space → forward · Tab focus\nCtrl+W < > width, z zoom, = reset · Space w/W trees/previous\nSpace p file[#L42] · Space b blame · Space h versions · Space l line history\nSpace g graph · Space / global search · / filter or find · n/N next/previous\n:42 go to line · :parent N · :more · D split diff\ns stage · u unstage · d layer · v select lines · ]c/[c hunks · r reviewed\nF2 projects · F3 switch · F4 sync · F5 fetch · F6 branches · F7 compare · F9 or Space m menu · ; actions · :icons nerd|plain\np toggle line · x pick file / hunk / lines · X toggle listed files · m selection mode\nc draft · Ctrl+S creates a local commit · :note · :notes · :reject · :drafts\n:theme · :mouse · :pin · :alias NAME · :save NAME · :load NAME · :queries\n:projects · :open KEY · :keys · :map KEY ACTION-KEY · :unmap KEY\n:since · ]r/[r review notes · Space a AI · :workflow\n:stop-ai stop · Space c or :proposal compare · :apply-ai edit · :drop-ai dismiss\nHistory: Tab commits/files/diff · Enter open · Ctrl+O back · G good · B bad · Actions → Bisect (4) → start · :bisect run PROGRAM [ARGS]\nEnter a command with : · use quotes around paths containing spaces\n\n{}\n{}\n\n{}\n\n{}",
            self.ws.repo.root.display(),
            self.ws.repo.common.display(),
            crate::HISTORY_HELP,
            ops::help(),
            projects::help(),
            ai::help()
        );
        self.page("ForkRock · help", &text)
    }

    fn step(&mut self, delta: isize) {
        if self.place.tab == Tab::History && !self.place.focus {
            if self.history_panel() == Panel::Files {
                self.step_file(delta);
            } else {
                self.select_commit(
                    self.place
                        .item
                        .saturating_add_signed(delta)
                        .min(self.rows.len().saturating_sub(1)),
                    false,
                );
            }
            return;
        }
        if !self.place.focus {
            self.place.selected_oid = None;
        }
        if self.place.focus {
            self.place.cursor = self
                .place
                .cursor
                .saturating_add_signed(delta)
                .min(self.preview.lines.len().saturating_sub(1));
        } else if !self.rows.is_empty() {
            let index = self
                .place
                .item
                .saturating_add_signed(delta)
                .min(self.rows.len() - 1);
            if self.place.item != index {
                self.place.item = index;
                self.default_layer();
                self.place.top = 0;
                self.place.cursor = 0;
                self.place.horizontal = 0;
                self.place.anchor = None;
                self.soon();
            }
        }
    }
    fn find_next(&mut self, prev: bool) {
        let n = self.preview.lines.len();
        let needle = self.find.to_lowercase();
        if let Some(i) = (1..=n)
            .map(|d| (self.place.cursor + if prev { n - d } else { d }) % n)
            .find(|&i| self.preview.lines[i].to_lowercase().contains(&needle))
        {
            self.place.cursor = i;
        } else {
            self.notice = "No matches".into()
        }
    }
    fn hunk(&mut self, prev: bool) {
        let matches = self
            .preview
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("@@ "))
            .map(|(i, _)| i);
        let hit = if prev {
            matches.rev().find(|&i| i < self.place.cursor)
        } else {
            matches.into_iter().find(|&i| i > self.place.cursor)
        };
        if let Some(i) = hit {
            self.place.focus = true;
            self.place.cursor = i
        }
    }
    fn cancel(&mut self) {
        if let Some(task) = &self.busy {
            task.cancel.store(true, Ordering::Release);
            if task.write {
                self.notice = "Stopping · waiting for the active operation".into()
            } else {
                self.busy = None;
                self.notice = "Cancelled · results incomplete".into()
            }
        }
    }
    fn key(&mut self, screen: &mut Screen, mut k: KeyEvent) -> Result<()> {
        self.end_brush();
        use KeyCode::*;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if k.kind == KeyEventKind::Release {
            return Ok(());
        }
        if self.busy.as_ref().is_some_and(|job| job.write) {
            if k.code == Esc || ctrl && k.code == Char('c') {
                self.cancel()
            }
            return Ok(());
        }
        if let Some(prompt) = &mut self.confirm {
            match k.code {
                _ if prompt.accepts(k) && self.areas.prompt.width > 0 => self.confirmed(screen)?,
                Esc | Char('n') => return self.action(Action::Cancel),
                Up | Char('k') => prompt.scroll = prompt.scroll.saturating_sub(1),
                Down | Char('j') => prompt.scroll = prompt.scroll.saturating_add(1),
                _ => {}
            }
            return Ok(());
        }
        if self.resolver.is_some() {
            if ctrl && k.code == Char('c') {
                self.quit = true;
                return Ok(());
            }
            if !ctrl && k.kind == KeyEventKind::Press {
                self.resolution_key(k.code)?;
            }
            return Ok(());
        }
        if self.menu.is_some() {
            return self.menu_key(k);
        }
        if k.code == F(9) && k.kind == KeyEventKind::Press {
            self.activate_tab();
            return self.open_bar(if self.editor.is_some() {
                menubar::Section::Edit
            } else {
                menubar::Section::File
            });
        }
        if self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft) {
            match k.code {
                Char('s') if ctrl && k.kind == KeyEventKind::Press => {
                    return self.submit_draft(screen);
                }
                PageDown => {
                    self.composer.scroll = self.composer.scroll.saturating_add(5);
                    return Ok(());
                }
                PageUp => {
                    self.composer.scroll = self.composer.scroll.saturating_sub(5);
                    return Ok(());
                }
                _ => {}
            }
        }
        if let Some(e) = &mut self.editor {
            match k.code {
                Tab if e.mode == Mode::Command => e.complete(),
                Down | Up if e.mode == Mode::Command => {
                    let len = e.choices().len().max(1);
                    e.choice = (e.choice + if k.code == Down { 1 } else { len - 1 }) % len;
                }
                Esc => self.save_editor(false)?,
                Enter if e.mode == Mode::Draft => e.insert("\n"),
                Enter => {
                    if e.mode == Mode::Command && e.text == "mouse" {
                        self.editor = None;
                        screen.capture(!screen.mouse)?
                    } else {
                        self.save_editor(true)?
                    }
                }
                _ => {
                    e.choice = 0;
                    e.edit(k.code, ctrl)
                }
            }
            return Ok(());
        }
        if ctrl && k.code == Char('c') {
            if self.busy.is_some() {
                self.cancel()
            } else if self.ai_task.is_some() {
                self.stop_ai()?
            } else {
                self.quit = true
            }
            return Ok(());
        }
        if !ctrl
            && self.prefix.is_none()
            && let Char(c) = k.code
            && let Some(mapped) = self
                .profile
                .keys
                .get(&c.to_string())
                .and_then(|s| s.chars().next())
        {
            k.code = Char(mapped);
        }
        self.notice.clear();
        if k.code == Esc {
            if self.pending_tab.take().is_some() || self.count > 0 {
                self.count = 0;
                return Ok(());
            }
            if let Some(width) = self.drag.take() {
                self.set_width(width)
            } else if self.prefix.take().is_some() || self.place.anchor.take().is_some() {
            } else if self.busy.is_some() {
                self.cancel()
            } else if self.ai_task.is_some() {
                self.stop_ai()?
            } else if self.place.zoom {
                self.place.zoom = false
            } else if self.history_back() {
                return Ok(());
            } else if self.place.tab == self::Tab::History && self.place.history.anchor.is_some() {
                self.select_commit(self.place.item, false);
            } else if self.place.focus && self.place.tab != self::Tab::Page {
                self.place.focus = false
            } else {
                self.restore(true)?
            }
            return Ok(());
        }
        if !ctrl
            && self.prefix.is_none()
            && let Char(c @ '0'..='9') = k.code
            && self.digit(c, Instant::now())
        {
            return Ok(());
        }
        self.activate_tab();
        if let Some(prefix) = self.prefix.take() {
            match (prefix, k.code) {
                (' ', Char('m')) => self.open_bar(menubar::Section::File)?,
                (' ', Char('w')) => self.tab(self::Tab::Worktrees),
                (' ', Char('W')) => self.switch(
                    self.previous
                        .as_ref()
                        .context("No previous checkout")?
                        .repo
                        .clone(),
                )?,
                (' ', Char('/')) => self.open_editor(Mode::Search, self.place.query.clone()),
                (' ', Char('p')) => self.open_editor(Mode::File, String::new()),
                (' ', Char('b')) => {
                    self.file(if self.place.cmd.first().is_some_and(|s| s == "blame") {
                        "file"
                    } else {
                        "blame"
                    })?
                }
                (' ', Char('h')) => self.file("versions")?,
                (' ', Char('l')) => self.file("lines")?,
                (' ', Char('g')) => self.graph(),
                (' ', Char('c'))
                    if self.suggestion.as_ref().is_some_and(|s| {
                        s.origin == self.ws.repo && s.key == draft_key(&self.ws)
                    }) =>
                {
                    self.show_suggestion()?
                }
                (' ', Char('c')) => self.begin_commit(),
                (' ', Char('a' | 'A')) => self.open_editor(Mode::Command, "ai ".into()),
                (' ', Right) => self.restore(false)?,
                ('w', Char('h' | 'j' | 'k' | 'l')) => {
                    self.place.focus =
                        matches!(k.code, Char('j' | 'l')) || self.place.tab == self::Tab::Page
                }
                ('w', Char('z')) => self.place.zoom = !self.place.zoom,
                ('w', Char('<' | '>' | '=')) => {
                    let width = match k.code {
                        Char('<') => self.width().saturating_sub(5),
                        Char('>') => self.width() + 5,
                        _ => 38,
                    };
                    self.set_width(width);
                    self.store_width()?;
                }
                ('g', Char('g')) => self.step(-isize::MAX),
                ('[' | ']', Char('c')) => self.hunk(prefix == '['),
                ('[' | ']', Char('r')) => self.next_review(prefix == '[')?,
                _ => self.notice = "Unknown combination · ? help".into(),
            }
            return Ok(());
        }
        if ctrl {
            match k.code {
                Char('w') => self.prefix = Some('w'),
                Char('o') => {
                    if !self.history_back() {
                        self.restore(true)?;
                    }
                }
                Char('i') => self.restore(false)?,
                Char('r')
                    if self
                        .place
                        .cmd
                        .first()
                        .is_some_and(|s| s == "branch-compare") =>
                {
                    self.start_compare(self.place.cmd[1].clone(), compare::View::Overview)?;
                }
                Char('r') => {
                    if self.place.tab == self::Tab::Changes {
                        self.refresh_line_picks();
                    }
                    self.populate();
                    self.monitor.refresh()
                }
                _ => {}
            }
            return Ok(());
        }
        let count = std::mem::take(&mut self.count).max(1) as isize;
        if self.place.tab == self::Tab::History && self.history_key(k, count)? {
            return Ok(());
        }
        match k.code {
            Char('q') => self.quit = true,
            F(2) => self.projects_menu()?,
            F(3) => self.branches_menu()?,
            F(6) => self.tab(self::Tab::Branches),
            F(7) => self.compare_action(compare::Compare::Open)?,
            Char('n' | 's' | 'H' | 'C') if self.place.tab == self::Tab::Branches => {
                self.branch_key(k.code)?
            }
            F(4) => self.sync_menu()?,
            F(5) => self.fetch_menu()?,
            F(10) | Char(';') => self.context_menu()?,
            Char('m') if self.place.tab == self::Tab::Changes => self.change_mode(),
            Char('x') if self.place.tab == self::Tab::Changes => self.pick_current()?,
            Char('p')
                if self.place.tab == self::Tab::Changes
                    && self.place.focus
                    && !self.choices.index =>
            {
                self.toggle_line()?
            }
            Char('X') if self.place.tab == self::Tab::Changes => self.pick_list()?,
            Char('?') => self.help(),
            Char(' ') => self.prefix = Some(' '),
            Char(':') => self.open_editor(Mode::Command, String::new()),
            Char('/') => self.action(Action::Filter)?,
            Char('N' | 'n') => self.find_next(k.code == Char('N')),
            Tab | BackTab => {
                if self.place.tab != self::Tab::Page {
                    self.place.focus = !self.place.focus;
                    self.place.anchor = None;
                }
            }
            Char('j') | Down => self.step(count),
            Char('k') | Up => self.step(-count),
            PageDown => self.step(15),
            PageUp => self.step(-15),
            End => self.step(isize::MAX),
            Home => self.step(-isize::MAX),
            Char('h') | Left => {
                if self.place.focus {
                    self.place.horizontal = self.place.horizontal.saturating_sub(5)
                } else {
                    self.restore(true)?
                }
            }
            Char('l') | Right => {
                if self.place.focus {
                    self.place.horizontal = self.place.horizontal.saturating_add(5)
                } else {
                    self.place.focus = true
                }
            }
            Enter => self.enter()?,
            Char('g') if self.place.tab == self::Tab::History => self.graph(),
            Char('G' | 'B') if self.place.tab == self::Tab::History => {
                self.mark(k.code == Char('G'))?
            }
            Char('g' | 'b' | 's' | 't' | 'R' | 'o') if self.place.tab == self::Tab::Bisect => {
                match k.code {
                    Char('o') => self.result(),
                    _ => self.bisect(match k.code {
                        Char('g') => "good",
                        Char('b') => "bad",
                        Char('s') => "skip",
                        Char('t') => "test",
                        _ => "run",
                    })?,
                }
            }
            Char('G') => self.step(isize::MAX),
            Char(c @ ('0' | '$' | 'w' | 'b')) if self.place.focus => self.text_motion(c),
            Char('y') if self.place.focus => self.copy_lines()?,
            Char(c @ ('g' | '[' | ']')) => self.prefix = Some(c),
            Char('c') => self.begin_commit(),
            Char('D') => self.place.split = !self.place.split,
            Char('d') if self.place.tab == self::Tab::Changes => self.next_layer(),
            Char('s') => self.selected_action("stage")?,
            Char('u') => self.selected_action("unstage")?,
            Char('r') => self.review(String::new(), "reviewed")?,
            Char('v' | 'V') => {
                self.place.focus = true;
                if self.place.anchor.take().is_none() {
                    self.place.anchor = Some(self.place.cursor);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn mouse(&mut self, m: event::MouseEvent) -> Result<()> {
        use MouseEventKind::*;
        if self.resolver.is_some() && self.confirm.is_none() {
            return self.resolution_mouse(m);
        }
        if self.busy.as_ref().is_some_and(|j| j.write) {
            return Ok(());
        }
        if self.menu.is_some() {
            return self.menu_mouse(m);
        }
        if let Some(prompt) = &mut self.confirm {
            match m.kind {
                ScrollDown => prompt.scroll = prompt.scroll.saturating_add(3),
                ScrollUp => prompt.scroll = prompt.scroll.saturating_sub(3),
                _ => {}
            }
            return Ok(());
        }
        let pos = Position::new(m.column, m.row);
        if m.kind == Down(MouseButton::Left)
            && self.editor.is_some()
            && let Some((_, Action::Bar(section))) = self
                .areas
                .buttons
                .iter()
                .find(|(rect, _)| rect.contains(pos))
        {
            return self.open_bar(*section);
        }
        if matches!(m.kind, Down(MouseButton::Left))
            && self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft)
            && (self.areas.list.contains(pos)
                || m.row <= self.areas.tabs.y
                || (m.row == self.areas.tabs.bottom()
                    && self.areas.list.width > 0
                    && m.column <= self.areas.list.right()))
        {
            self.save_editor(false)?;
        }
        if let Some(editor) = &mut self.editor
            && editor.mode == Mode::Draft
        {
            let field = self.areas.draft_field;
            match m.kind {
                ScrollDown => self.composer.scroll = self.composer.scroll.saturating_add(3),
                ScrollUp => self.composer.scroll = self.composer.scroll.saturating_sub(3),
                Down(MouseButton::Left) if field.contains(Position::new(m.column, m.row)) => {
                    editor.select_all = false;
                    let line = self.areas.draft_first + (m.row - field.y) as usize;
                    let mut start = 0;
                    for _ in 0..line.min(editor.text.matches('\n').count().max(2)) {
                        if let Some(i) = editor.text[start..].find('\n') {
                            start += i + 1
                        } else {
                            editor.text.push('\n');
                            start = editor.text.len()
                        }
                    }
                    let mut col = m.column.saturating_sub(field.x + 1) as usize;
                    editor.cursor = start;
                    for c in editor.text[start..].chars().take_while(|c| *c != '\n') {
                        let width = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                        if col < width {
                            break;
                        }
                        col -= width;
                        editor.cursor += c.len_utf8();
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        if let Some(e) = &mut self.editor
            && matches!(m.kind, Down(MouseButton::Left))
            && self.areas.choices.contains(Position::new(m.column, m.row))
        {
            e.choice = self.areas.first_choice + usize::from(m.row - self.areas.choices.y);
            e.complete();
            return Ok(());
        }
        if self.editor.is_some() {
            return Ok(());
        }
        let (x, y) = (m.column, m.row);
        let pos = Position::new(x, y);
        if self.drag.is_some() {
            if matches!(m.kind, Drag(_)) {
                self.set_width(
                    (u32::from(x) * 100 / u32::from(self.areas.tabs.width.max(1))) as u16,
                );
            } else if matches!(m.kind, Up(_)) {
                self.drag = None;
                self.store_width()?;
            } else if matches!(m.kind, Down(_)) {
                self.drag = None
            }
            return Ok(());
        }
        if self.line_mouse(m)? {
            return Ok(());
        }
        if self.place.tab == Tab::History && self.history_mouse(m, pos)? {
            return Ok(());
        }
        if matches!(m.kind, Down(MouseButton::Left)) {
            if let Some((_, action)) = self
                .areas
                .buttons
                .iter()
                .rev()
                .find(|(rect, _)| rect.contains(pos))
            {
                return self.action(action.clone());
            }
            if self.areas.divider.is_some_and(|d| d == x || d == x + 1) {
                self.drag = Some(self.width());
                return Ok(());
            }
            let double = self.last_click.take().is_some_and(|(t, a, b)| {
                a == x && b == y && t.elapsed() < Duration::from_millis(380)
            });
            if !double {
                self.last_click = Some((Instant::now(), x, y))
            }
            if self.areas.list.contains(pos) {
                let item = (y - self.areas.list.y) as usize + self.areas.top;
                if item < self.rows.len() {
                    self.place.focus = false;
                    self.place.anchor = None;
                    if item != self.place.item {
                        self.step(item as isize - self.place.item as isize)
                    }
                    if self.place.tab == Tab::Changes && x < self.areas.list.x + 4 {
                        if !double {
                            self.pick_current()?;
                        }
                        return Ok(());
                    }
                    if double {
                        self.enter()?
                    }
                }
            } else if self.areas.detail.contains(pos) {
                let Some(line) = self.areas.detail_line(x, y) else {
                    return Ok(());
                };
                self.place.focus = true;
                self.place.anchor = None;
                self.place.cursor = line;
                if double && self.place.tab == Tab::Page {
                    self.enter()?
                }
            }
        } else if matches!(m.kind, Drag(MouseButton::Left))
            && self.areas.detail.contains(pos)
            && self.place.focus
        {
            let Some(line) = self.areas.detail_line(x, y) else {
                return Ok(());
            };
            self.place.anchor.get_or_insert(self.place.cursor);
            self.place.cursor = line;
        } else if matches!(m.kind, ScrollUp | ScrollDown) {
            let focused = self.place.focus;
            self.place.focus = self.areas.detail.contains(pos);
            self.step(if m.kind == ScrollUp { -3 } else { 3 });
            self.place.focus = focused;
        } else if matches!(m.kind, Down(MouseButton::Right)) {
            if self.areas.list.contains(pos) {
                let item = (y - self.areas.list.y) as usize + self.areas.top;
                if item >= self.rows.len() {
                    return Ok(());
                }
                self.place.focus = false;
                self.step(item as isize - self.place.item as isize);
            } else if self.areas.detail.contains(pos) {
                self.place.focus = true;
                if self.place.anchor.is_none()
                    && let Some(n) = self.areas.detail_line(x, y)
                {
                    self.place.cursor = n;
                }
            }
            self.context_menu()?;
        }
        Ok(())
    }

    fn interrupt_gesture(&mut self) {
        self.end_brush();
        // tmux can deliver a delayed resize after returning from an editor.
        // Keep a single tab digit queued for the normal tick.
        self.prefix = None;
        self.count = 0;
        self.last_click = None;
        if let Some(width) = self.drag.take() {
            self.set_width(width);
        }
    }

    fn event(&mut self, screen: &mut Screen, ev: Event) -> Result<()> {
        match ev {
            Event::Key(k) => self.key(screen, k)?,
            Event::Paste(text) => {
                if self.confirm.is_none()
                    && self.menu.is_none()
                    && let Some(e) = &mut self.editor
                {
                    e.choice = 0;
                    e.insert(&clean(&text))
                }
            }
            Event::Mouse(m) => {
                if m.kind != MouseEventKind::Moved {
                    // A click targets the currently visible tab.
                    self.pending_tab = None;
                    self.count = 0;
                }
                if matches!(m.kind, MouseEventKind::Down(MouseButton::Left))
                    && self.drag.is_none()
                    && self.menu.is_none()
                    && let Some((_, action)) = self
                        .areas
                        .buttons
                        .iter()
                        .rev()
                        .find(|(rect, _)| rect.contains(Position::new(m.column, m.row)))
                {
                    match action {
                        Action::Submit => {
                            let result = self.submit_draft(screen);
                            self.last_click = Some((Instant::now(), m.column, m.row));
                            return result;
                        }
                        Action::Confirm if self.confirm.is_some() => return self.confirmed(screen),
                        Action::Cancel if self.confirm.is_some() => {
                            return self.action(Action::Cancel);
                        }
                        Action::Draft
                            if self.last_click.is_some_and(|(t, x, y)| {
                                x == m.column
                                    && y == m.row
                                    && t.elapsed() < Duration::from_millis(380)
                            }) =>
                        {
                            self.last_click = None;
                            return Ok(());
                        }
                        _ => {}
                    }
                }
                self.mouse(m)?;
            }
            Event::FocusLost | Event::Resize(..) => self.interrupt_gesture(),
            Event::FocusGained => self.monitor.refresh(),
        }
        Ok(())
    }
}

pub fn run(repo: Repo, trusted: bool) -> Result<()> {
    let mut screen = Screen::start()?;
    if !trusted {
        let path = plain_text(&repo.root.display().to_string());
        loop {
            let mut trust = ratatui::layout::Rect::default();
            let mut exit = trust;
            screen.terminal.draw(|frame| {
                (trust, exit) = draw::trust_prompt(frame, &path);
            })?;
            match screen.next_event(Duration::from_secs(1))? {
                Some(Event::Key(key)) if key.kind == KeyEventKind::Press => match key.code {
                    KeyCode::Char('Y') if trust.width > 0 => break,
                    KeyCode::Esc | KeyCode::Char('n' | 'q') => return Ok(()),
                    _ => {}
                },
                Some(Event::Mouse(mouse))
                    if mouse.kind == MouseEventKind::Down(MouseButton::Left) =>
                {
                    let pos = Position::new(mouse.column, mouse.row);
                    if trust.contains(pos) {
                        break;
                    }
                    if exit.contains(pos) {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }
    let mut app = App::open(Workspace::open(repo)?)?;
    if let Err(e) = projects::remember(&app.ws.repo) {
        app.notice = format!("Project list: {e}");
    }
    while !app.quit {
        if let Err(e) = app.tick() {
            app.notice = format!("{e:#}");
            app.dirty = true
        }
        if app.dirty {
            screen.terminal.draw(|f| app.draw(f))?;
            app.dirty = false;
        }
        if let Some(event) = screen.next_event(Duration::from_millis(35))? {
            if let Err(e) = app.event(&mut screen, event) {
                app.notice = format!("{e:#}");
            }
            app.dirty = true;
        }
    }
    if let Some(task) = app.ai_task.take() {
        task.cancel.store(true, Ordering::Release);
        // Give the external CLI worker time to stop its own process group.
        let _ = task.rx.recv_timeout(Duration::from_secs(2));
    }
    Ok(())
}
