//! In-app help is a single navigation entry, even after changing topics.
use super::*;

mod guide;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Topic {
    Start,
    Changes,
    Diff,
    History,
    Search,
    Branches,
    Worktrees,
    Review,
    Bisect,
    Ai,
    Tools,
    Links,
    Operations,
    Settings,
}

pub(super) type Section = (&'static str, &'static [(&'static str, &'static str)]);

impl Topic {
    pub const ALL: [Self; 14] = [
        Self::Start,
        Self::Changes,
        Self::Diff,
        Self::History,
        Self::Search,
        Self::Branches,
        Self::Worktrees,
        Self::Review,
        Self::Bisect,
        Self::Ai,
        Self::Tools,
        Self::Links,
        Self::Operations,
        Self::Settings,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap()
    }

    pub fn adjacent(self, next: bool) -> Self {
        let n = Self::ALL.len();
        Self::ALL[(self.index() + if next { 1 } else { n - 1 }) % n]
    }

    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Start => (" ", "Getting started"),
            Self::Changes => (" ", "Changes & commits"),
            Self::Diff => (" ", "Files & diffs"),
            Self::History => (" ", "History & graph"),
            Self::Search => (" ", "Search"),
            Self::Branches => (" ", "Branches & sync"),
            Self::Worktrees => (" ", "Worktrees"),
            Self::Review => (" ", "Code review"),
            Self::Bisect => (" ", "Bisect"),
            Self::Ai => (" ", "AI suggestions"),
            Self::Tools => (" ", "Projects & tools"),
            Self::Links => (" ", "Browser links"),
            Self::Operations => (" ", "Git operations"),
            Self::Settings => (" ", "Preferences"),
        }
    }
}

impl App {
    pub(super) fn help(&mut self) {
        self.help_topic(Topic::Start);
    }

    pub(super) fn help_topic(&mut self, topic: Topic) {
        if self.place.help.is_none() {
            self.page("ForkRock · Help", "");
        }
        self.place.help = Some(topic);
        self.place.list_scroll.follow_selection();
        self.place.filter.clear();
        self.place.top = 0;
        self.place.cursor = 0;
        self.notice.clear();
    }

    pub(super) fn topic_menu(&mut self, topic: Topic) {
        let items = Topic::ALL
            .into_iter()
            .map(|t| {
                let (icon, name) = t.label();
                (format!("{}{}", self.icon(icon), name), Action::Help(t))
            })
            .collect();
        self.menu("Help topics", items);
        if let Some(menu) = &mut self.menu {
            menu.selected = topic.index();
        }
    }

    pub(super) fn help_key(&mut self, key: KeyCode) -> Result<bool> {
        use KeyCode::*;
        let Some(topic) = self.place.help else {
            return Ok(false);
        };
        let page = usize::from(self.areas.detail.height.saturating_sub(1).max(1));
        match key {
            Char('t') => self.topic_menu(topic),
            Left | BackTab | Char('h') => self.help_topic(topic.adjacent(false)),
            Right | Tab | Char('l') => self.help_topic(topic.adjacent(true)),
            Down | Char('j') => self.place.top = self.place.top.saturating_add(1),
            Up | Char('k') => self.place.top = self.place.top.saturating_sub(1),
            PageDown => self.place.top = self.place.top.saturating_add(page),
            PageUp => self.place.top = self.place.top.saturating_sub(page),
            Home | Char('g') => self.place.top = 0,
            End | Char('G') => self.place.top = usize::MAX,
            Esc if !self.place.filter.is_empty() => self.help_topic(topic),
            Char('?') => self.restore(true)?,
            Enter => self.action(Action::Filter)?,
            _ => return Ok(false),
        }
        Ok(true)
    }
}
