use super::*;
use settings::{Kind, Setting, ThemeFilter};

#[derive(Clone)]
pub(super) enum Action {
    Heading,
    More(Vec<(String, Action)>),
    Ai(ai_setup::Command),
    AiPath(std::path::PathBuf),
    Browse { add_only: bool },
    OpenSettings,
    Ignore(ignore::Command),
    ChooseTheme,
    Setting(Setting),
    Help(help::Topic),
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
    CopyPath,
    SelectFiles,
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
    pub tools: Vec<(&'static str, Action)>,
    pub focused_tool: Option<usize>,
    pub placeholder: &'static str,
    pub kind: Kind,
    pub parent: Option<Box<Menu>>,
    pub section: Option<menubar::Section>,
    pub scroll: ListScroll,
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
    pub fn current(&self) -> Option<&Action> {
        self.visible.get(self.selected).map(|&i| &self.items[i].1)
    }
    pub fn heading(&self, n: usize) -> bool {
        self.visible
            .get(n)
            .is_some_and(|&i| matches!(self.items[i].1, Action::Heading))
    }

    pub fn branches(&self) -> bool {
        matches!(self.tools.first(), Some((_, Action::Branch(_))))
    }

    pub fn count(&self) -> usize {
        self.visible
            .iter()
            .filter(|&&i| !matches!(self.items[i].1, Action::Heading))
            .count()
    }
    pub(super) fn filter(&mut self) {
        let q = self.query.to_lowercase();
        // A provider's status describes its settings. Searching should select the field.
        let filter_ai = !q.is_empty() && matches!(self.items.first(), Some((_, Action::Ai(_))));
        self.visible = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, (s, action))| {
                match action {
                    Action::Heading => return q.is_empty(),
                    Action::Ai(ai_setup::Command::Select(provider)) => {
                        return provider.name().to_lowercase().contains(&q);
                    }
                    Action::Nav(navigation::Nav::Switch(branch)) => {
                        return branch.to_lowercase().contains(&q);
                    }
                    Action::Ignore(ignore::Command::Row(_, rule)) => {
                        return rule.to_lowercase().contains(&q);
                    }
                    _ => {}
                }
                if let (Kind::Themes(_, filter), Action::Setting(Setting::Apply(theme))) =
                    (self.kind, action)
                    && !filter.includes(*theme)
                {
                    return false;
                }
                if filter_ai && matches!(action, Action::Unavailable(_)) {
                    return false;
                }
                let label = s.to_lowercase();
                if self.kind == Kind::Plain {
                    label.contains(&q)
                } else {
                    q.split_whitespace().all(|word| label.contains(word))
                }
            })
            .map(|(i, _)| i)
            .collect();
        self.focused_tool = None;
        self.selected = usize::from(self.heading(0));
        self.scroll.follow_selection();
    }
    fn filter_themes(&mut self, next: ThemeFilter) {
        let Kind::Themes(scope, _) = self.kind else {
            return;
        };
        let preview = self.visible.get(self.selected).copied();
        self.kind = Kind::Themes(scope, next);
        self.filter();
        // Keep the preview in place when widening the filter.
        self.selected = self
            .visible
            .iter()
            .position(|&i| Some(i) == preview)
            .unwrap_or(0);
    }
    fn move_by(&mut self, n: isize) {
        self.focused_tool = None;
        self.scroll.follow_selection();
        self.selected = self
            .selected
            .saturating_add_signed(n)
            .min(self.visible.len().saturating_sub(1));
        if self.heading(self.selected) {
            if n < 0 && self.selected > 0 {
                self.selected -= 1;
            } else {
                self.selected += 1;
            }
        }
    }
}

impl App {
    pub(super) fn menu(&mut self, title: impl Into<String>, items: Vec<(String, Action)>) {
        self.prefix = None;
        self.count = 0;
        self.last_click = None;
        self.menu = Some(Menu {
            tools: Vec::new(),
            focused_tool: None,
            placeholder: "Type to filter…",
            kind: Kind::Plain,
            parent: None,
            section: None,
            scroll: ListScroll::default(),
            title: title.into(),
            dropdown: false,
            query: String::new(),
            selected: 0,
            visible: (0..items.len()).collect(),
            items,
        });
    }

    pub(super) fn list_menu(
        &mut self,
        title: impl Into<String>,
        placeholder: &'static str,
        tools: Vec<(&'static str, Action)>,
        items: Vec<(String, Action)>,
    ) {
        self.menu(title, items);
        let m = self.menu.as_mut().unwrap();
        m.placeholder = placeholder;
        m.tools = tools;
        m.selected = usize::from(m.heading(0));
    }

    fn choose_tool(&mut self, index: usize) -> Result<()> {
        let Some((_, action)) = self.menu.as_ref().and_then(|m| m.tools.get(index)).cloned() else {
            return Ok(());
        };
        if !matches!(action, Action::More(_) | Action::Browse { .. }) {
            self.menu = None;
        }
        self.action(action)
    }
    pub(super) fn icon<'a>(&self, glyph: &'a str) -> &'a str {
        if self.icons { glyph } else { "" }
    }
    pub(super) fn bisect_entry(&self) -> (String, Action) {
        (
            format!("{}Find a regression · Bisect", self.icon("  ")),
            Action::Tab(Tab::Bisect),
        )
    }
    pub(super) fn context_menu(&mut self) -> Result<()> {
        self.context_actions()?;
        if self.place.focus
            && self.preview.view.has_text_selection()
            && let Some(menu) = &mut self.menu
        {
            menu.items.insert(
                0,
                (
                    "Copy selected text  y".into(),
                    Action::Main(menubar::Main::Copy),
                ),
            );
            menu.filter();
        }
        Ok(())
    }

    fn context_actions(&mut self) -> Result<()> {
        if let Some(topic) = self.place.help {
            self.topic_menu(topic);
            return Ok(());
        }
        if self.place.comparison.is_some() {
            return self.compare_menu();
        }
        if self.place.tab == Tab::Stashes {
            self.stash_menu();
            return Ok(());
        }
        if self.place.tab == Tab::Branches {
            return self.branch_actions();
        }
        if self.place.tab == Tab::History || self.place.cmd.first().is_some_and(|s| s == "patch") {
            return self.history_menu();
        }
        if self.place.tab == Tab::Changes && !self.place.focus && !self.rows.is_empty() {
            let files = self.highlighted();
            if files.len() != 1
                || !self
                    .rows
                    .get(self.place.item)
                    .is_some_and(|row| matches!(&row.target,Target::File(c) if c == files[0]))
            {
                let mut actions = self.group_items(&files);
                actions.push(self.bisect_entry());
                self.menu(format!("{} files selected", files.len()), actions);
                return Ok(());
            }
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
                if image_path(&title) {
                    add("  ", "View image  i", Action::File("image"));
                }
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
                    add("  ", "Check / uncheck listed files  X", Action::All);
                    add("", "Select all files  Ctrl+A", Action::SelectFiles);
                    add(
                        "  ",
                        "Stash selected…",
                        Action::Input(Mode::StashSelected, String::new()),
                    );
                    if c.xy == "??" {
                        add("", "Ignore…", Action::Ignore(ignore::Command::Choose));
                    } else if !c.xy.contains('D') && c.old.is_none() && !resolve::unmerged(&c) {
                        add(
                            "",
                            "Stop tracking and ignore…",
                            Action::Ignore(ignore::Command::Stop),
                        );
                    }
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
                add("  ", "Wrap long lines  W", Action::Command("wrap".into()));
                if c.unstaged() || c.xy == "??" {
                    add("  ", "Stage  s", Action::Change("stage"));
                }
                if c.staged() {
                    add("  ", "Unstage  u", Action::Change("unstage"));
                }
                add("  ", "Copy relative path  Y", Action::CopyPath);
                add("  ", "View file", Action::File("file"));
                add("  ", "File history", Action::File("versions"));
                add("  ", "Blame", Action::File("blame"));
                add(
                    "  ",
                    "Add review note",
                    Action::Input(Mode::Note, String::new()),
                );
                if !self.place.focus || c.unstaged() {
                    add(
                        "  ",
                        if self.place.focus {
                            "Discard change block…"
                        } else {
                            "Discard selected changes…"
                        },
                        Action::Change("discard"),
                    );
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
        if self.place.tab != Tab::Bisect {
            let (label, action) = self.bisect_entry();
            add("", &label, action);
        }
        add("  ", "Repositories  F2", Action::Command("repos".into()));
        add("  ", "Branches  F3", Action::Command("branches".into()));
        add("  ", "Synchronize  F4", Action::Command("sync".into()));
        add("  ", "Find  /", Action::Filter);
        add(
            "  ",
            "Commands  :",
            Action::Input(Mode::Command, String::new()),
        );
        add("  ", "Change theme", Action::ChooseTheme);
        add("  ", "Nerd Fonts / text", Action::Command("icons".into()));
        add("  ", "Keyboard help  ?", Action::Command("help".into()));
        self.menu(title, items);
        Ok(())
    }

    pub(super) fn action(&mut self, action: Action) -> Result<()> {
        self.notice.clear();
        match action {
            Action::Heading => {}
            Action::More(items) => {
                let parent = self.menu.take();
                self.menu("Actions", items);
                self.menu.as_mut().unwrap().parent = parent.map(Box::new);
            }
            Action::OpenSettings => self.open_settings(),
            Action::Ai(cmd) => self.ai_action(cmd)?,
            Action::AiPath(path) => self.choose_cli_path(path)?,
            Action::Browse { add_only } => self.browse = Some(add_only),
            Action::Ignore(cmd) => self.ignore_action(cmd)?,
            Action::ChooseTheme => self.choose_theme(),
            Action::Setting(option) => self.setting_action(option)?,
            Action::Help(topic) => self.help_topic(topic),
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
            Action::CopyPath => self.copy_path()?,
            Action::SelectFiles => {
                self.place.focus = false;
                self.place.anchor = None;
                self.select_files();
            }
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
                if self.place.help.is_some() {
                    self.open_editor(Mode::Find, self.place.filter.clone());
                } else if self.place.focus {
                    self.open_editor(Mode::Find, String::new())
                } else if self.place.tab.browser() && self.history_panel() == Panel::Files {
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
        if m.heading(n) {
            return Ok(());
        }
        let action = m.items[i].1.clone();
        if !matches!(
            action,
            Action::Unavailable(_) | Action::Setting(_) | Action::Browse { .. }
        ) {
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
            Esc | F(9) => self.close_menu(),
            F(6) if m.branches() && k.kind == KeyEventKind::Press => {
                self.menu = None;
                self.tab(self::Tab::Branches);
            }
            Tab | BackTab if !m.tools.is_empty() => {
                let count = m.tools.len() + 1;
                let pos = m.focused_tool.map_or(0, |i| i + 1);
                let step = if k.code == Tab { 1 } else { count - 1 };
                m.focused_tool = ((pos + step) % count).checked_sub(1);
            }
            Left | Right if m.focused_tool.is_some() => {
                let len = m.tools.len();
                m.focused_tool = Some(
                    (m.focused_tool.unwrap() + if k.code == Left { len - 1 } else { 1 }) % len,
                );
            }
            Down | Up if m.focused_tool.is_some() => m.focused_tool = None,
            Tab | BackTab if m.kind.scope().is_some() && k.kind == KeyEventKind::Press => {
                self.setting_action(Setting::Scope)?;
            }
            Delete
                if matches!(m.kind, Kind::Settings(Scope::Repository))
                    && k.kind == KeyEventKind::Press =>
            {
                self.reset_setting()?;
            }
            Left | Right if m.section.is_some() => {
                let section = m.section.unwrap().adjacent(k.code == Right);
                self.open_bar(section)?;
            }
            Left | Right => {
                if let Kind::Themes(_, filter) = m.kind {
                    m.filter_themes(filter.adjacent(k.code == Right));
                }
            }
            Up | BackTab => m.move_by(-1),
            Down | Tab => m.move_by(1),
            Home => m.move_by(-isize::MAX),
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
            Backspace | Char(_) if m.kind == Kind::Privacy => {}
            Backspace => {
                m.query.pop();
                m.filter();
            }
            Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) && !c.is_control() => {
                m.query.push(c);
                m.filter();
            }
            Enter if k.kind == KeyEventKind::Press && self.areas.menu.height > 0 => {
                if let Some(i) = m.focused_tool {
                    return self.choose_tool(i);
                }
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
        if m.kind == Down(MouseButton::Left)
            && let Some(i) = self
                .areas
                .menu_tools
                .iter()
                .position(|rect| rect.contains(Position::new(m.column, m.row)))
        {
            return self.choose_tool(i);
        }
        if m.kind == Down(MouseButton::Left)
            && let Some(&(_, filter)) = self
                .areas
                .theme_filters
                .iter()
                .find(|(rect, _)| rect.contains(Position::new(m.column, m.row)))
        {
            menu.filter_themes(filter);
            return Ok(());
        }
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
            Down(MouseButton::Left) if area.contains(Position::new(m.column, m.row)) => {
                let index = self.areas.menu_first + usize::from(m.row - area.y);
                if index < menu.visible.len() && !menu.heading(index) {
                    menu.focused_tool = None;
                    menu.selected = index;
                    menu.scroll.follow_selection();
                    self.choose_menu(index)?;
                }
            }
            Down(_)
                if (menu.kind != Kind::Plain || !menu.tools.is_empty())
                    && self
                        .areas
                        .menu_popup
                        .contains(Position::new(m.column, m.row)) => {}
            Down(_) => self.close_menu(),
            _ => {}
        }
        Ok(())
    }
}
