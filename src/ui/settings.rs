//! Settings share the searchable menu, but changes stay in the current dialog.
//! The selected theme is a view-only override for the lifetime of the picker.
use super::*;
use std::collections::BTreeMap;
use theme::Theme;

mod store;
#[cfg(test)]
mod tests;
pub(super) use store::Preferences;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Application,
    Repository,
}

impl Scope {
    fn other(self) -> Self {
        match self {
            Self::Application => Self::Repository,
            Self::Repository => Self::Application,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Application => "Application",
            Self::Repository => "Repository",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ThemeFilter {
    #[default]
    All,
    Light,
    Dark,
}

impl ThemeFilter {
    pub fn includes(self, theme: Theme) -> bool {
        match self {
            Self::All => true,
            Self::Light => theme.is_light(),
            Self::Dark => !theme.is_light(),
        }
    }

    pub fn adjacent(self, right: bool) -> Self {
        match (self, right) {
            (Self::All, true) | (Self::Dark, false) => Self::Light,
            (Self::Light, true) | (Self::All, false) => Self::Dark,
            (Self::Dark, true) | (Self::Light, false) => Self::All,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Plain,
    Palette,
    Settings(Scope),
    Themes(Scope, ThemeFilter),
    Bindings(Scope),
    Privacy,
}

impl Kind {
    pub fn scope(self) -> Option<Scope> {
        match self {
            Self::Settings(s) | Self::Themes(s, _) | Self::Bindings(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(super) enum Setting {
    Scope,
    Theme,
    Apply(Theme),
    Icons,
    Numbers,
    Mouse,
    Split,
    Wrap,
    Keys,
    AddKey,
    RemoveKey(String),
    History,
    DisableHistory,
    Back,
}

fn entry(label: impl Into<String>, setting: Setting) -> (String, Action) {
    (label.into(), Action::Setting(setting))
}

pub(super) fn on_off(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

impl App {
    pub(super) fn mark_palette(&mut self) {
        if let Some(m) = &mut self.menu {
            m.kind = Kind::Palette;
        }
    }

    fn stored_theme(&self, scope: Scope) -> Theme {
        let p = &self.preferences;
        let global = p
            .global
            .theme
            .unwrap_or_else(|| Theme::legacy(self.profile.light));
        match scope {
            Scope::Application => global,
            Scope::Repository => p.local.theme.unwrap_or(global),
        }
    }

    pub(super) fn theme(&self) -> Theme {
        if let Some(Action::Setting(Setting::Apply(theme))) =
            self.menu.as_ref().and_then(Menu::current)
        {
            return *theme;
        }
        self.stored_theme(Scope::Repository)
    }

    pub(super) fn line_numbers(&self) -> LineNumbers {
        let p = &self.preferences;
        p.local
            .numbers
            .or(p.global.numbers)
            .unwrap_or(self.profile.line_numbers)
    }

    pub(super) fn set_icons(&mut self, option: &str) -> Result<()> {
        let icons = match option {
            "" => !self.icons,
            "nerd" | "on" => true,
            "plain" | "off" => false,
            _ => bail!("Use :icons nerd or :icons plain"),
        };
        self.preferences
            .update(Scope::Application, |p| p.icons = Some(icons))?;
        self.icons = self.preferences.icons();
        self.notice = if self.icons != icons {
            "Saved · repository or FORKROCK_ICONS overrides the application".into()
        } else if icons {
            "Nerd Fonts · :icons plain for text".into()
        } else {
            "Text icons · :icons nerd to restore".into()
        };
        Ok(())
    }

    pub(super) fn open_settings(&mut self) {
        self.show_settings(Scope::Application);
    }

    pub(super) fn show_settings(&mut self, scope: Scope) {
        let p = &self.preferences;
        let local = scope == Scope::Repository;
        let values = if local { &p.local } else { &p.global };
        let icons = values.icons.or(p.global.icons).unwrap_or(p.legacy_icons);
        let numbers = values
            .numbers
            .or(p.global.numbers)
            .unwrap_or(self.profile.line_numbers);
        let split = values.split.or(p.global.split).unwrap_or(false);
        let wrap = values.wrap.or(p.global.wrap).unwrap_or(false);
        let mouse = values.mouse.or(p.global.mouse).unwrap_or(true);
        let keys = if local {
            &self.profile.keys
        } else {
            &p.global.keys
        };
        let row = |name: &str, value: &str, set: bool, action| {
            let mark = if local && set { "* " } else { "" };
            entry(format!("{name}\t{mark}{value}"), action)
        };
        let items = vec![
            entry(format!("Scope\t{} · Tab", scope.label()), Setting::Scope),
            (
                "AI · Connections & models\tApplication ›".into(),
                Action::Ai(ai_setup::Command::Profiles),
            ),
            row(
                "Appearance · Theme",
                self.stored_theme(scope).name(),
                values.theme.is_some(),
                Setting::Theme,
            ),
            row(
                "Appearance · Icons",
                if icons { "Nerd Fonts" } else { "Plain" },
                values.icons.is_some(),
                Setting::Icons,
            ),
            row(
                "Diff · Line numbers",
                numbers.label(),
                values.numbers.is_some(),
                Setting::Numbers,
            ),
            row(
                "Diff · Default view",
                if split { "Split" } else { "Unified" },
                values.split.is_some(),
                Setting::Split,
            ),
            row(
                "Diff · Wrap long lines",
                on_off(wrap),
                values.wrap.is_some(),
                Setting::Wrap,
            ),
            row(
                "Input · Mouse capture",
                on_off(mouse),
                values.mouse.is_some(),
                Setting::Mouse,
            ),
            row(
                "Input · Keyboard shortcuts",
                &format!("{} custom ›", keys.len()),
                false,
                Setting::Keys,
            ),
            entry(
                format!(
                    "Privacy · Search history\t{} · Repo",
                    on_off(!self.profile.no_history)
                ),
                Setting::History,
            ),
            (
                "Tools · External tools\tApplication ›".into(),
                Action::Command("project tools".into()),
            ),
            (
                "Tools · Configure tool\tApplication ›".into(),
                Action::Input(Mode::Command, "project tool ".into()),
            ),
            (
                "Git · Repository settings\t›".into(),
                Action::Main(menubar::Main::Settings),
            ),
            (
                "Git · Ignore rules\t›".into(),
                Action::Ignore(ignore::Command::Manage(ops::ignore::Scope::Project)),
            ),
        ];
        let previous = self
            .menu
            .take()
            .filter(|m| matches!(m.kind, Kind::Settings(_)));
        self.menu(format!("Settings · {}", scope.label()), items);
        let menu = self.menu.as_mut().unwrap();
        menu.kind = Kind::Settings(scope);
        if let Some(previous) = previous {
            let index = previous.visible.get(previous.selected);
            menu.query = previous.query;
            menu.filter();
            menu.selected = menu
                .visible
                .iter()
                .position(|i| Some(i) == index)
                .unwrap_or(0);
        }
    }

    pub(super) fn choose_theme(&mut self) {
        let scope = if self.preferences.local.theme.is_some() {
            Scope::Repository
        } else {
            Scope::Application
        };
        self.open_themes(scope);
    }

    fn submenu(&mut self, kind: Kind, title: String, items: Vec<(String, Action)>) {
        let parent = self.menu.take().and_then(|m| {
            if matches!(m.kind, Kind::Settings(_)) {
                Some(Box::new(m))
            } else {
                m.parent
            }
        });
        self.menu(title, items);
        let m = self.menu.as_mut().unwrap();
        m.parent = parent;
        m.kind = kind;
    }

    fn open_themes(&mut self, scope: Scope) {
        let current = self.stored_theme(scope);
        let (filter, query) = self
            .menu
            .as_ref()
            .and_then(|m| match m.kind {
                Kind::Themes(_, filter) => Some((filter, m.query.clone())),
                _ => None,
            })
            .unwrap_or_default();
        let items = Theme::ALL
            .into_iter()
            .map(|theme| {
                let tone = if theme.is_light() { "Light" } else { "Dark" };
                let selected = if theme == current { "✓ " } else { "" };
                entry(
                    format!("{}\t{selected}{tone}", theme.name()),
                    Setting::Apply(theme),
                )
            })
            .collect();
        self.submenu(
            Kind::Themes(scope, filter),
            format!("Theme · {}", scope.label()),
            items,
        );
        let m = self.menu.as_mut().unwrap();
        m.query = query;
        m.filter();
        m.selected = m
            .visible
            .iter()
            .position(|&i| Theme::ALL[i] == current)
            .unwrap_or(0);
    }

    pub(super) fn close_menu(&mut self) {
        self.menu = self
            .menu
            .take()
            .and_then(|m| m.parent.map(|parent| *parent));
        if let Some(Kind::Settings(scope)) = self.menu.as_ref().map(|m| m.kind) {
            self.show_settings(scope);
        }
    }

    pub(super) fn reset_setting(&mut self) -> Result<()> {
        let Some(Action::Setting(setting)) = self.menu.as_ref().and_then(Menu::current) else {
            return Ok(());
        };
        let setting = setting.clone();
        self.change_option(Scope::Repository, &setting, true)
    }

    fn change_option(&mut self, scope: Scope, setting: &Setting, reset: bool) -> Result<()> {
        let p = &self.preferences;
        let values = if scope == Scope::Repository {
            &p.local
        } else {
            &p.global
        };
        let update = match setting {
            Setting::Theme if reset && values.theme.is_some() => {
                self.preferences.update(scope, |p| p.theme = None)
            }
            Setting::Icons if !reset || values.icons.is_some() => {
                let next =
                    (!reset).then(|| !values.icons.or(p.global.icons).unwrap_or(p.legacy_icons));
                self.preferences.update(scope, |p| p.icons = next)
            }
            Setting::Mouse if !reset || values.mouse.is_some() => {
                let next = (!reset).then(|| !values.mouse.or(p.global.mouse).unwrap_or(true));
                self.preferences.update(scope, |p| p.mouse = next)
            }
            Setting::Split if !reset || values.split.is_some() => {
                let next = (!reset).then(|| !values.split.or(p.global.split).unwrap_or(false));
                self.preferences.update(scope, |p| p.split = next)
            }
            Setting::Wrap if !reset || values.wrap.is_some() => {
                let next = (!reset).then(|| !values.wrap.or(p.global.wrap).unwrap_or(false));
                self.preferences.update(scope, |p| p.wrap = next)
            }
            Setting::Numbers if !reset || values.numbers.is_some() => {
                let next = (!reset).then(|| {
                    values
                        .numbers
                        .or(p.global.numbers)
                        .unwrap_or(self.profile.line_numbers)
                        .next_mode()
                });
                self.preferences.update(scope, |p| p.numbers = next)
            }
            _ => return Ok(()),
        };
        update?;
        match setting {
            Setting::Icons => self.icons = self.preferences.icons(),
            Setting::Mouse => self.mouse_enabled = self.preferences.mouse(),
            Setting::Split => self.place.split = self.preferences.split(),
            Setting::Wrap => {
                self.place.wrap = self.preferences.wrap();
                self.place.horizontal = 0;
            }
            _ => {}
        }
        self.show_settings(scope);
        Ok(())
    }

    pub(super) fn confirm_disable_history(&mut self) {
        self.submenu(
            Kind::Privacy,
            "Clear recent searches?".into(),
            vec![
                entry("Cancel · keep history", Setting::Back),
                entry("Clear recent and disable history", Setting::DisableHistory),
            ],
        );
    }

    pub(super) fn setting_action(&mut self, option: Setting) -> Result<()> {
        let kind = self.menu.as_ref().context("Settings closed")?.kind;
        let scope = kind.scope().unwrap_or(Scope::Repository);
        match option {
            Setting::Scope => match kind {
                Kind::Settings(s) => self.show_settings(s.other()),
                Kind::Themes(s, _) => self.open_themes(s.other()),
                Kind::Bindings(s) => self.open_bindings(s.other()),
                _ => {}
            },
            Setting::Back => self.close_menu(),
            Setting::Theme => self.open_themes(scope),
            Setting::Apply(theme) => {
                let result = self.preferences.update(scope, |p| p.theme = Some(theme));
                self.close_menu();
                result.context("Theme was not saved")?;
                if scope == Scope::Application && self.preferences.local.theme.is_some() {
                    self.notice =
                        "Application theme saved · this repository has an override".into();
                }
            }
            Setting::Keys => self.open_bindings(scope),
            Setting::AddKey => {
                self.menu = None;
                self.open_editor(Mode::Binding(scope), String::new());
            }
            Setting::RemoveKey(key) => {
                self.change_binding(scope, &key, false)?;
                self.open_bindings(scope);
            }
            Setting::History if !self.profile.no_history => self.confirm_disable_history(),
            Setting::DisableHistory => {
                self.save(|p| {
                    p.no_history = true;
                    p.recent.clear();
                })?;
                self.close_menu();
            }
            Setting::History => {
                self.save(|p| p.no_history = false)?;
                self.show_settings(scope);
            }
            Setting::Icons | Setting::Mouse | Setting::Split | Setting::Wrap | Setting::Numbers => {
                self.change_option(scope, &option, false)?;
            }
        }
        Ok(())
    }

    pub(super) fn effective_bindings(&self) -> BTreeMap<String, String> {
        let mut keys = self.preferences.global.keys.clone();
        keys.extend(self.profile.keys.clone());
        keys
    }

    pub(super) fn open_bindings(&mut self, scope: Scope) {
        let keys = if scope == Scope::Application {
            &self.preferences.global.keys
        } else {
            &self.profile.keys
        };
        let mut items = vec![entry("Add or replace shortcut…", Setting::AddKey)];
        items.extend(keys.iter().map(|(key, target)| {
            entry(
                format!("Remove {key} → {target}"),
                Setting::RemoveKey(key.clone()),
            )
        }));
        self.submenu(
            Kind::Bindings(scope),
            format!("Keyboard shortcuts · {}", scope.label()),
            items,
        );
    }

    pub(super) fn change_binding(&mut self, scope: Scope, text: &str, map: bool) -> Result<()> {
        let mut keys = text.split_whitespace();
        let key = keys
            .next()
            .context("Use :map KEY ACTION-KEY or :unmap KEY")?;
        ensure!(
            key.chars().count() == 1 && !":?q".contains(key),
            "Choose one key. Keep :, ? and q available."
        );
        let to = if map {
            Some(
                keys.next()
                    .filter(|s| s.chars().count() == 1)
                    .context("Choose one action key")?,
            )
        } else {
            None
        };
        ensure!(keys.next().is_none(), "Expected a single key");
        let change = |bindings: &mut BTreeMap<String, String>| {
            if let Some(action) = to {
                bindings.insert(key.into(), action.into());
            } else {
                bindings.remove(key);
            }
        };
        match scope {
            Scope::Repository => self.save(|p| change(&mut p.keys)),
            Scope::Application => self.preferences.update(scope, |p| change(&mut p.keys)),
        }
    }
}
