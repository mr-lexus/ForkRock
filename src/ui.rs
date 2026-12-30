mod ai_setup;
mod branches;
mod commit_files;
mod compare;
mod context;
mod discard_all;
mod draw;
mod explorer;
mod files;
mod help;
mod ignore;
mod images;
mod keyboard;
mod pick;
use explorer::Panel;
mod fetch;
mod menu;
mod menubar;
mod navigation;
mod navigator;
mod selection;
mod start;
use menu::{Action, Menu};
use selection::{Choices, Composer};
mod editor;
mod motion;
mod resolve;
mod review;
mod settings;
mod stashes;
mod syntax;
mod theme;
use settings::{Preferences, Scope};
#[cfg(test)]
mod tests;
use self::draw::{Areas, ListScroll};
use anyhow::{Context, Result, bail, ensure};
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use forkrock::{
    ai, bisect, history, media, ops,
    profile::{LineNumbers, Profile},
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
    Branches,
    Worktrees,
    Stashes,
    Bisect,
    Page,
}
impl Tab {
    fn pane_width(self, percent: u16) -> u16 {
        percent.clamp(if self == Self::Changes { 10 } else { 20 }, 75)
    }

    const NUMBERED: [Self; 5] = [
        Self::Changes,
        Self::History,
        Self::Branches,
        Self::Worktrees,
        Self::Stashes,
    ];
    fn browser(self) -> bool {
        matches!(self, Self::History | Self::Stashes)
    }
}
#[derive(Clone, Default)]
struct Place {
    highlight: files::Highlight,
    help: Option<help::Topic>,
    history: explorer::Browser,
    comparison: Option<Arc<history::Comparison>>,
    scope: Option<branches::LogScope>,
    selected_oid: Option<String>,
    split: bool,
    wrap: bool,
    history_limit: usize,
    tab: Tab,
    item: usize,
    list_scroll: ListScroll,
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
    fn paged_history(&self) -> bool {
        self.query.is_empty() || self.query == "scope:all"
    }

    fn caption(&self) -> String {
        let name = match self.tab {
            Tab::Changes => format!("{:?}", self.layer),
            Tab::History => {
                if let Some(scope) = &self.scope {
                    scope.title.clone()
                } else if self.graph && self.paged_history() {
                    if self.query.is_empty() {
                        "HEAD"
                    } else {
                        "All refs"
                    }
                    .into()
                } else if self.query.is_empty() {
                    "Commits".into()
                } else {
                    self.query.clone()
                }
            }
            Tab::Worktrees => "Checkouts".to_string(),
            Tab::Branches => "Branches".into(),
            Tab::Stashes => "Stashes".into(),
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
    picture: Option<Arc<media::Picture>>,
    title: String,
    lines: Vec<String>,
    additions: std::sync::OnceLock<Vec<String>>,
    view: draw::PatchView,
    source: syntax::Source,
    syntax: syntax::Cache,
}
impl Preview {
    fn from(title: &str, text: &str) -> Self {
        Self {
            title: clean(title),
            lines: clean(text).lines().map(str::to_string).collect(),
            source: if text.contains("@@ -") {
                syntax::Source::Patch
            } else {
                syntax::Source::Plain
            },
            ..Self::default()
        }
    }

    fn with_context(mut self, root: &std::path::Path, cancel: &AtomicBool) -> Self {
        if self.source.is_patch() {
            self.view.gaps = context::load(root, &self.lines, cancel);
        }
        self
    }

    fn file_change(title: &str, text: &str, change: &Change) -> Self {
        let mut preview = Self::from(title, text);
        if change.xy == "??" && text.starts_with("Untracked") {
            preview.source = syntax::Source::File(change.path.to_string_lossy().into_owned(), 1);
        }
        preview
    }

    fn command(title: &str, text: &str, args: &[String]) -> Self {
        let mut preview = Self::from(title, text);
        preview.source = syntax::Source::command(args, text);
        preview
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Ai(ai_setup::Field),
    Binding(Scope),
    BranchName,
    StashAll,
    StashSelected,
    StashBranch,
    Rule,
    Pattern,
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
            Mode::Ai(field) => field.title(),
            Mode::Binding(_) => "Shortcut · KEY ACTION-KEY · e.g. J j",
            Mode::BranchName => "Local branch name",
            Mode::StashAll => "Stash all changes including untracked files · Description",
            Mode::StashSelected => "Stash selected files · Description",
            Mode::StashBranch => "New branch from stash · Name",
            Mode::Rule | Mode::Pattern => "Ignore pattern · e.g. /logs/ or *.log",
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
    choice_scroll: ListScroll,
    mode: Mode,
    text: String,
    cursor: usize,
}
struct Confirmation {
    project: Option<Box<Repo>>,
    syntax: syntax::Cache,
    message: String,
    scroll: usize,
    confirm_selected: bool,
    pulse: Option<(Instant, u8)>,
    args: Vec<String>,
    preview: String,
}

fn confirmation_press(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press && (key.modifiers - KeyModifiers::SHIFT).is_empty()
}

fn confirms_trust(key: KeyEvent) -> bool {
    confirmation_press(key) && matches!(key.code, KeyCode::Char('Y' | 'y' | 'Н' | 'н'))
}

impl Confirmation {
    fn new(args: Vec<String>, preview: String) -> Self {
        Self {
            project: None,
            syntax: Default::default(),
            message: clean(&preview),
            scroll: 0,
            confirm_selected: args[0] == "open",
            pulse: Some((Instant::now(), 3)),
            args,
            preview,
        }
    }

    fn opens_project(&self) -> bool {
        self.args.first().is_some_and(|s| s == "open")
    }

    fn copies_text(&self) -> bool {
        matches!(&self.args[..], [cmd, verb, _] if cmd == "project" && verb == "copy")
    }

    fn accepts(&self, key: KeyEvent) -> bool {
        confirmation_press(key)
            && (key.code == KeyCode::Char('Y')
                || self.opens_project() && confirms_trust(key)
                || self.confirm_selected && key.code == KeyCode::Enter)
    }

    fn key(&mut self, key: KeyEvent, height: u16) -> Option<Action> {
        use KeyCode::*;
        let page = usize::from(height.saturating_sub(1).max(1));
        match key.code {
            Esc | Char('n') => return Some(Action::Cancel),
            _ if height == 0 => {}
            _ if self.accepts(key) => return Some(Action::Confirm),
            Enter if confirmation_press(key) => return Some(Action::Cancel),
            Left if confirmation_press(key) => self.confirm_selected = false,
            Right if confirmation_press(key) => self.confirm_selected = true,
            Tab | BackTab if confirmation_press(key) => {
                self.confirm_selected = !self.confirm_selected
            }
            Up | Char('k') => self.scroll = self.scroll.saturating_sub(1),
            Down | Char('j') => self.scroll = self.scroll.saturating_add(1),
            PageUp => self.scroll = self.scroll.saturating_sub(page),
            PageDown => self.scroll = self.scroll.saturating_add(page),
            Home => self.scroll = 0,
            End => self.scroll = usize::MAX,
            _ => {}
        }
        None
    }
}
type JobResult = Result<Response>;

fn tick_pulse(pulse: &mut Option<(Instant, u8)>) -> bool {
    let Some((started, last)) = *pulse else {
        return false;
    };
    let level = 3 - (started.elapsed().as_millis() / 45).min(3) as u8;
    *pulse = (level > 0).then_some((started, level));
    level != last
}

// Keep fast reads quiet. Long jobs animate at most ten times per second.
fn animation_frame(elapsed: Duration) -> Option<usize> {
    elapsed
        .as_millis()
        .checked_sub(150)
        .map(|t| ((t / 100) % 8) as usize)
}
struct Suggestion {
    connection: Option<ai::Connection>,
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
    started: Instant,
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
            started: Instant::now(),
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

// Thousandths of the terminal width keep one-column adjustments on wide screens.
const HISTORY_FILES_WIDTH: &str = "HistoryFilesPermille";

fn fit_files_width(width: i32, available: u16) -> u16 {
    // Keep at least 24 columns for paths and 37 for the unified patch.
    width.clamp(24, i32::from(available) - 37) as u16
}

enum PaneDrag {
    Main(u16),
    Files { offset: i32, width: Option<u16> },
    Scroll(draw::ScrollPane, u16),
}

struct App {
    activity: Option<usize>,
    tab_pulse: Option<(Instant, u8)>,
    operation: Option<&'static str>,
    browse: Option<bool>,
    picker: Option<pick::Picker>,
    last_pick_branch: Option<String>,
    branches: Vec<Arc<branches::Branch>>,
    branch_input: Option<branches::BranchInput>,
    rule_input: Option<Vec<String>>,
    menu: Option<Menu>,
    navigation: navigation::Pending,
    icons: bool,
    choices: Choices,
    composer: Composer,
    ws: Workspace,
    monitor: Monitor,
    fetch: fetch::Fetcher,
    profile: Profile,
    preferences: Preferences,
    mouse_enabled: bool,
    place: Place,
    rows: Vec<Row>,
    log: Vec<history::Entry>,
    listing: Option<explorer::Listing>,
    preview: Preview,
    images: images::Pane,
    fullscreen: Option<Arc<media::Picture>>,
    back: Vec<(Repo, Place, Preview)>,
    forward: Vec<(Repo, Place, Preview)>,
    previous: Option<Workspace>,
    editor: Option<Editor>,
    confirm: Option<Confirmation>,
    resolver: Option<resolve::Resolver>,
    areas: Areas,
    drag: Option<PaneDrag>,
    last_click: Option<(Instant, u16, u16)>,
    notice: String,
    prefix: Option<char>,
    busy: Option<Task>,
    ai_task: Option<Task<Suggestion>>,
    setup: ai_setup::Setup,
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
fn image_path(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        ["png", "jpg", "jpeg", "jfif", "gif", "webp"]
            .iter()
            .any(|candidate| ext.eq_ignore_ascii_case(candidate))
    })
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
    fn loading_label(&self) -> String {
        let Some(task) = &self.busy else {
            return String::new();
        };
        let Some(i) = self.activity else {
            return if task.write {
                " Working…".into()
            } else {
                String::new()
            };
        };
        let glyph = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"][i];
        let label = if task.write { "Working" } else { "Reading" };
        format!(" {glyph} {label}…")
    }
    fn open(ws: Workspace) -> Result<Self> {
        let profile = Profile::load(&ws.repo)?;
        let preferences = Preferences::load(&ws.repo)?;
        let monitor = Monitor::start(&ws);
        let draft_key = draft_key(&ws);
        let mut app = Self {
            activity: None,
            tab_pulse: None,
            operation: ws.repo.operation(),
            browse: None,
            picker: None,
            last_pick_branch: None,
            branches: Vec::new(),
            branch_input: None,
            rule_input: None,
            menu: None,
            navigation: Default::default(),
            icons: preferences.icons(),
            mouse_enabled: preferences.mouse(),
            place: Place {
                split: preferences.split(),
                wrap: preferences.wrap(),
                ..Default::default()
            },
            preferences,
            choices: Default::default(),
            composer: Default::default(),
            ws,
            profile,
            monitor,
            fetch: Default::default(),
            rows: vec![],
            log: vec![],
            listing: None,
            preview: Preview::default(),
            images: Default::default(),
            fullscreen: None,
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
            setup: Default::default(),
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
        if let Some(PaneDrag::Main(width)) = self.drag {
            return width;
        }
        *self
            .profile
            .widths
            .get(&format!("{:?}", self.place.tab))
            .unwrap_or(&38)
    }
    fn history_files_width(&self, total: u16, available: u16) -> u16 {
        let width = match self.drag {
            Some(PaneDrag::Files { width: Some(w), .. }) => w,
            _ => match self.profile.widths.get(HISTORY_FILES_WIDTH) {
                Some(&ratio) => {
                    ((u32::from(total) * u32::from(ratio.min(1000)) + 500) / 1000) as u16
                }
                // Leave room for a split patch until the user chooses a width.
                None => (total / 4).min(available - 56),
            },
        };
        fit_files_width(i32::from(width), available)
    }
    fn store_files_width(&mut self, width: u16) -> Result<()> {
        let total = u32::from(self.areas.tabs.width);
        let ratio = (u32::from(width) * 1000 + total / 2) / total;
        self.save(|p| {
            p.widths.insert(HISTORY_FILES_WIDTH.into(), ratio as u16);
        })
    }
    fn resize_pane(&mut self, delta: i16) -> Result<()> {
        if self.areas.files_divider.width > 0 && self.history_panel() != Panel::Commits {
            let width = i32::from(self.areas.files.width + 2);
            let change = i32::from(delta) * i32::from(self.areas.tabs.width) / 100;
            self.store_files_width(fit_files_width(
                width + change,
                self.areas.files_and_patch_width(),
            ))
        } else {
            self.store_width(self.width().saturating_add_signed(delta))
        }
    }
    fn store_width(&mut self, width: u16) -> Result<()> {
        let key = format!("{:?}", self.place.tab);
        let width = self.place.tab.pane_width(width);
        self.save(|p| {
            p.widths.insert(key, width);
        })
    }
    fn reset_widths(&mut self) -> Result<()> {
        self.drag = None;
        let tab = self.place.tab;
        self.save(|p| {
            p.widths.insert(format!("{tab:?}"), 38);
            if tab.browser() {
                p.widths.remove(HISTORY_FILES_WIDTH);
            }
        })
    }
    fn number_label(&self) -> &'static str {
        self.line_numbers().label()
    }

    fn set_numbers(&mut self, mode: &str) -> Result<()> {
        let next = match mode {
            "" => self.line_numbers().next_mode(),
            "focus" => LineNumbers::Focus,
            "off" => LineNumbers::Off,
            "always" => LineNumbers::Always,
            _ => bail!("Use :numbers focus, off or always"),
        };
        self.preferences
            .update(Scope::Repository, |p| p.numbers = Some(next))?;
        self.notice = format!("Line numbers · {}   L cycle", self.number_label());
        Ok(())
    }

    fn hints(&self) -> &'static str {
        match self.place.tab {
            Tab::Changes if self.selected_path().is_some_and(image_path) => {
                "  Enter / i full screen   d layer   x pick   Y copy path   c commit   ; actions"
            }
            Tab::History | Tab::Stashes
                if self.history_panel() != Panel::Commits
                    && self.selected_path().is_some_and(image_path) =>
            {
                "  Enter / i full screen   Y copy path   ; file actions   Esc back"
            }
            Tab::Changes
                if self.place.focus && !self.choices.index && self.place.layer != Layer::Total =>
            {
                "  Ctrl+↑ Prev change   Ctrl+↓ Next change   p line   x block   v range   d layer   D split   W wrap   s stage   u unstage"
            }
            Tab::Changes if self.place.focus => {
                "  Ctrl+↑ Prev change   Ctrl+↓ Next change   Ctrl+← Files   D split   W wrap   d layer   s stage   u unstage"
            }
            Tab::Changes => {
                "  x pick   X all   m mode   c commit   Y copy path   L numbers   d layer   v lines   Ctrl+→ diff   s stage   u unstage   r reviewed"
            }
            Tab::Stashes if self.history_panel() == Panel::Commits => {
                "  n New stash   / Filter   Enter Files   ; Actions · Apply, Pop, Branch, Drop   Ctrl+R Refresh"
            }
            Tab::History | Tab::Stashes => match self.history_panel() {
                Panel::Commits => {
                    "  Enter files   Shift ↑↓ range   / filter   Space / search   g graph   ; actions"
                }
                Panel::Files => {
                    "  Enter patch   Y copy path   / filter files   ; file actions   D split diff   Esc back"
                }
                Panel::Patch => {
                    "  Ctrl+↑ Prev change   Ctrl+↓ Next change   D split   W wrap   Y copy path   L numbers   / find   Esc back"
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
                "  j/k scroll   0/$ edges   w/b words   y copy   L numbers   / find   Space b blame   Ctrl+O back"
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
                if self.ws.repo.common != repo.common && !projects::trusted(&repo)? {
                    return self.open_project(repo, vec!["open".into()]);
                }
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
        let preferences = Preferences::load(&ws.repo)?;
        self.busy = None;
        self.deferred = None;
        self.interrupt_gesture();
        self.pending_tab = None;
        self.composer = Composer::default();
        self.review_cursor = None;
        self.stamp = None;
        if ws.repo.common != self.ws.repo.common {
            self.fetch = Default::default();
            self.good.clear();
            self.bad.clear();
        }
        self.draft_key = draft_key(&ws);
        self.monitor = Monitor::start(&ws);
        self.previous = Some(std::mem::replace(&mut self.ws, ws));
        self.operation = self.ws.repo.operation();
        self.profile = profile;
        self.icons = preferences.icons();
        self.mouse_enabled = preferences.mouse();
        self.preferences = preferences;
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
        self.place = self.initial_place();
        if self.ws.repo.bare {
            self.place.tab = Tab::Worktrees;
        }
        self.populate();
        if self.resolving() && self.ws.unavailable.is_none() {
            self.enter_resolver(0, None);
        }
        Ok(())
    }
    fn initial_place(&self) -> Place {
        Place {
            split: self.preferences.split(),
            wrap: self.preferences.wrap(),
            ..Default::default()
        }
    }
    fn tab(&mut self, tab: Tab) {
        if tab != self.place.tab {
            self.tab_pulse = Some((Instant::now(), 3));
        }
        self.record();
        self.place = Place {
            tab,
            ..self.initial_place()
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
            ..self.initial_place()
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
            Tab::History | Tab::Stashes => self
                .log
                .iter()
                .map(|e| Row {
                    key: short_id(&e.oid).to_owned(),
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
        if self.place.tab == Tab::Changes {
            self.place.highlight.retain_visible(&self.rows);
        }
        if self.place.graph && !f.is_empty() {
            history::graph::layout(
                self.rows
                    .iter_mut()
                    .filter_map(|row| match &mut row.target {
                        Target::Commit(e) => Some(e),
                        _ => None,
                    }),
            );
        }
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
        if self.place.tab.browser() {
            self.log.clear();
            self.rows.clear();
            if self.place.history.pair.is_some() {
                self.load_listing();
                return;
            }
            if self.place.tab == Tab::Stashes {
                let root = self.ws.repo.root.clone();
                self.job(false, move |cancel| {
                    Ok(Response::Log(history::stash_list(&root, cancel)?))
                });
                return;
            }
            let query = self.place.query.clone();
            let scope = self.place.scope.clone();
            let limit = if self.place.paged_history() {
                self.place.history_limit.max(1000)
            } else {
                usize::MAX
            };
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
                    history::log(&root, &query, graph, limit, cancel)?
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
        self.activity = None;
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
                if change.path.to_str().is_some_and(image_path) {
                    let source = images::change_source(&change, layer, &self.ws.status.oid);
                    self.load_image(plain_text(&change.path.to_string_lossy()), source);
                    return;
                }
                self.job(false, move |cancel| {
                    let text = repo.diff(&change, layer)?;
                    let title = format!("{layer:?} · {}", change.path.display());
                    let message = if text.is_empty() {
                        "No changes on this side · d switches Disk / Index / Total"
                    } else {
                        &text
                    };
                    Ok(Response::Preview(
                        Preview::file_change(&title, message, &change)
                            .with_context(&repo.root, cancel),
                    ))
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
            Some(Target::Commit(e))
                if e.path.as_deref().is_some_and(image_path)
                    && e.worktree.as_ref().is_none_or(|p| *p == repo.root) =>
            {
                let source = vec![e.path.unwrap(), e.source.unwrap_or_else(|| ":disk".into())];
                self.load_image(e.title, Ok(source));
            }
            Some(Target::Commit(e)) => self.job(false, move |cancel| {
                let root = e.worktree.as_deref().unwrap_or(&repo.root);
                let args = vec![
                    "file".into(),
                    e.path.clone().context("No path")?,
                    e.source.unwrap_or_else(|| ":disk".to_string()),
                ];
                let text = history::execute(root, &args, cancel)?;
                Ok(Response::Preview(Preview::command(&e.title, &text, &args)))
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
                        "No matching changes.\n\n2  Inspect history\n3  Browse branches\n4  Open worktrees\nF4  Synchronize branch"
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
        self.dirty |= tick_pulse(&mut self.tab_pulse);
        let activity = self
            .busy
            .as_ref()
            .and_then(|job| animation_frame(job.started.elapsed()));
        if self.activity != activity {
            self.activity = activity;
            self.dirty = true;
        }
        if let Some(picker) = &mut self.picker {
            self.dirty |= picker.poll();
        }
        self.dirty |= self.images.poll();
        self.dirty |= self.preview.syntax.poll();
        self.dirty |= self.composer.syntax.poll();
        if let Some(review) = &mut self.confirm {
            self.dirty |= tick_pulse(&mut review.pulse);
            self.dirty |= review.syntax.poll();
        }
        if let Some(resolver) = &mut self.resolver {
            self.dirty |= resolver.syntax.poll();
        }
        if self
            .pending_tab
            .is_some_and(|(_, until)| Instant::now() >= until)
        {
            self.activate_tab();
        }
        self.poll_ai()?;
        self.poll_setup();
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
                                self.notice=if self.place.tab == Tab::Stashes {"Selected stash no longer listed".into()} else {"Commit outside loaded history · :more or Space /".into()};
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
        if self.picker.is_some()
            || self.menu.is_some()
            || self.editor.as_ref().is_some_and(|e| {
                matches!(
                    e.mode,
                    Mode::Note | Mode::Command | Mode::StashSelected | Mode::StashBranch
                )
            })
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
                    let operation = self.ws.repo.operation();
                    self.dirty |= self.operation != operation;
                    self.operation = operation;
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
                            self.place.highlight = Default::default();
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
                                    (Target::File(a), Some(Target::File(b))) => {
                                        selection::key(a) == selection::key(b)
                                    }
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
            choice_scroll: ListScroll::default(),
            mode,
            cursor: text.len(),
            text,
        });
    }
    fn start_ai(
        &mut self,
        args: Vec<String>,
        approved: String,
        connection: Option<ai::Connection>,
    ) -> Result<()> {
        let api_key = connection
            .as_ref()
            .map(|c| self.setup.key(c))
            .transpose()?
            .flatten();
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
            let text = ai::generate_with(
                &origin.root,
                &args,
                &approved,
                cancel,
                connection.as_ref(),
                api_key,
            )?;
            check_draft()?;
            Ok(Suggestion {
                connection,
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
            ai::preview_with(&self.ws.repo.root, &s.args, s.connection.as_ref())? == s.approved,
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
            "Current draft\n{}\n\nProposed message\n{}\n\nF8  Review actions    :apply-ai  Edit    :append-ai  Append    :drop-ai  Dismiss\nYour saved draft stays unchanged until you save the editor.",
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
        if let Some(Editor {
            mode: Mode::Binding(scope),
            text,
            ..
        }) = &self.editor
        {
            let scope = *scope;
            if submit {
                self.change_binding(scope, &text.clone(), true)?;
            }
            self.editor = None;
            self.show_settings(scope);
            self.open_bindings(scope);
            return Ok(());
        }
        let Editor { mode, text, .. } = self.editor.take().context("No active editor")?;
        if let Mode::Ai(field) = mode {
            return self.ai_input(field, submit.then_some(text));
        }
        if !submit {
            self.rule_input = None;
            return Ok(());
        }
        match mode {
            Mode::Pattern => self.ignore_action(ignore::Command::Destination(vec![text]))?,
            Mode::Rule => {
                let mut args = self.rule_input.take().context("Reopen the ignore rule")?;
                args.push(text);
                self.request(args)?;
            }
            Mode::StashAll | Mode::StashSelected | Mode::StashBranch => {
                self.submit_stash(mode, &text)?
            }
            Mode::BranchName => self.submit_branch_name(text.trim())?,
            Mode::Command => self.command(text.trim())?,
            Mode::Filter if self.place.tab.browser() && self.history_panel() == Panel::Files => {
                self.filter_files(text)
            }
            Mode::Filter => {
                self.listing = None;
                self.place.history = Default::default();
                self.place.highlight = Default::default();
                self.place.filter = text;
                self.place.item = 0;
                self.place.list_scroll.follow_selection();
                self.rows();
                self.soon();
            }
            Mode::Find if self.place.help.is_some() => {
                self.place.filter = text.trim().to_owned();
                self.place.top = 0;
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
                if file == text && image_path(file) {
                    self.open_image(vec![file.to_owned(), ":disk".into()])?
                } else {
                    self.inspect(vec!["file".into(), file.to_owned(), ":disk".into()], line)
                }
            }
            Mode::Note => self.review(text, "note")?,
            Mode::Search => {
                self.save(|p| p.remember(text.clone()))?;
                self.record();
                self.place = Place {
                    tab: Tab::History,
                    query: text,
                    ..self.initial_place()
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
            Mode::Ai(_) | Mode::Binding(_) | Mode::Draft => unreachable!(),
        }
        Ok(())
    }
    fn command(&mut self, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let (verb, tail) = text.split_once(' ').unwrap_or((text, ""));
        match verb {
            "revoke-trust" if tail.is_empty() => {
                projects::revoke(&self.ws.repo)?;
                self.notice = "Trust removed · ForkRock will ask next time".into();
            }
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
            "settings" => self.open_settings(),
            "palette" => self.command_palette()?,
            "themes" => self.choose_theme(),
            "icons" => self.set_icons(tail)?,
            "numbers" => self.set_numbers(tail)?,
            "actions" => self.context_menu()?,
            "image" if tail.is_empty() => self.file("image")?,
            "project" if tail.starts_with("init ") || tail.starts_with("add ") => {
                let (action, path) = tail.split_once(' ').context("Specify a repository path")?;
                self.request(vec![
                    "project".into(),
                    action.into(),
                    path.trim().trim_matches(['\'', '"']).to_owned(),
                ])?
            }
            "link" if tail.is_empty() => self.help_topic(help::Topic::Links),
            "projects" => self.page("Projects · :open NUMBER", &projects::list()?),
            "open" => {
                let key = tail.trim_matches(['\'', '"']);
                ensure!(!key.is_empty(), "Use :open PROJECT");
                self.request(vec!["open".into(), key.into()])?
            }
            "project" if tail.is_empty() => self.help_topic(help::Topic::Tools),
            "project" if tail == "tools" || tail == "list" || tail.starts_with("list ") => {
                let args = shell_words::split(tail)?;
                self.page("Projects", &projects::execute(&self.ws.repo, &args)?)
            }
            "split" => self.place.split = !self.place.split,
            "wrap" => {
                self.place.wrap = match tail {
                    "" => !self.place.wrap,
                    "on" => true,
                    "off" => false,
                    _ => bail!("Use :wrap, :wrap on or :wrap off"),
                };
                self.place.horizontal = 0;
                self.notice = format!(
                    "Wrap long lines · {}   W toggle",
                    settings::on_off(self.place.wrap)
                );
            }
            "history" => self.tab(Tab::History),
            "stashes" => self.tab(Tab::Stashes),
            "worktrees" => self.tab(self::Tab::Worktrees),
            "graph" => self.graph(),
            "bisect" if tail.is_empty() => self.tab(Tab::Bisect),
            "help" => self.help(),
            "commit" if tail.is_empty() => self.begin_commit(),
            "ai" if tail.is_empty() => self.help_topic(help::Topic::Ai),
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
            "privacy" if !self.profile.no_history => self.confirm_disable_history(),
            "privacy" => self.save(|p| p.no_history = false)?,
            "theme" => {
                let next = theme::Theme::legacy(!self.theme().is_light());
                self.preferences
                    .update(Scope::Repository, |p| p.theme = Some(next))?;
            }
            "map" | "unmap" => self.change_binding(Scope::Repository, tail, verb == "map")?,
            "keys" => self.page(
                "Normal mode · :map KEY ACTION-KEY · :unmap KEY",
                &format!("{:#?}", self.effective_bindings()),
            ),
            "more" => {
                ensure!(
                    self.place.tab == Tab::History && self.place.paged_history(),
                    "Use :more in History"
                );
                self.place.history_limit = self.place.history_limit.max(1000).saturating_add(1000);
                self.populate();
            }
            "layout" if tail == "reset" => {
                self.place.zoom = false;
                self.reset_widths()?;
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
        if self.place.tab == Tab::Changes && !self.place.focus {
            return self.file_action(verb);
        }
        self.single_action(verb)
    }
    fn single_action(&mut self, verb: &str) -> Result<()> {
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
    fn open_project(&mut self, target: Repo, args: Vec<String>) -> Result<()> {
        if target == self.ws.repo {
            self.notice = "Already open".into();
            return Ok(());
        }
        if projects::trusted(&target)? {
            return self.switch(target);
        }
        let preview = crate::open_preview(&target);
        self.confirm = Some(Confirmation {
            project: Some(Box::new(target)),
            ..Confirmation::new(args, preview)
        });
        Ok(())
    }

    fn request(&mut self, args: Vec<String>) -> Result<()> {
        self.request_with(args, None)
    }

    fn request_with(
        &mut self,
        mut args: Vec<String>,
        connection: Option<ai::Connection>,
    ) -> Result<()> {
        self.navigation = Default::default();
        if args[0] == "open" {
            return self.open_project(
                projects::resolve(args.get(1).context("Choose a project")?)?,
                args,
            );
        }
        if args[0] == "image" {
            return self.open_image(args.split_off(1));
        }
        if args[0] == "ai" {
            ensure!(
                !self.setup.checking(),
                "Finish or cancel the AI connection check first"
            );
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
        let preview = if let Some(c) = connection {
            let text = ai::preview_with(&self.ws.repo.root, &args[1..], Some(&c))?;
            self.navigation = navigation::Pending::Ai(c);
            text
        } else {
            crate::preview(&self.ws.repo, &args)?
        };
        self.confirm = Some(Confirmation::new(args, preview));
        Ok(())
    }
    fn confirmed(&mut self, screen: &mut Screen) -> Result<()> {
        let confirmation = self.confirm.take().context("No action")?;
        if let Some(target) = confirmation.project {
            projects::trust(&target)?;
            return self.switch(*target);
        }
        if self.picker.is_some() {
            return self.confirm_pick(screen, confirmation);
        }
        if self.resolver.is_some() {
            return self.confirmed_resolution(screen, confirmation);
        }
        self.ws.validate()?;
        let copies_text = confirmation.copies_text();
        let args = confirmation.args;
        if matches!(args[0].as_str(), "ff" | "merge" | "rebase" | "squash")
            && let Some(c) = &self.place.comparison
            && args.get(1) == Some(&c.other)
        {
            self.check_remote_branch(&c.reference)?;
            c.validate(&self.ws.repo.root, &AtomicBool::new(false))?;
        }
        if args[0] == "ai" {
            let connection = match std::mem::take(&mut self.navigation) {
                navigation::Pending::Ai(c) => Some(c),
                _ => None,
            };
            ensure!(
                ai::preview_with(&self.ws.repo.root, &args[1..], connection.as_ref())?
                    == confirmation.preview,
                "State changed. Review again."
            );
            return self.start_ai(args[1..].to_vec(), confirmation.preview, connection);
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
        } else if args[0] == "link" {
            let report = forkrock::links::execute(&repo, &args[1..], &confirmation.preview)?;
            self.page("Browser", &report);
        } else if copies_text {
            projects::execute(&repo, &args[1..])?;
            self.notice = "Copied to clipboard".into();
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
            let index_edit = matches!(
                args[0].as_str(),
                "stage"
                    | "unstage"
                    | "stage-hunk"
                    | "unstage-hunk"
                    | "stage-lines"
                    | "unstage-lines"
            );
            let execute = || ops::execute(&repo.root, &args);
            let report = if index_edit {
                execute()
            } else {
                screen.suspend(execute)
            };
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
            if self.place.tab == Tab::Changes && index_edit {
                self.notice = report;
                self.place.highlight = Default::default();
                self.reload_navigation()?;
                self.populate();
                return Ok(());
            }
            if args[0] == "ignore-rules" {
                // A new rule may immediately hide rows in Changes. Reopen
                // the editor against the new status, not the pre-write list.
                self.reload_navigation()?;
                self.populate();
                self.notice = report;
                let scope = if args[1] == ".gitignore" {
                    ops::ignore::Scope::Project
                } else {
                    ops::ignore::Scope::Local
                };
                return self.ignore_action(ignore::Command::Manage(scope));
            }
            if self.place.tab == Tab::Stashes && args[0].starts_with("stash-") {
                self.reload_navigation()?;
                self.place.history = Default::default();
                self.place.focus = false;
                self.notice = format!("{} · Done", args[0]);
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
            let preview = Preview::command(&title, &text, &args);
            let preview = if matches!(args[0].as_str(), "show" | "compare" | "compare-base") {
                preview.with_context(&repo.root, cancel)
            } else {
                preview
            };
            Ok(Response::Preview(preview))
        })
    }
    fn result(&mut self) {
        let root = self.ws.repo.root.clone();
        self.deferred = None;
        self.job(false, move |_| {
            Ok(Response::Candidates(bisect::result_oids(&root)?))
        })
    }
    // Use Git's path verbatim. Titles can include layer names, quotes and truncation.
    fn selected_path(&self) -> Option<&str> {
        let target = self.rows.get(self.place.item).map(|row| &row.target);
        match (self.place.tab, target) {
            (Tab::Changes, Some(Target::File(change))) => change.path.to_str(),
            (Tab::History, Some(Target::Commit(entry))) if entry.oid.is_empty() => {
                entry.path.as_deref()
            }
            (Tab::History | Tab::Stashes, _) => {
                self.selected_commit_file().map(|file| file.path.as_str())
            }
            (Tab::Page, _) => {
                let path = match self.place.cmd.as_slice() {
                    [cmd, path, ..]
                        if matches!(cmd.as_str(), "file" | "blame" | "versions" | "lines") =>
                    {
                        path
                    }
                    [cmd, _, _, path, ..] if cmd == "patch" => path,
                    _ => return None,
                };
                let relative = std::path::Path::new(path)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)));
                (relative && !path.is_empty()).then_some(path.as_str())
            }
            _ => None,
        }
    }

    fn copy_path(&mut self) -> Result<()> {
        if self.place.tab == Tab::Changes && !self.place.focus {
            let files = self.highlighted();
            let paths = files
                .iter()
                .map(|c| c.path.to_str().context("Unsupported name"))
                .collect::<Result<Vec<_>>>()?;
            ensure!(!paths.is_empty(), "Select a file first");
            projects::execute(&self.ws.repo, &["copy".into(), paths.join("\n")])?;
            self.notice = match paths.as_slice() {
                [path] => format!("Copied path · {}", plain_text(path)),
                _ => format!("Copied {} relative paths", paths.len()),
            };
            return Ok(());
        }
        let path = self.selected_path().context("Select a file first")?;
        projects::execute(&self.ws.repo, &["copy".into(), path.to_owned()])?;
        self.notice = format!("Copied path · {}", plain_text(path));
        Ok(())
    }

    fn file(&mut self, verb: &str) -> Result<()> {
        let (path, source, line) = if self.place.tab.browser()
            && (self.place.tab == Tab::Stashes
                || self.history_panel() != Panel::Commits
                || verb == "image")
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
                Some(Target::File(c)) if verb == "image" => {
                    let args = images::change_source(&c, self.place.layer, &self.ws.status.oid)?;
                    return self.open_image(args);
                }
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
        if verb == "image" {
            return self.open_image(vec![path, source]);
        }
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
        self.preview.view.follow_source();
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
                ..self.initial_place()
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
            "Good {}   Bad {}   ·  Actions → Bisect",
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
        if (self.place.tab == Tab::Changes
            || self.place.tab.browser() && self.history_panel() != Panel::Commits)
            && self.selected_path().is_some_and(image_path)
        {
            return self.file("image");
        }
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
                    ..self.initial_place()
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
                _ if self.place.tab.browser() && self.history_panel() == Panel::Files => {
                    self.focus_history(Panel::Patch)
                }
                _ if self.place.tab.browser()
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

    fn step_detail(&mut self, delta: isize) {
        if self.place.tab == Tab::Branches {
            self.place.top = self.place.top.saturating_add_signed(delta);
        } else if !self.preview.view.step(&mut self.place, delta) {
            self.place.cursor = self
                .place
                .cursor
                .saturating_add_signed(delta)
                .min(self.preview.lines.len().saturating_sub(1));
        }
    }

    fn step(&mut self, delta: isize) {
        if self.place.focus {
            self.step_detail(delta);
        } else if self.place.tab.browser() && self.history_panel() == Panel::Files {
            self.step_file(delta);
        } else {
            self.step_list(delta);
        }
    }

    fn step_list(&mut self, delta: isize) {
        let index = self
            .place
            .item
            .saturating_add_signed(delta)
            .min(self.rows.len().saturating_sub(1));
        if self.place.tab.browser() {
            self.select_commit(index, false);
            return;
        }
        self.place.highlight = Default::default();
        self.move_list(index);
    }
    fn move_list(&mut self, index: usize) {
        self.place.list_scroll.follow_selection();
        self.place.selected_oid = None;
        if !self.rows.is_empty() && self.place.item != index {
            self.place.item = index;
            self.default_layer();
            self.place.top = 0;
            self.place.cursor = 0;
            self.place.horizontal = 0;
            self.place.anchor = None;
            self.soon();
        }
    }
    fn find_next(&mut self, prev: bool) {
        let n = self.preview.lines.len();
        let needle = self.find.to_lowercase();
        if let Some(i) = (1..=n)
            .map(|d| (self.place.cursor + if prev { n - d } else { d }) % n)
            .find(|&i| self.preview.lines[i].to_lowercase().contains(&needle))
        {
            self.preview.view.follow_source();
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
            self.preview.view.follow_source();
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
        k.code = self.shortcut(k);
        if self.busy.as_ref().is_some_and(|job| job.write) {
            if k.code == Esc || ctrl && k.code == Char('c') {
                self.cancel()
            }
            return Ok(());
        }
        if matches!(self.drag, Some(PaneDrag::Scroll(..))) {
            self.drag = None;
            if k.code == Esc {
                return Ok(());
            }
        }
        if let Some(prompt) = &mut self.confirm {
            match prompt.key(k, self.areas.prompt.height) {
                Some(Action::Confirm) => return self.confirmed(screen),
                Some(action) => return self.action(action),
                None => return Ok(()),
            }
        }
        if self.picker.is_some() {
            return self.pick_key(k);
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
        if self.editor.is_none() && k.modifiers == KeyModifiers::CONTROL && k.code == Char('p') {
            if k.kind == KeyEventKind::Press {
                self.activate_tab();
                self.command_palette()?;
            }
            return Ok(());
        }
        if k.code == F(8)
            && k.kind == KeyEventKind::Press
            && self.editor.as_ref().is_none_or(|e| e.mode == Mode::Draft)
        {
            return self.ai_menu();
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
                F(2) if k.kind == KeyEventKind::Press => {
                    self.save_editor(false)?;
                    return self.projects_menu();
                }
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
            // In legacy VT streams Ctrl+H and Ctrl+J share BS and LF.
            if ctrl {
                match k.code {
                    Char('h') => k.code = Backspace,
                    Char('j') => k.code = Enter,
                    _ => {}
                }
            }
            if matches!(e.mode, Mode::Binding(_)) {
                self.notice.clear();
            }
            e.choice_scroll.follow_selection();
            match k.code {
                Char('o') if ctrl && e.mode == Mode::Find && self.place.help.is_some() => {
                    self.editor = None;
                    self.restore(true)?;
                }
                Tab if e.mode == Mode::Command => e.complete(),
                Down | Up if e.mode == Mode::Command => {
                    let len = e.choices().len().max(1);
                    e.choice = (e.choice + if k.code == Down { 1 } else { len - 1 }) % len;
                }
                Esc => self.save_editor(false)?,
                Up | Down if e.mode == Mode::Draft && self.areas.draft.active() => {
                    self.areas.draft.vertical(e, k.code == Down);
                }
                Enter if e.mode == Mode::Draft => e.insert("\n"),
                Enter => {
                    if e.mode == Mode::Command && e.text == "mouse" {
                        self.editor = None;
                        self.mouse_enabled = !self.mouse_enabled;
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
        self.notice.clear();
        if self.place.help.is_some() && self.prefix.is_none() && !ctrl && self.help_key(k.code)? {
            return Ok(());
        }
        if k.code == Esc {
            if self.preview.view.clear_text() {
                self.last_click = None;
                return Ok(());
            }
            if self.pending_tab.take().is_some() || self.count > 0 {
                self.count = 0;
                return Ok(());
            }
            if self.drag.take().is_some() {
                return Ok(());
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
                (' ', Char('W')) => {
                    let repo = self
                        .previous
                        .as_ref()
                        .context("No previous checkout")?
                        .repo
                        .clone();
                    if self.ws.repo.common == repo.common {
                        self.switch(repo)?;
                    } else {
                        self.open_project(repo, vec!["open".into()])?;
                    }
                }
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
                (' ', Char('a' | 'A')) => self.ai_menu()?,
                (' ', Right) => self.restore(false)?,
                ('w', Char('h' | 'j' | 'k' | 'l')) => {
                    self.place.focus =
                        matches!(k.code, Char('j' | 'l')) || self.place.tab == self::Tab::Page
                }
                ('w', Char('z')) => self.place.zoom = !self.place.zoom,
                ('w', Char('<')) => self.resize_pane(-5)?,
                ('w', Char('>')) => self.resize_pane(5)?,
                ('w', Char('=')) => self.reset_widths()?,
                ('g', Char('g')) => self.step(-isize::MAX),
                ('[' | ']', Char('c')) => self.hunk(prefix == '['),
                ('[' | ']', Char('r')) => self.next_review(prefix == '[')?,
                _ => self.notice = "Unknown combination · ? help".into(),
            }
            return Ok(());
        }
        if ctrl {
            match k.code {
                Char('a') if self.place.tab == self::Tab::Changes && !self.place.focus => {
                    self.select_files()
                }
                Up | Char('k') => self.hunk(true),
                Down | Char('j') => self.hunk(false),
                Left | Char('h') => self.move_panel(false),
                Right | Char('l') => self.move_panel(true),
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
                    if self.place.tab == self::Tab::Stashes {
                        self.place.selected_oid = self.current_oid();
                    }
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
        if matches!(k.code, Char('L'))
            || (matches!(k.code, Char('l')) && k.modifiers.contains(KeyModifiers::SHIFT))
        {
            return self.set_numbers("");
        }
        if self.place.tab.browser() && self.history_key(k, count)? {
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
            Char('n')
                if self.place.tab == self::Tab::Stashes
                    && self.history_panel() == Panel::Commits =>
            {
                self.open_editor(Mode::StashAll, String::new())
            }
            Char('N' | 'n') => self.find_next(k.code == Char('N')),
            Tab | BackTab => {
                if self.place.tab != self::Tab::Page {
                    self.preview.view.clear_text();
                    self.place.focus = !self.place.focus;
                    self.place.anchor = None;
                }
            }
            Up | Down
                if self.place.tab == self::Tab::Changes
                    && !self.place.focus
                    && k.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                let index = self
                    .place
                    .item
                    .saturating_add_signed(if k.code == Up { -count } else { count })
                    .min(self.rows.len().saturating_sub(1));
                self.select_row(index, k.modifiers, false);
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
            Char('i') if self.selected_path().is_some() => self.file("image")?,
            Char('Y') => self.copy_path()?,
            Char('y') if k.modifiers.contains(KeyModifiers::SHIFT) => self.copy_path()?,
            Char('y') if self.place.focus => self.copy_lines()?,
            Char(c @ ('g' | '[' | ']')) => self.prefix = Some(c),
            Char('c') => self.begin_commit(),
            Char('D') => self.place.split = !self.place.split,
            Char('W') => self.command("wrap")?,
            Char(c @ ('<' | '>' | 'z')) if self.place.focus => self.fold_key(c),
            Char('d') if self.place.tab == self::Tab::Changes => self.next_layer(),
            Char('s') => self.selected_action("stage")?,
            Char('u') => self.selected_action("unstage")?,
            Char('r') => self.review(String::new(), "reviewed")?,
            Char('v' | 'V') => {
                self.preview.view.clear_text();
                self.preview.view.require_source(&self.place)?;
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
        if self.busy.as_ref().is_some_and(|job| job.write) {
            return Ok(());
        }
        let (x, y) = (m.column, m.row);
        let pos = Position::new(x, y);
        if let Some(drag) = &mut self.drag {
            if matches!(drag, PaneDrag::Files { .. }) && self.areas.files_divider.width == 0 {
                self.drag = None;
                return Ok(());
            }
            match m.kind {
                Drag(MouseButton::Left) => match drag {
                    PaneDrag::Scroll(pane, grab) => {
                        let (pane, grab) = (*pane, *grab);
                        self.scroll_drag(pane, y, grab);
                    }
                    PaneDrag::Main(width) => {
                        let total = u32::from(self.areas.tabs.width.max(1));
                        *width = self
                            .place
                            .tab
                            .pane_width((u32::from(x) * 100 / total) as u16);
                    }
                    PaneDrag::Files { offset, width } => {
                        *width = Some(fit_files_width(
                            i32::from(x) - *offset,
                            self.areas.files_and_patch_width(),
                        ));
                    }
                },
                Up(MouseButton::Left) => match self.drag.take() {
                    Some(PaneDrag::Main(width)) => self.store_width(width)?,
                    Some(PaneDrag::Files {
                        width: Some(width), ..
                    }) => self.store_files_width(width)?,
                    _ => {}
                },
                Down(_) => self.drag = None,
                _ => {}
            }
            return Ok(());
        }
        if self.diff_wheel(m, pos) || self.scroll_mouse(m, pos) {
            return Ok(());
        }
        if let Some(prompt) = &mut self.confirm {
            match m.kind {
                ScrollDown => prompt.scroll = prompt.scroll.saturating_add(3),
                ScrollUp => prompt.scroll = prompt.scroll.saturating_sub(3),
                _ => {}
            }
            return Ok(());
        }
        if self.resolver.is_some() {
            return self.resolution_mouse(m);
        }
        if self.menu.is_some() {
            return self.menu_mouse(m);
        }
        if self.picker.is_some() {
            return self.pick_mouse(m);
        }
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
            && self.areas.buttons.iter().any(|(rect, action)| {
                rect.contains(pos) && matches!(action, Action::Ai(ai_setup::Command::Menu))
            })
        {
            return self.ai_menu();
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
            match m.kind {
                ScrollDown => self.composer.scroll = self.composer.scroll.saturating_add(3),
                ScrollUp => self.composer.scroll = self.composer.scroll.saturating_sub(3),
                Down(MouseButton::Left) => self.areas.draft.click(editor, pos),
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
        // Focus may have put clickable line numbers under the second click.
        // Finish a text double-click before testing the newly drawn gutter.
        if m.kind == Down(MouseButton::Left)
            && self.last_click.is_some_and(|(t, a, b)| {
                a == x && b == y && t.elapsed() < Duration::from_millis(380)
            })
            && self.double_click_text()
        {
            self.last_click = None;
            return Ok(());
        }
        if m.kind == Down(MouseButton::Left) && self.fold_click(pos) {
            return Ok(());
        }
        if self.drag_text(m) {
            return Ok(());
        }
        if matches!(m.kind, Down(_))
            && (self.areas.list.contains(pos) || self.areas.files.contains(pos))
        {
            self.preview.view.clear_text();
        }
        if matches!(m.kind, Down(_) | Drag(MouseButton::Left)) && self.areas.detail.contains(pos) {
            self.preview.view.point(
                &self.place,
                self.areas.detail_line(x, y),
                usize::from(y - self.areas.detail.y),
            );
        }
        if self.line_mouse(m)? {
            self.preview.view.clear_text();
            self.last_click = None;
            return Ok(());
        }
        if self.place.tab.browser() && self.history_mouse(m, pos)? {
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
                if matches!(action, Action::Draft) {
                    self.begin_commit();
                    if let Some(editor) = &mut self.editor {
                        self.areas.draft.click(editor, pos);
                    }
                    return Ok(());
                }
                return self.action(action.clone());
            }
            if self.areas.files_divider.contains(pos) {
                self.drag = Some(PaneDrag::Files {
                    offset: i32::from(x) - i32::from(self.areas.files.width + 2),
                    width: None,
                });
                return Ok(());
            }
            if self.areas.divider.is_some_and(|d| d == x || d == x + 1) {
                self.drag = Some(PaneDrag::Main(self.width()));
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
                    if self.place.tab == Tab::Changes {
                        if x < self.areas.list.x + 4 {
                            self.move_list(item);
                            if !double {
                                self.pick_current()?;
                            }
                            return Ok(());
                        }
                        self.select_row(item, m.modifiers, false);
                        if !m.modifiers.is_empty() {
                            self.last_click = None;
                            return Ok(());
                        }
                    } else if item != self.place.item {
                        self.step(item as isize - self.place.item as isize)
                    }
                    if double {
                        self.enter()?
                    }
                }
            } else if self.areas.detail.contains(pos) {
                if self.begin_text(pos) {
                    return Ok(());
                }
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
        } else if matches!(m.kind, ScrollUp | ScrollDown) && self.areas.detail.contains(pos) {
            self.step_detail(if m.kind == ScrollUp { -3 } else { 3 });
        } else if matches!(m.kind, Down(MouseButton::Right)) {
            if self.areas.list.contains(pos) {
                let item = (y - self.areas.list.y) as usize + self.areas.top;
                if item >= self.rows.len() {
                    return Ok(());
                }
                self.place.focus = false;
                if self.place.tab == Tab::Changes {
                    self.select_row(item, m.modifiers, true);
                } else {
                    self.step(item as isize - self.place.item as isize);
                }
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
        self.preview.view.clear_text();
        // tmux can deliver a delayed resize after returning from an editor.
        // Keep a single tab digit queued for the normal tick.
        self.prefix = None;
        self.count = 0;
        self.last_click = None;
        self.drag = None;
    }

    fn event(&mut self, screen: &mut Screen, ev: Event) -> Result<()> {
        match ev {
            Event::Key(k) => self.key(screen, k)?,
            Event::Paste(text) => {
                if self.confirm.is_some() {
                    return Ok(());
                }
                if let Some(menu) = &mut self.menu {
                    if menu.kind != settings::Kind::Plain && menu.kind != settings::Kind::Privacy {
                        menu.query.push_str(&plain_text(&text));
                        menu.filter();
                    }
                } else if let Some(e) = &mut self.editor {
                    if matches!(e.mode, Mode::Binding(_)) {
                        self.notice.clear();
                    }
                    e.choice = 0;
                    e.choice_scroll.follow_selection();
                    e.insert(&clean(&text))
                }
            }
            Event::Mouse(m) => {
                if m.kind != MouseEventKind::Moved {
                    // A click targets the currently visible tab.
                    self.pending_tab = None;
                    self.count = 0;
                }
                if m.kind == MouseEventKind::Down(MouseButton::Left)
                    && self.drag.is_none()
                    && let Some(&(_, key)) = self
                        .areas
                        .shortcuts
                        .iter()
                        .rev()
                        .find(|(rect, _)| rect.contains(Position::new(m.column, m.row)))
                {
                    return self.click_shortcut(screen, key);
                }
                if matches!(m.kind, MouseEventKind::Down(MouseButton::Left))
                    && self.drag.is_none()
                    && (self.menu.is_none() || self.confirm.is_some())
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

pub fn run(initial: Option<Repo>, trusted: bool) -> Result<()> {
    let mut screen = Screen::start()?;
    let mut candidate = initial;
    let repo = loop {
        let picker = candidate.is_none();
        let repo = match candidate.take() {
            Some(repo) => repo,
            None => match start::choose(&mut screen)? {
                Some(repo) => repo,
                None => return Ok(()),
            },
        };
        if trusted || projects::trusted(&repo)? {
            break repo;
        }
        let path = plain_text(&repo.root.display().to_string());
        let accepted = loop {
            let mut trust = ratatui::layout::Rect::default();
            let mut exit = trust;
            screen.terminal.draw(|frame| {
                (trust, exit) = draw::trust_prompt(frame, &path, false);
            })?;
            match screen.next_event(Duration::from_secs(1))? {
                Some(Event::Key(key)) if trust.width > 0 && confirms_trust(key) => break true,
                Some(Event::Key(key))
                    if key.kind == KeyEventKind::Press
                        && matches!(key.code, KeyCode::Esc | KeyCode::Char('n' | 'q')) =>
                {
                    break false;
                }
                Some(Event::Mouse(mouse))
                    if mouse.kind == MouseEventKind::Down(MouseButton::Left) =>
                {
                    let pos = Position::new(mouse.column, mouse.row);
                    if trust.contains(pos) {
                        break true;
                    }
                    if exit.contains(pos) {
                        break false;
                    }
                }
                _ => {}
            }
        };
        if !accepted {
            if picker {
                continue;
            }
            return Ok(());
        }
        projects::trust(&repo)?;
        screen.terminal.draw(|frame| {
            draw::trust_prompt(frame, &path, true);
        })?;
        break repo;
    };
    let mut app = App::open(Workspace::open(repo)?)?;
    if let Err(e) = projects::remember(&app.ws.repo) {
        app.notice = format!("Project list: {e}");
    }
    while !app.quit {
        if let Err(e) = app.tick() {
            app.notice = format!("{e:#}");
            app.dirty = true
        }
        if app.mouse_enabled != screen.mouse
            && let Err(e) = screen.capture(app.mouse_enabled)
        {
            app.mouse_enabled = screen.mouse;
            app.notice = format!("Mouse capture: {e}");
            app.dirty = true;
        }
        if let Some(add_only) = app.browse.take() {
            app.images.hide()?;
            if let Err(e) = app.browse_projects(&mut screen, add_only) {
                app.notice = clean(&format!("{e:#}"));
            }
            app.dirty = true;
        }
        if let Some(picture) = app.fullscreen.take() {
            app.images.hide()?;
            app.notice = match screen.suspend(|| picture.show(&app.ws.repo)) {
                Ok(()) => "Viewer closed.".into(),
                Err(error) => clean(&error.to_string()),
            };
            app.dirty = true;
        }
        if app.dirty {
            screen.terminal.draw(|f| app.draw(f))?;
            app.dirty =
                app.images
                    .present(&app.ws.repo, app.preview.picture.as_ref(), app.areas.image)?;
        }
        if let Some(event) = screen.next_event(Duration::from_millis(35))? {
            if matches!(event, Event::Mouse(m) if m.kind == MouseEventKind::Moved)
                && !app.menu.as_ref().is_some_and(|m| m.section.is_some())
            {
                continue;
            }
            if let Err(e) = app.event(&mut screen, event) {
                app.notice = format!("{e:#}");
            }
            app.dirty = true;
        }
    }
    app.images.hide()?;
    if let Some(task) = app.ai_task.take() {
        task.cancel.store(true, Ordering::Release);
        // Give the external CLI worker time to stop its own process group.
        let _ = task.rx.recv_timeout(Duration::from_secs(2));
    }
    Ok(())
}
