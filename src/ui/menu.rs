use super::*;

#[derive(Clone)]
pub(super) enum Action {
    Bar(menubar::Section),
    Main(menubar::Main),
    Unavailable(&'static str),
    Compare(compare::Compare),
    Branch(branches::BranchAction),
    Tab(Tab),
    Command(String),
    Input(Mode, String),
    Run(Vec<String>),
    Nav(navigation::Nav),
    History(commit_files::HistoryAction),
    File(&'static str),
    Change(&'static str),
    ToggleUntracked(bool),
    Pick,
    PickLayer(Layer),
    All,
    Mode,
    Layer,
    Context,
    Draft,
    Submit,
    Back,
    Open,
    Filter,
    Cancel,
    Confirm,
}

pub(super) struct Menu {
    pub section: Option<menubar::Section>,
    pub first: usize,
    pub title: String,
    pub dropdown: bool,
    pub items: Vec<(String, Action)>,
    pub query: String,
    pub selected: usize,
    pub visible: Vec<usize>,
}
impl Menu {
    pub fn label(&self, n: usize) -> &str {
        &self.items[self.visible[n]].0
    }
    pub(super) fn filter(&mut self) {
        let q = self.query.to_lowercase();
        self.visible = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, (s, _))| s.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
        self.selected = 0;
    }
    fn move_by(&mut self, n: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(n)
            .min(self.visible.len().saturating_sub(1));
    }
}

impl App {
    pub(super) fn menu(&mut self, title: impl Into<String>, items: Vec<(String, Action)>) {
        self.prefix = None;
        self.count = 0;
        self.last_click = None;
        self.menu = Some(Menu {
            section: None,
            first: 0,
            title: title.into(),
            dropdown: false,
            query: String::new(),
            selected: 0,
            visible: (0..items.len()).collect(),
            items,
        });
    }
    pub(super) fn icon<'a>(&self, glyph: &'a str) -> &'a str {
        if self.icons { glyph } else { "" }
    }
    pub(super) fn bisect_entry(&self) -> (String, Action) {
        (
            format!("{}Find a regression · Bisect  4", self.icon("  ")),
            Action::Tab(Tab::Bisect),
        )
    }
    pub(super) fn context_menu(&mut self) -> Result<()> {
        if self.place.comparison.is_some() {
            return self.compare_menu();
        }
        if self.place.tab == Tab::Branches {
            return self.branch_actions();
        }
        if self.place.tab == Tab::History || self.place.cmd.first().is_some_and(|s| s == "patch") {
            return self.history_menu();
        }
        let mut items = Vec::new();
        let mut add = |icon: &str, label: &str, a: Action| {
            items.push((format!("{}{label}", self.icon(icon)), a))
        };
        let mut title = "Actions".to_owned();
        if matches!(self.place.tab, Tab::Page | Tab::Bisect) {
            add("  ", "Back  Ctrl+O", Action::Back);
        }
        match self.target() {
            Some(Target::File(c)) => {
                title = plain_text(&c.path.to_string_lossy());
                add(
                    "  ",
                    if self.place.focus {
                        "Toggle hunk or selected lines  x"
                    } else {
                        "Toggle file  x"
                    },
                    Action::Pick,
                );
                if !self.place.focus {
                    add("  ", "Select / clear listed files  X", Action::All);
                }
                if !self.choices.index && c.staged() && c.unstaged() && !c.xy.contains('U') {
                    add(
                        "  ",
                        "Select only staged changes",
                        Action::PickLayer(Layer::Index),
                    );
                    add(
                        "  ",
                        "Select only disk changes",
                        Action::PickLayer(Layer::Disk),
                    );
                }
                add("  ", "Commit message  c", Action::Draft);
                add("  ", "Switch selection mode  m", Action::Mode);
                add("  ", "Next layer  d", Action::Layer);
                add(
                    "  ",
                    "Split / unified diff  D",
                    Action::Command("split".into()),
                );
                if c.unstaged() || c.xy == "??" {
                    add("  ", "Stage  s", Action::Change("stage"));
                }
                if c.staged() {
                    add("  ", "Unstage  u", Action::Change("unstage"));
                }
                add("  ", "View file", Action::File("file"));
                add("  ", "File history", Action::File("versions"));
                add("  ", "Blame", Action::File("blame"));
                add(
                    "  ",
                    "Add review note",
                    Action::Input(Mode::Note, String::new()),
                );
                if c.unstaged() {
                    add("  ", "Review discard…", Action::Change("discard"));
                }
            }
            Some(Target::Tree(_)) => {
                add("  ", "Open worktree", Action::Open);
                add("  ", "Pin / unpin", Action::Command("pin".into()));
                add(
                    "  ",
                    "Name worktree",
                    Action::Input(Mode::Command, "alias ".into()),
                );
                add(
                    "  ",
                    "New worktree",
                    Action::Input(Mode::Command, "wt-add ".into()),
                );
            }
            Some(Target::Bisect(_)) => add("  ", "Open selected action", Action::Open),
            _ => {}
        }
        add("  ", "Repositories  F2", Action::Command("repos".into()));
        add("  ", "Branches  F3", Action::Command("branches".into()));
        add("  ", "Synchronize  F4", Action::Command("sync".into()));
        if self.place.tab != Tab::Bisect {
            let (label, action) = self.bisect_entry();
            add("", &label, action);
        }
        add("  ", "Find  /", Action::Filter);
        add(
            "  ",
            "Commands  :",
            Action::Input(Mode::Command, String::new()),
        );
        add("  ", "Light / dark theme", Action::Command("theme".into()));
        add("  ", "Nerd Fonts / text", Action::Command("icons".into()));
        add("  ", "Keyboard help  ?", Action::Command("help".into()));
        self.menu(title, items);
        Ok(())
    }

    pub(super) fn action(&mut self, action: Action) -> Result<()> {
        self.notice.clear();
        match action {
            Action::Bar(section) => self.open_bar(section)?,
            Action::Main(item) => self.main_action(item)?,
            Action::Unavailable(reason) => self.notice = reason.to_owned(),
            Action::Compare(a) => self.compare_action(a)?,
            Action::Branch(b) => self.branch_action(b)?,
            Action::Tab(t) => self.tab(t),
            Action::Command(s) => self.command(&s)?,
            Action::Input(m, t) => self.open_editor(m, t),
            Action::Run(args) => self.request(args)?,
            Action::Nav(nav) => self.navigate(nav)?,
            Action::History(h) => self.history_action(h)?,
            Action::File(v) => self.file(v)?,
            Action::Change(v) => self.selected_action(v)?,
            Action::ToggleUntracked(include) => self.discard_options(include),
            Action::Pick => self.pick_current()?,
            Action::PickLayer(layer) => self.pick_layer(layer)?,
            Action::All => self.pick_list()?,
            Action::Mode => self.change_mode(),
            Action::Layer => self.next_layer(),
            Action::Context => self.context_menu()?,
            Action::Draft => self.begin_commit(),
            Action::Open => self.enter()?,
            Action::Back => self.restore(true)?,
            Action::Filter => {
                if self.place.focus {
                    self.open_editor(Mode::Find, String::new())
                } else if self.place.tab == Tab::History && self.history_panel() == Panel::Files {
                    self.open_editor(Mode::Filter, self.place.history.filter.clone())
                } else {
                    self.open_editor(Mode::Filter, self.place.filter.clone())
                }
            }
            Action::Cancel => {
                self.confirm = None;
                self.navigation = Default::default();
            }
            Action::Confirm | Action::Submit => bail!("Use a visible confirmation button"),
        }
        Ok(())
    }
    pub(super) fn choose_menu(&mut self, n: usize) -> Result<()> {
        let Some(m) = self.menu.as_ref() else {
            return Ok(());
        };
        let Some(&i) = m.visible.get(n) else {
            return Ok(());
        };
        let action = m.items[i].1.clone();
        if !matches!(action, Action::Unavailable(_)) {
            self.menu = None;
        }
        self.action(action)
    }
    pub(super) fn menu_key(&mut self, k: KeyEvent) -> Result<()> {
        use KeyCode::*;
        let Some(m) = self.menu.as_mut() else {
            return Ok(());
        };
        match k.code {
            Esc | F(9) => self.menu = None,
            Left | Right if m.section.is_some() => {
                let section = m.section.unwrap().adjacent(k.code == Right);
                self.open_bar(section)?;
            }
            Up | BackTab => m.move_by(-1),
            Down | Tab => m.move_by(1),
            Home => m.selected = 0,
            End => m.move_by(isize::MAX),
            PageUp => m.move_by(-10),
            PageDown => m.move_by(10),
            Char(' ')
                if k.kind == KeyEventKind::Press
                    && m.visible
                        .get(m.selected)
                        .is_some_and(|&i| matches!(m.items[i].1, Action::ToggleUntracked(_))) =>
            {
                let n = m.selected;
                self.choose_menu(n)?;
            }
            Backspace => {
                m.query.pop();
                m.filter();
            }
            Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) && !c.is_control() => {
                m.query.push(c);
                m.filter();
            }
            Enter if k.kind == KeyEventKind::Press && self.areas.menu.height > 0 => {
                let n = m.selected;
                self.choose_menu(n)?;
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn menu_mouse(&mut self, m: event::MouseEvent) -> Result<()> {
        use MouseEventKind::*;
        let Some(menu) = &mut self.menu else {
            return Ok(());
        };
        let area = self.areas.menu;
        match m.kind {
            Down(MouseButton::Left) | Moved if menu.section.is_some() && m.row == 0 => {
                let hit = self
                    .areas
                    .buttons
                    .iter()
                    .find_map(|(rect, action)| match action {
                        Action::Bar(section) if rect.contains(Position::new(m.column, m.row)) => {
                            Some(*section)
                        }
                        _ => None,
                    });
                if let Some(section) = hit
                    && Some(section) != menu.section
                    && (m.kind != Moved || section != menubar::Section::Root)
                {
                    self.open_bar(section)?;
                } else if m.kind != Moved {
                    self.menu = None;
                }
            }
            Moved if menu.section.is_some() && area.contains(Position::new(m.column, m.row)) => {
                let index = self.areas.menu_first + usize::from(m.row - area.y);
                if index < menu.visible.len() {
                    menu.selected = index;
                }
            }
            Down(MouseButton::Left) if area.contains(Position::new(m.column, m.row)) => {
                self.choose_menu(self.areas.menu_first + (m.row - area.y) as usize)?;
            }
            Down(_) => self.menu = None,
            ScrollUp => menu.move_by(-1),
            ScrollDown => menu.move_by(1),
            _ => {}
        }
        Ok(())
    }
}
