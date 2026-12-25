//! The main menu uses the same actions, previews and confirmations as the toolbar.
use super::*;

#[cfg(test)]
mod tests;
use branches::BranchAction;
use compare::View;
use navigation::{Direction, Nav, Sync, git_text};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Root,
    File,
    Edit,
    View,
    Repository,
    Branch,
    Help,
}

impl Section {
    pub const ALL: [Self; 6] = [
        Self::File,
        Self::Edit,
        Self::View,
        Self::Repository,
        Self::Branch,
        Self::Help,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Root => "Menu",
            Self::File => "File",
            Self::Edit => "Edit",
            Self::View => "View",
            Self::Repository => "Repository",
            Self::Branch => "Branch",
            Self::Help => "Help",
        }
    }

    pub fn adjacent(self, next: bool) -> Self {
        let n = Self::ALL.len();
        let i = Self::ALL
            .iter()
            .position(|&s| s == self)
            .unwrap_or(if next { n - 1 } else { 0 });
        Self::ALL[(i + if next { 1 } else { n - 1 }) % n]
    }
}

#[derive(Clone)]
pub(super) enum Main {
    Preferences,
    Settings,
    Diagnostics,
    Copy,
    Paste,
    SelectAll,
    Clear,
    Resize(i16),
    Zoom,
    Filter,
    Forget,
    Link(&'static str),
    Rename,
    Delete,
    Discard,
    Update,
    Choose(&'static str),
    Integrate(&'static str, String),
}

fn input(prefix: &str) -> Action {
    Action::Input(Mode::Command, prefix.to_owned())
}
fn command(text: &str) -> Action {
    Action::Command(text.to_owned())
}
fn project(verb: &str) -> Action {
    Action::Run(vec!["project".into(), verb.into()])
}

impl App {
    pub(super) fn open_bar(&mut self, section: Section) -> Result<()> {
        use Action::{Main as Item, Unavailable};
        use Main::*;
        use Section::*;
        let attached = self.ws.status.branch != "(detached)" && !self.ws.status.oid.is_empty();
        let on_branch = |action| {
            if attached {
                action
            } else {
                Unavailable("Choose a local branch first")
            }
        };
        let dirty = !self.ws.status.changes.is_empty();
        let editing = self.editor.is_some();
        let mut items: Vec<(String, Action)> = if editing && !matches!(section, Edit | Root) {
            vec![(
                "Finish editing first".into(),
                Unavailable("Esc returns to your text"),
            )]
        } else {
            match section {
                Root => Section::ALL
                    .iter()
                    .map(|&s| (format!("{}\t›", s.title()), Action::Bar(s)))
                    .collect(),
                File => vec![
                    ("New repository…".into(), input("project init ")),
                    ("Add local repository…".into(), input("project add ")),
                    ("Clone repository…".into(), input("project clone ")),
                    ("Open repository…\tF2".into(), command("repos")),
                    ("Preferences…".into(), Item(Preferences)),
                    ("Quit\tq".into(), command("quit")),
                ],
                Edit if editing => vec![
                    ("Copy text".into(), Item(Copy)),
                    ("Paste".into(), Item(Paste)),
                    ("Select all\tCtrl+A".into(), Item(SelectAll)),
                    ("Clear field\tCtrl+U".into(), Item(Clear)),
                ],
                Edit => vec![
                    ("Edit commit message\tc".into(), Action::Draft),
                    (
                        "Copy selected lines\ty".into(),
                        if self.preview.lines.is_empty() {
                            Unavailable("Open a diff or file first")
                        } else {
                            Item(Copy)
                        },
                    ),
                    (
                        "Select all lines".into(),
                        if self.preview.lines.is_empty() {
                            Unavailable("Open a diff or file first")
                        } else {
                            Item(SelectAll)
                        },
                    ),
                    (
                        "Select / clear files\tX".into(),
                        if self.place.tab == Tab::Changes {
                            Action::All
                        } else {
                            Unavailable("Open Changes first")
                        },
                    ),
                    ("Find or filter\t/".into(), Action::Filter),
                    (
                        "Search history\tSpace /".into(),
                        Action::Input(Mode::Search, self.place.query.clone()),
                    ),
                ],
                View => vec![
                    ("Changes\t1".into(), Action::Tab(Tab::Changes)),
                    ("History\t2".into(), Action::Tab(Tab::History)),
                    ("Repository list\tF2".into(), command("repos")),
                    ("Branches list\tF6".into(), Action::Tab(Tab::Branches)),
                    ("Worktrees list\t3".into(), Action::Tab(Tab::Worktrees)),
                    ("Go to summary\tc".into(), Action::Draft),
                    ("Show stashed changes".into(), command("stash-list")),
                    (
                        if self.place.filter.is_empty() {
                            "Filter changes…"
                        } else {
                            "Clear changes filter"
                        }
                        .into(),
                        Item(Filter),
                    ),
                    ("Split / unified diff\tD".into(), command("split")),
                    ("Toggle pane zoom\tCtrl+W z".into(), Item(Zoom)),
                    ("Expand active pane".into(), Item(Resize(5))),
                    ("Contract active pane".into(), Item(Resize(-5))),
                    ("Reset layout\tCtrl+W =".into(), command("layout reset")),
                    ("Refresh\tCtrl+R".into(), command("refresh")),
                ],
                Repository => {
                    let sync = |action| {
                        Action::Nav(Nav::Sync {
                            expected: None,
                            action,
                        })
                    };
                    let push = match self.sync_direction() {
                        Direction::Push(_) => sync(Sync::Push),
                        Direction::Publish | Direction::Compare(..) => command("sync"),
                        _ => Unavailable("No local commits to push"),
                    };
                    vec![
                        ("Push…".into(), push),
                        (
                            "Pull…".into(),
                            if self.ws.status.upstream.is_empty() {
                                command("sync")
                            } else {
                                sync(Sync::Pull)
                            },
                        ),
                        ("Fetch…\tF5".into(), command("fetch")),
                        ("Synchronize…\tF4".into(), command("sync")),
                        ("Remove from list…".into(), Item(Forget)),
                        ("View on GitHub".into(), Item(Link("repo"))),
                        ("Open in terminal".into(), project("shell")),
                        ("Show in file manager".into(), project("files")),
                        ("Open in editor".into(), project("edit")),
                        ("Open with…".into(), input("project open-with ")),
                        ("Create issue on GitHub…".into(), Item(Link("issue"))),
                        ("New worktree…".into(), input("wt-add ")),
                        ("Repository settings…".into(), Item(Settings)),
                    ]
                }
                Branch => vec![
                    ("New branch…".into(), Action::Branch(BranchAction::New)),
                    ("Rename current branch…".into(), on_branch(Item(Rename))),
                    ("Delete merged branch…".into(), Item(Delete)),
                    (
                        "Discard all changes…".into(),
                        if dirty {
                            Item(Discard)
                        } else {
                            Unavailable("No changes to discard")
                        },
                    ),
                    (
                        "Stash all changes…".into(),
                        if dirty {
                            Action::Run(vec!["stash-push".into(), "untracked".into()])
                        } else {
                            Unavailable("No changes to stash")
                        },
                    ),
                    (
                        "Update from default branch…".into(),
                        on_branch(Item(Update)),
                    ),
                    (
                        "Compare to branch…".into(),
                        Action::Nav(Nav::CompareBranches),
                    ),
                    (
                        "Merge into current…".into(),
                        on_branch(Item(Choose("merge"))),
                    ),
                    (
                        "Squash and merge…".into(),
                        on_branch(Item(Choose("squash"))),
                    ),
                    (
                        "Rebase current branch…".into(),
                        on_branch(Item(Choose("rebase"))),
                    ),
                    ("Compare on GitHub".into(), on_branch(Item(Link("compare")))),
                    (
                        "View branch on GitHub".into(),
                        on_branch(Item(Link("branch"))),
                    ),
                    (
                        "Preview pull request\tF7".into(),
                        on_branch(Action::Compare(compare::Compare::Open)),
                    ),
                    ("Create pull request…".into(), on_branch(Item(Link("pr")))),
                ],
                Help => vec![
                    ("Keyboard shortcuts\t?".into(), command("help")),
                    ("Project and tool guide".into(), command("project")),
                    ("Browser links guide".into(), command("link")),
                    ("Diagnostics".into(), Item(Diagnostics)),
                    (
                        format!("About ForkRock {}", env!("CARGO_PKG_VERSION")),
                        Item(Diagnostics),
                    ),
                ],
            }
        };
        // An open editor retains its text and can only run editing actions.
        if editing && section == Root {
            items.retain(|(_, action)| matches!(action, Action::Bar(Edit)));
        }
        self.menu(section.title(), items);
        if let Some(menu) = &mut self.menu {
            menu.section = Some(section);
        }
        Ok(())
    }

    pub(super) fn main_action(&mut self, item: Main) -> Result<()> {
        use Main::*;
        match item {
            Preferences => self.menu(
                "Preferences",
                vec![
                    ("Light / dark theme".into(), command("theme")),
                    ("Nerd Fonts / plain text".into(), command("icons")),
                    ("Custom key bindings".into(), command("keys")),
                    ("Configure external tool…".into(), input("project tool ")),
                    ("Show configured tools".into(), command("project tools")),
                    ("Toggle search history".into(), command("privacy")),
                ],
            ),
            Settings => self.menu(
                "Repository settings",
                vec![
                    ("List remotes".into(), command("remote-list")),
                    ("Add remote…".into(), input("remote-add ")),
                    ("Change remote URL…".into(), input("remote-url ")),
                    ("Rename remote…".into(), input("remote-rename ")),
                    ("Remove remote…".into(), input("remote-remove ")),
                    (
                        "Set upstream…".into(),
                        Action::Nav(Nav::Track(self.ws.status.branch.clone())),
                    ),
                    ("Automatic Fetch…".into(), command("fetch")),
                    ("Project tools".into(), command("project tools")),
                ],
            ),
            Diagnostics => self.diagnostics()?,
            Copy => {
                if let Some(e) = &self.editor {
                    ensure!(!e.text.is_empty(), "Nothing to copy");
                    self.request(vec!["project".into(), "copy".into(), e.text.clone()])?;
                } else {
                    self.copy_lines()?
                }
            }
            Paste => {
                let text = projects::clipboard_text(&self.ws.repo)?;
                let e = self.editor.as_mut().context("Open a text field first")?;
                e.insert(&clean(&text));
            }
            SelectAll => {
                if let Some(e) = &mut self.editor {
                    e.select_all = true;
                } else {
                    self.place.focus = true;
                    self.place.anchor = Some(0);
                    self.place.cursor = self.preview.lines.len().saturating_sub(1);
                }
            }
            Clear => self
                .editor
                .as_mut()
                .context("Open a text field first")?
                .edit(KeyCode::Char('u'), true),
            Resize(delta) => {
                let d = if self.place.focus { -delta } else { delta };
                self.set_width(self.width().saturating_add_signed(d));
                self.store_width()?;
            }
            Zoom => self.place.zoom = !self.place.zoom,
            Filter => {
                if self.place.tab != Tab::Changes {
                    self.tab(Tab::Changes);
                }
                if self.place.filter.is_empty() {
                    self.open_editor(Mode::Filter, String::new());
                } else {
                    self.place.filter.clear();
                    self.place.item = 0;
                    self.rows();
                    self.soon();
                }
            }
            Forget => {
                let key = self
                    .ws
                    .repo
                    .root
                    .to_str()
                    .context("Choose a project by number")?
                    .to_owned();
                self.request(vec!["project".into(), "forget".into(), key])?;
            }
            Link(kind) => self.browser_action(kind)?,
            Rename | Delete => {
                let rename = matches!(item, Rename);
                let mut items = Vec::new();
                for b in branches::read_branches(&self.ws.repo)?
                    .into_iter()
                    .filter(|b| b.local())
                {
                    if rename && b.name() == self.ws.status.branch {
                        return self.branch_action(BranchAction::Rename(b));
                    }
                    if !rename && !self.ws.members.iter().any(|w| w.branch == b.name()) {
                        items.push((
                            plain_text(b.name()),
                            Action::Branch(BranchAction::Delete(b)),
                        ));
                    }
                }
                ensure!(
                    !items.is_empty(),
                    "No available local branch · open worktrees are protected"
                );
                self.menu("Delete merged branch", items);
            }
            Discard => self.open_discard_all(),
            Update => {
                let reference = self
                    .default_branch()?
                    .context("Default branch unknown · choose Merge into current…")?;
                self.start_compare(reference, View::Integrate("merge"))?;
            }
            Choose(op) => self.integration_choices(op)?,
            Integrate(op, reference) => self.start_compare(reference, View::Integrate(op))?,
        }
        Ok(())
    }

    fn diagnostics(&mut self) -> Result<()> {
        let version = env!("CARGO_PKG_VERSION");
        let git = crate::check_git()?;
        let root = self.ws.repo.root.display();
        let branch = &self.ws.status.branch;
        let width = self.areas.tabs.width;
        let tmux = std::env::var_os("TMUX").is_some();
        let report = format!(
            "ForkRock {version}\n{git}\n\nProject   {root}\nBranch    {branch}\nWidth     {width}\ntmux      {tmux}\n\nF9 menu    ? keyboard help    Esc back"
        );
        self.page("About ForkRock", &report);
        Ok(())
    }

    fn default_branch(&self) -> Result<Option<String>> {
        let remote = if self.remote_name().is_empty() {
            "origin"
        } else {
            self.remote_name()
        };
        let name = format!("refs/remotes/{remote}/HEAD");
        let text = git_text(
            &self.ws.repo,
            &[
                "for-each-ref",
                "--format=%(refname)%00%(symref)",
                &name,
                "refs/heads/main",
                "refs/heads/master",
            ],
        )?;
        for row in text.lines() {
            if let Some((r, target)) = row.split_once('\0')
                && r == name
                && !target.is_empty()
            {
                return Ok(Some(target.into()));
            }
        }
        let mut local = text
            .lines()
            .filter_map(|s| s.strip_suffix('\0'))
            .filter(|r| matches!(*r, "refs/heads/main" | "refs/heads/master"));
        let first = local.next();
        Ok(first.filter(|_| local.next().is_none()).map(str::to_owned))
    }

    fn browser_action(&mut self, kind: &str) -> Result<()> {
        let names = git_text(&self.ws.repo, &["remote"])?;
        let mut items = Vec::new();
        for remote in names.lines() {
            let mut args = vec!["link".to_owned(), remote.to_owned(), kind.to_owned()];
            if matches!(kind, "pr" | "compare") {
                args.push(self.ws.status.branch.clone());
                if let Some(base) = self
                    .profile
                    .comparison_bases
                    .get(&self.ws.status.branch)
                    .or_else(|| self.place.comparison.as_ref().map(|c| &c.reference))
                {
                    let prefix = format!("refs/remotes/{remote}/");
                    if let Some(name) = base
                        .strip_prefix(&prefix)
                        .or_else(|| base.strip_prefix("refs/heads/"))
                    {
                        args.push(name.to_owned());
                    }
                }
            }
            items.push((plain_text(remote), Action::Run(args)));
        }
        ensure!(
            !items.is_empty(),
            "Configure a remote in Repository settings first"
        );
        if items.len() == 1 {
            self.action(items.remove(0).1)?;
        } else {
            self.menu("Open on GitHub · choose remote", items);
        }
        Ok(())
    }
}
