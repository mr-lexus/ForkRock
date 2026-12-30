//! Repository, branch and network menus. Interactive writes use the same
//! review and journal as typed commands. Background Fetch has its own consent.
use super::fetch::FetchAction;
use super::*;
use forkrock::profile::SyncPreference;

#[derive(Clone, Debug)]
pub(super) enum Nav {
    Switch(String),
    CompareBranches,
    Compare(String),
    Track(String),
    Publish {
        branch: String,
        remote: String,
    },
    Sync {
        expected: Option<Arc<Upstream>>,
        action: Sync,
    },
    Fetch(FetchAction),
    CompareUpstream(bool),
    UpstreamOverview(String),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Sync {
    Push,
    Pull,
    Integrate(SyncPreference),
}

#[derive(Default)]
pub(super) enum Pending {
    #[default]
    None,
    Branch(branches::FollowUp),
    Pull(Arc<Upstream>, Option<SyncPreference>),
    EnableFetch(ops::FetchSource),
    Ai(ai::Connection),
    Publish {
        branch: String,
        remote: String,
        oid: String,
    },
    Remember(SyncPreference),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Upstream {
    local: String,
    tracking: String,
    remote: String,
    destination: String,
}

pub(super) fn git_text(repo: &Repo, args: &[&str]) -> Result<String> {
    let output = forkrock::repository::output(&repo.root, args)?;
    String::from_utf8(output).context("Git names must be valid UTF-8 for this action")
}

impl Upstream {
    fn read(repo: &Repo, branch: &str) -> Result<Option<Self>> {
        let local = format!("refs/heads/{branch}");
        let record = git_text(
            repo,
            &[
                "for-each-ref",
                "--format=%(refname)%00%(upstream)%00%(upstream:remotename)%00%(upstream:remoteref)",
                &local,
            ],
        )?;
        let parts: Vec<_> = record.trim_end_matches('\n').split('\0').collect();
        let [name, tracking, remote, destination] = parts.as_slice() else {
            bail!("No matching branch. Refresh and retry");
        };
        ensure!(*name == local, "Local branch changed. Refresh and retry");
        let Some(suffix) = destination.strip_prefix("refs/heads/") else {
            return Ok(None);
        };
        // The fetch backend updates refs/remotes/REMOTE/* only. Don't
        // integrate a stale ref if the remote has a custom mapping.
        if remote.is_empty()
            || *remote == "."
            || *tracking != format!("refs/remotes/{remote}/{suffix}")
        {
            return Ok(None);
        }
        Ok(Some(Self {
            local,
            tracking: tracking.to_string(),
            remote: remote.to_string(),
            destination: destination.to_string(),
        }))
    }

    fn push_spec(&self) -> String {
        if self.local == self.destination {
            self.local.clone()
        } else {
            format!("{}:{}", self.local, self.destination)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Worktrees,
    Resolve,
    Fetch,
    Publish,
    Pull(u64),
    Push(u64),
    Compare(u64, u64),
}

fn counts(status: &Status) -> Option<(u64, u64)> {
    let (a, b) = status.delta.strip_prefix('+')?.split_once(" -")?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn direction(status: &Status) -> Direction {
    if status.oid.is_empty() || status.branch == "(detached)" {
        return Direction::Fetch;
    }
    if status.upstream.is_empty() {
        return Direction::Publish;
    }
    match counts(status) {
        Some((0, 0)) | None => Direction::Fetch,
        Some((0, b)) => Direction::Pull(b),
        Some((a, 0)) => Direction::Push(a),
        Some((a, b)) => Direction::Compare(a, b),
    }
}

impl App {
    pub(super) fn projects_menu(&mut self) -> Result<()> {
        let actions = vec![
            (
                format!("{}New project · absolute path…", self.icon("  ")),
                Action::Input(Mode::Command, "project init ".into()),
            ),
            (
                format!("{}Worktrees", self.icon("  ")),
                Action::Tab(Tab::Worktrees),
            ),
        ];
        let items = projects::choices()?
            .into_iter()
            .map(|(id, label)| {
                (
                    format!("{}{label}", self.icon(" ")),
                    Action::Run(vec!["open".into(), id.to_string()]),
                )
            })
            .collect();
        self.list_menu(
            "Repositories",
            "Search repositories…",
            vec![
                ("Open local repository", Action::Browse { add_only: false }),
                ("Actions ▾", Action::More(actions)),
            ],
            items,
        );
        Ok(())
    }

    pub(super) fn branches_menu(&mut self) -> Result<()> {
        self.ws.validate()?;
        ensure!(!self.ws.repo.bare, "Open a worktree to switch branches");
        let actions = vec![
            (
                format!("{}Manage local and remote branches  F6", self.icon("  ")),
                Action::Tab(Tab::Branches),
            ),
            (
                format!("{}Compare with current branch…", self.icon("  ")),
                Action::Nav(Nav::CompareBranches),
            ),
            (
                format!("{}Worktrees", self.icon("  ")),
                Action::Tab(Tab::Worktrees),
            ),
        ];
        let refs = git_text(
            &self.ws.repo,
            &[
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(refname:lstrip=2)",
                "refs/heads/",
            ],
        )?;
        let mut branches = refs
            .lines()
            .map(|name| (self.local_branch_rank(name), name))
            .collect::<Vec<_>>();
        branches.sort_by_key(|&(rank, _)| rank);
        let mut items = Vec::new();
        let mut previous = None;
        for ((group, _), name) in branches {
            if previous != Some(group) {
                items.push((
                    ["CURRENT", "RECENT", "LOCAL"][group as usize].into(),
                    Action::Heading,
                ));
                previous = Some(group);
            }
            let suffix = if self.ws.status.branch == name {
                String::new()
            } else if let Some(tree) = self.ws.members.iter().find(|tree| tree.branch == name) {
                format!("   · open {}", tree.path.display())
            } else {
                String::new()
            };
            items.push((
                plain_text(&format!(
                    "{}{name}{suffix}",
                    if group == 0 { "● " } else { "  " }
                )),
                Action::Nav(Nav::Switch(name.into())),
            ));
        }
        self.list_menu(
            "Branches",
            "Search branches…",
            vec![
                ("+ New branch", Action::Branch(branches::BranchAction::New)),
                ("Actions ▾", Action::More(actions)),
            ],
            items,
        );
        Ok(())
    }

    fn branch_choices(&mut self, to_track: Option<String>) -> Result<()> {
        self.reference_choices(to_track, None)
    }

    pub(super) fn integration_choices(&mut self, op: &'static str) -> Result<()> {
        self.reference_choices(None, Some(op))
    }

    fn reference_choices(
        &mut self,
        to_track: Option<String>,
        integration: Option<&'static str>,
    ) -> Result<()> {
        let mut args = vec![
            "for-each-ref",
            "--format=%(refname)%00%(symref)",
            "refs/remotes/",
        ];
        if to_track.is_none() {
            args.push("refs/heads/");
        }
        let refs = git_text(&self.ws.repo, &args)?;
        let mut items = Vec::new();
        for row in refs.lines() {
            let Some(name) = row.strip_suffix('\0') else {
                continue;
            };
            let local = name.strip_prefix("refs/heads/");
            if local == Some(self.ws.status.branch.as_str())
                || Self::missing_remote(&self.profile, name)
            {
                continue;
            }
            let display = local.unwrap_or_else(|| name.trim_start_matches("refs/remotes/"));
            let action = if let Some(branch) = &to_track {
                Action::Run(vec!["track".into(), branch.clone(), name.into()])
            } else if let Some(op) = integration {
                Action::Main(menubar::Main::Integrate(op, name.into()))
            } else {
                Action::Nav(Nav::Compare(name.into()))
            };
            let source = if local.is_some() { "local" } else { "remote" };
            items.push((
                plain_text(&format!("{}{display}   · {source}", self.icon("  "))),
                action,
            ));
        }
        ensure!(
            !items.is_empty(),
            "No other branches yet · fetch from a remote first"
        );
        self.menu(
            if let Some(branch) = to_track {
                format!("Set upstream for {}", plain_text(&branch))
            } else if let Some(op) = integration {
                format!("Review {op} · choose branch")
            } else {
                "Compare with HEAD".into()
            },
            items,
        );
        Ok(())
    }

    pub(super) fn switch_branch(&mut self, name: String) -> Result<()> {
        self.ws.validate()?;
        if self.ws.status.branch == name {
            self.tab(Tab::Changes);
        } else if let Some(tree) = self.ws.members.iter().find(|t| t.branch == name) {
            self.switch(self.ws.resolve(tree)?)?;
        } else if self.resolving() {
            self.conflicts_menu()?;
        } else if self.ws.status.changes.is_empty() {
            self.request(vec!["switch".into(), name])?;
        } else {
            self.menu(
                format!("Local changes · switch to {}", plain_text(&name)),
                vec![
                    (
                        format!(
                            "{}Carry compatible edits to {}",
                            self.icon("  "),
                            plain_text(&name)
                        ),
                        Action::Run(vec!["switch".into(), name.clone()]),
                    ),
                    (
                        format!("{}Leave edits here · stash, then switch", self.icon("  ")),
                        Action::Branch(branches::BranchAction::Leave(name)),
                    ),
                    (
                        format!("{}Open another worktree", self.icon("  ")),
                        Action::Tab(Tab::Worktrees),
                    ),
                    ("Cancel".into(), Action::Cancel),
                ],
            );
        }
        Ok(())
    }

    pub(super) fn sync_direction(&self) -> Direction {
        self.direction_for(self.resolving())
    }

    pub(super) fn direction_for(&self, resolving: bool) -> Direction {
        if self.ws.repo.bare {
            Direction::Worktrees
        } else if resolving {
            Direction::Resolve
        } else if self.tracking_missing() {
            Direction::Fetch
        } else {
            direction(&self.ws.status)
        }
    }

    pub(super) fn sync_counts(&self) -> Option<(u64, u64)> {
        if self.tracking_missing() {
            return None;
        }
        counts(&self.ws.status)
    }

    pub(super) fn sync_label(&self) -> String {
        match self.sync_direction() {
            Direction::Worktrees => "Worktrees".into(),
            Direction::Resolve => "Resolve".into(),
            Direction::Fetch => "Fetch".into(),
            Direction::Publish => "Publish".into(),
            Direction::Push(n) => format!("Push ↑{n}"),
            Direction::Pull(n) => format!("Pull ↓{n}"),
            Direction::Compare(a, b) => format!("Compare ↑{a} ↓{b}"),
        }
    }

    pub(super) fn sync_menu(&mut self) -> Result<()> {
        self.ws.validate()?;
        if self.ws.repo.bare {
            self.tab(Tab::Worktrees);
            return Ok(());
        }
        if self.resolving() {
            return self.conflicts_menu();
        }
        let status = &self.ws.status;
        let mut items = Vec::new();
        let remotes = git_text(&self.ws.repo, &["remote"])?;
        let mut title = format!("Sync · {}", plain_text(&status.branch));
        let state = self.sync_direction();
        let upstream = if !status.upstream.is_empty() {
            match Upstream::read(&self.ws.repo, &status.branch)? {
                Some(up) => Some(Arc::new(up)),
                None => {
                    title = "Custom upstream · select a remote".into();
                    None
                }
            }
        } else {
            None
        };
        if let Some(target) = &upstream {
            title = format!("{} · {}", self.sync_label(), plain_text(&status.upstream));
            if self.tracking_missing() {
                title = format!("Upstream unavailable · {}", plain_text(&status.upstream));
            }
            let action = |action| {
                Action::Nav(Nav::Sync {
                    expected: Some(target.clone()),
                    action,
                })
            };
            match state {
                Direction::Pull(n) => items.push((
                    format!("{}Pull ↓{n} · fetch, then review", self.icon("  ")),
                    action(Sync::Pull),
                )),
                Direction::Push(n) => items.push((
                    format!(
                        "{}Push ↑{n} to {}",
                        self.icon("  "),
                        plain_text(&status.upstream)
                    ),
                    action(Sync::Push),
                )),
                Direction::Compare(_, _) => {
                    let pref = Profile::load(&self.ws.repo)?.sync_preference;
                    let mut options = [
                        (SyncPreference::Merge, "Merge · keep existing commits"),
                        (SyncPreference::Rebase, "Rebase · rewrite local commits"),
                    ];
                    if pref == Some(SyncPreference::Rebase) {
                        options.reverse();
                    }
                    for (method, label) in options {
                        let marker = if pref == Some(method) {
                            " · preferred"
                        } else {
                            ""
                        };
                        let glyph = if method == SyncPreference::Merge {
                            "  "
                        } else {
                            "  "
                        };
                        items.push((
                            format!("{}{label}{marker}", self.icon(glyph)),
                            action(Sync::Integrate(method)),
                        ));
                    }
                }
                _ => {}
            }
        } else if state == Direction::Publish {
            for remote in remotes.lines() {
                let name = plain_text(remote);
                items.push((
                    format!(
                        "{}Publish to {name}/{}",
                        self.icon("  "),
                        plain_text(&status.branch)
                    ),
                    Action::Nav(Nav::Publish {
                        branch: status.branch.clone(),
                        remote: remote.into(),
                    }),
                ));
            }
        }
        let mut names = remotes.lines().collect::<Vec<_>>();
        names.sort_by_key(|name| !upstream.as_ref().is_some_and(|up| up.remote == *name));
        for name in names {
            let action = if self.fetch_failed(name) {
                "Retry Fetch"
            } else {
                "Fetch"
            };
            let automatic = if self.profile.fetch.get(name).is_some_and(|p| p.automatic) {
                " · every 5 min"
            } else {
                ""
            };
            items.push((
                format!(
                    "{}{action} {} · last {}{automatic}",
                    self.icon("  "),
                    plain_text(name),
                    self.fetch_age(name)
                ),
                Action::Nav(Nav::Fetch(FetchAction::Options(name.into()))),
            ));
        }
        if let Some(up) = upstream
            && self.sync_counts().is_some()
        {
            items.push((
                format!(
                    "{}Compare HEAD with {}",
                    self.icon("  "),
                    plain_text(&status.upstream)
                ),
                Action::Nav(Nav::UpstreamOverview(up.tracking.clone())),
            ));
        }
        if !remotes.is_empty() && !status.oid.is_empty() && status.branch != "(detached)" {
            items.push((
                format!(
                    "{}Set upstream for {}…",
                    self.icon("  "),
                    plain_text(&status.branch)
                ),
                Action::Nav(Nav::Track(status.branch.clone())),
            ));
        }
        items.push((
            format!("{}Add remote · name and URL…", self.icon("  ")),
            Action::Input(
                Mode::Command,
                if remotes.is_empty() {
                    "remote-add origin "
                } else {
                    "remote-add "
                }
                .into(),
            ),
        ));
        items.push((
            format!("{}Inspect remotes", self.icon("  ")),
            Action::Command("remote-list".into()),
        ));
        self.menu(title, items);
        Ok(())
    }

    pub(super) fn compare_upstream(&mut self, incoming: bool) -> Result<()> {
        self.ws.validate()?;
        ensure!(self.sync_counts().is_some(), "Fetch the upstream first");
        let up = Upstream::read(&self.ws.repo, &self.ws.status.branch)?
            .context("Set an upstream with F4")?;
        self.start_compare(
            up.tracking,
            if incoming {
                compare::View::Incoming
            } else {
                compare::View::Outgoing
            },
        )
    }

    pub(super) fn navigate(&mut self, nav: Nav) -> Result<()> {
        match nav {
            Nav::Fetch(action) => self.fetch_action(action),
            Nav::CompareUpstream(incoming) => self.compare_upstream(incoming),
            Nav::Switch(name) => self.switch_branch(name),
            Nav::CompareBranches => self.branch_choices(None),
            Nav::Track(branch) => {
                ensure!(
                    self.ws.status.branch == branch,
                    "Branch changed. Reopen Sync"
                );
                self.branch_choices(Some(branch))
            }
            Nav::Compare(reference) => self.start_compare(reference, compare::View::RememberBase),
            Nav::UpstreamOverview(reference) => {
                self.start_compare(reference, compare::View::Overview)
            }
            Nav::Publish { branch, remote } => {
                let status = &self.ws.status;
                ensure!(
                    status.branch == branch && direction(status) == Direction::Publish,
                    "Branch changed. Reopen Sync"
                );
                let oid = status.oid.clone();
                self.request(vec![
                    "push".into(),
                    remote.clone(),
                    format!("refs/heads/{branch}"),
                ])?;
                self.navigation = Pending::Publish {
                    branch,
                    remote,
                    oid,
                };
                Ok(())
            }
            Nav::Sync { expected, action } => {
                // Menu entries pin their target when opened. The toolbar resolves it on click.
                let current = Upstream::read(&self.ws.repo, &self.ws.status.branch)?;
                ensure!(
                    expected.is_none() || expected.as_deref() == current.as_ref(),
                    "Upstream changed. Reopen Sync"
                );
                let Some(up) = current else {
                    return self.sync_menu();
                };
                match (action, self.sync_direction()) {
                    (Sync::Push, Direction::Push(_)) => {
                        self.request(vec!["push".into(), up.remote.clone(), up.push_spec()])
                    }
                    (
                        Sync::Pull,
                        Direction::Pull(_)
                        | Direction::Push(_)
                        | Direction::Fetch
                        | Direction::Compare(..),
                    )
                    | (Sync::Integrate(_), Direction::Compare(..)) => {
                        self.request(vec![
                            "fetch".into(),
                            up.remote.clone(),
                            up.destination.clone(),
                        ])?;
                        let method = match action {
                            Sync::Integrate(method) => Some(method),
                            _ => None,
                        };
                        self.navigation = Pending::Pull(Arc::new(up), method);
                        Ok(())
                    }
                    _ => bail!("Branch state changed. Reopen Sync"),
                }
            }
        }
    }

    pub(super) fn after_navigation(&mut self, args: &[String], success: bool) -> Result<()> {
        let pending = std::mem::take(&mut self.navigation);
        if args[0] == "fetch" {
            self.manual_fetch_result(args, success)?;
        }
        if !success {
            if matches!(
                args[0].as_str(),
                "merge"
                    | "ff"
                    | "squash"
                    | "rebase"
                    | "rebase-i"
                    | "cherry-pick"
                    | "revert"
                    | "continue"
                    | "skip"
                    | "stash-pop"
                    | "stash-apply"
                    | "stash-branch"
            ) {
                self.reload_navigation()?;
                if self.resolving() {
                    let pref = if let Pending::Remember(method) = pending {
                        Some(method)
                    } else {
                        None
                    };
                    self.enter_resolver(0, pref);
                }
            }
            return Ok(());
        }
        match pending {
            Pending::Branch(next) => self.follow_branch(next, args)?,
            Pending::Ai(_) => bail!("Review AI settings again"),
            Pending::EnableFetch(_) => bail!("Review automatic Fetch again"),
            Pending::Pull(target, method) => {
                self.reload_navigation()?;
                let status = &self.ws.status;
                ensure!(
                    Some(target.as_ref())
                        == Upstream::read(&self.ws.repo, &status.branch)?.as_ref(),
                    "Fetch completed, but the upstream changed. Review Sync"
                );
                // Never let an outdated behind count turn a pull into an implicit merge.
                match (self.sync_direction(), method) {
                    (Direction::Pull(_), None) => {
                        self.request(vec!["ff".into(), target.tracking.clone()])?
                    }
                    (Direction::Compare(..), Some(method)) => {
                        let op = match method {
                            SyncPreference::Merge => "merge",
                            SyncPreference::Rebase => "rebase",
                        };
                        self.request(vec![op.into(), target.tracking.clone()])?;
                        self.navigation = Pending::Remember(method);
                    }
                    (Direction::Compare(..) | Direction::Pull(_), _) => self.sync_menu()?,
                    _ => {
                        self.notice =
                            "Fetch completed · check the updated branch before continuing".into()
                    }
                }
            }
            Pending::Publish {
                branch,
                remote,
                oid,
            } => {
                self.reload_navigation()?;
                let status = &self.ws.status;
                let reference = format!("refs/remotes/{remote}/{branch}");
                ensure!(
                    status.branch == branch
                        && status.oid == oid
                        && status.upstream.is_empty()
                        && git_text(
                            &self.ws.repo,
                            &["rev-parse", "--verify", "--end-of-options", &reference]
                        )
                        .is_ok_and(|s| s.trim() == oid),
                    "Published. Tracking changed or unavailable · review Sync"
                );
                self.request(vec!["track".into(), branch, reference])?;
            }
            Pending::Remember(method) => {
                self.save(|profile| profile.sync_preference = Some(method))
                    .context("Git operation completed, but the preference could not be saved")?;
            }
            Pending::None => match args[0].as_str() {
                "project"
                    if args
                        .get(1)
                        .is_some_and(|s| matches!(s.as_str(), "init" | "clone")) =>
                {
                    self.reload_navigation()?;
                    self.request(vec![
                        "open".into(),
                        args.last().context("Missing project path")?.clone(),
                    ])?
                }
                "branch" => self.menu(
                    "Branch created",
                    vec![
                        (
                            format!("Switch to {}", plain_text(&args[1])),
                            Action::Nav(Nav::Switch(args[1].clone())),
                        ),
                        ("Stay on this branch".into(), Action::Back),
                    ],
                ),
                "switch" => {
                    self.reload_navigation()?;
                    self.tab(Tab::Changes);
                    self.switched_branch()?;
                }
                "branch-rename" | "branch-delete" => self.branch_updated(args)?,
                "squash" => {
                    self.reload_navigation()?;
                    self.tab(Tab::Changes);
                    if !self.choices.index {
                        self.change_mode();
                    }
                    self.notice = "Squash staged · review the Git index and commit with c".into();
                }
                _ => {}
            },
        }
        Ok(())
    }

    pub(super) fn reload_navigation(&mut self) -> Result<()> {
        // A follow-up preview must not use a status queued before the Git operation.
        self.ws = Workspace::open(self.ws.repo.clone())?;
        self.operation = self.ws.repo.operation();
        self.monitor = Monitor::start(&self.ws);
        self.draft_key = draft_key(&self.ws);
        self.refresh_selection();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn contextual_labels_follow_porcelain_counters() {
        let mut status = Status {
            branch: "main".into(),
            oid: "a".repeat(40),
            ..Default::default()
        };
        assert_eq!(direction(&status), Direction::Publish);
        status.upstream = "origin/main".into();
        for (delta, expected) in [
            ("+0 -0", Direction::Fetch),
            ("+2 -0", Direction::Push(2)),
            ("+0 -3", Direction::Pull(3)),
            ("+2 -3", Direction::Compare(2, 3)),
            ("", Direction::Fetch),
            ("+? -?", Direction::Fetch),
        ] {
            status.delta = delta.into();
            assert_eq!(direction(&status), expected);
        }
        status.upstream.clear();
        status.branch = "(detached)".into();
        assert_eq!(direction(&status), Direction::Fetch);
    }

    fn git(root: &Path, args: &[&str]) -> Result<String> {
        let data = forkrock::repository::output(root, args)?;
        Ok(String::from_utf8(data)?.trim().to_owned())
    }

    #[test]
    fn branch_picker_separates_tools_from_branch_search() -> Result<()> {
        use crate::ui::tests::{isolated_ui_test, screen};
        if !isolated_ui_test(
            "ui::navigation::tests::branch_picker_separates_tools_from_branch_search",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        git(root, &["init", "--template=", "-b", "main"])?;
        git(root, &["config", "user.name", "Test"])?;
        git(root, &["config", "user.email", "user@example.invalid"])?;
        git(root, &["commit", "--allow-empty", "-m", "base"])?;
        git(root, &["branch", "topic"])?;
        git(root, &["branch", "other"])?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.profile.recent_branches = vec!["topic".into()];
        app.branches_menu()?;
        let view = screen(&mut app, 88, 22)?;
        for label in [
            "CURRENT",
            "RECENT",
            "LOCAL",
            "+ New branch",
            "Actions",
            "Search branches",
        ] {
            assert!(view.contains(label), "{view}");
        }
        app.menu_key(KeyCode::Down.into())?;
        assert!(
            matches!(app.menu.as_ref().unwrap().current(), Some(Action::Nav(Nav::Switch(s))) if s == "topic")
        );
        for c in "compare".chars() {
            app.menu_key(KeyCode::Char(c).into())?;
        }
        assert_eq!(app.menu.as_ref().unwrap().count(), 0);
        app.menu_key(KeyCode::Enter.into())?;
        assert!(app.menu.is_some() && app.confirm.is_none());
        let narrow = screen(&mut app, 40, 10)?;
        assert!(narrow.contains("Actions"), "{narrow}");
        let button = app.areas.menu_tools[1];
        app.menu_mouse(event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: button.x,
            row: button.y,
            modifiers: KeyModifiers::NONE,
        })?;
        assert_eq!(app.menu.as_ref().unwrap().title, "Actions");
        app.menu_key(KeyCode::Esc.into())?;
        assert_eq!(app.menu.as_ref().unwrap().query, "compare");
        app.menu_key(KeyCode::F(6).into())?;
        assert!(app.menu.is_none() && app.place.tab == Tab::Branches);
        Ok(())
    }

    fn apply(app: &mut App, op: &str) -> Result<()> {
        let prompt = app.confirm.take().context("Expected a Git review")?;
        assert_eq!(prompt.args[0], op);
        app.ws.validate()?;
        assert_eq!(crate::preview(&app.ws.repo, &prompt.args)?, prompt.preview);
        ops::execute(&app.ws.repo.root, &prompt.args)?;
        app.after_navigation(&prompt.args, true)
    }

    #[test]
    fn compare_actions_are_bound_to_frozen_tips_and_manual_base() -> Result<()> {
        use crate::ui::compare::Compare;
        if !crate::ui::tests::isolated_ui_test(
            "ui::navigation::tests::compare_actions_are_bound_to_frozen_tips_and_manual_base",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        git(root, &["init", "-b", "topic"])?;
        git(root, &["config", "user.name", "Test"])?;
        git(root, &["config", "user.email", "user@example.invalid"])?;
        git(root, &["commit", "--allow-empty", "-m", "base"])?;
        git(root, &["switch", "-c", "develop"])?;
        std::fs::write(root.join("incoming"), "new\n")?;
        git(root, &["add", "incoming"])?;
        git(root, &["commit", "-m", "one incoming"])?;
        git(root, &["remote", "add", "origin", "."])?;
        git(root, &["update-ref", "refs/remotes/origin/topic", "HEAD"])?;
        git(root, &["switch", "topic"])?;
        git(root, &["branch", "--set-upstream-to", "origin/topic"])?;
        git(root, &["commit", "--allow-empty", "-m", "one outgoing"])?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.compare_action(Compare::Open)?;
        assert!(app.profile.comparison_bases.is_empty());
        let pick = app
            .menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .position(|(label, _)| label.contains("develop"))
            .unwrap();
        app.choose_menu(pick)?;
        let until = Instant::now() + Duration::from_secs(10);
        while app.busy.is_some() && Instant::now() < until {
            app.tick()?;
            thread::sleep(Duration::from_millis(10));
        }
        let view = crate::ui::tests::screen(&mut app, 130, 32)?;
        for label in [
            "Only in topic · 1",
            "Only in develop · 1",
            "one incoming",
            "one outgoing",
            "Merge preview",
        ] {
            assert!(view.contains(label), "missing {label} in {view}");
        }
        assert_eq!(
            Profile::load(&app.ws.repo)?.comparison_bases["topic"],
            "refs/heads/develop"
        );
        app.compare_action(Compare::Other)?;
        let selected = app.place.scope.as_ref().unwrap();
        assert_eq!(selected.tip, git(root, &["rev-parse", "develop"])?);
        assert_eq!(
            selected.exclude.as_ref().unwrap(),
            &git(root, &["rev-parse", "topic"])?
        );
        app.restore(true)?;
        app.compare_action(Compare::IncomingFiles)?;
        crate::ui::tests::ready(&mut app)?;
        assert!(app.place.history.pair.is_some());
        assert!(crate::ui::tests::screen(&mut app, 130, 32)?.contains("incoming"));
        app.restore(true)?;
        app.compare_action(Compare::Integrate("merge"))?;
        while app.busy.is_some() && Instant::now() < until {
            app.tick()?;
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            app.confirm
                .as_ref()
                .unwrap()
                .message
                .contains("Merge develop into topic")
        );
        app.action(Action::Cancel)?;
        git(root, &["branch", "-f", "develop", "HEAD"])?;
        let c = app.place.comparison.clone().unwrap();
        assert!(
            app.review_integration(c, Some("merge"), String::new())
                .is_err()
        );
        assert!(app.confirm.is_none());
        assert_eq!(git(root, &["branch", "--show-current"])?, "topic");
        for incoming in [true, false] {
            app.compare_upstream(incoming)?;
            crate::ui::tests::ready(&mut app)?;
            let title = if incoming {
                "one incoming"
            } else {
                "one outgoing"
            };
            assert_eq!(app.log.len(), 1);
            assert_eq!(app.log[0].title, title);
            app.restore(true)?;
            assert_eq!(
                app.place.comparison.as_ref().unwrap().reference,
                "refs/remotes/origin/topic"
            );
            assert_eq!(app.profile.comparison_bases["topic"], "refs/heads/develop");
        }
        app.save(|p| {
            p.fetch
                .entry("origin".into())
                .or_default()
                .missing
                .insert("origin/topic".into());
        })?;
        assert!(app.compare_action(Compare::Integrate("merge")).is_err());
        assert!(app.confirm.is_none());
        assert!(app.check_remote_branch("refs/heads/origin/topic").is_ok());
        Ok(())
    }

    #[test]
    fn branch_panel_history_and_preserved_stash() -> Result<()> {
        if !crate::ui::tests::isolated_ui_test(
            "ui::navigation::tests::branch_panel_history_and_preserved_stash",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        git(root, &["init", "-b", "main"])?;
        git(root, &["config", "user.name", "Test"])?;
        git(root, &["config", "user.email", "user@example.invalid"])?;
        git(root, &["commit", "--allow-empty", "-m", "base"])?;
        git(root, &["branch", "topic"])?;
        git(root, &["remote", "add", "origin", "."])?;
        git(root, &["update-ref", "refs/remotes/origin/review", "HEAD"])?;
        git(
            root,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/review",
            ],
        )?;
        git(root, &["commit", "--allow-empty", "-m", "main only"])?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.tab(Tab::Branches);
        let until = Instant::now() + Duration::from_secs(10);
        while app.rows.is_empty() && Instant::now() < until {
            app.tick()?;
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(app.rows.len(), 3);
        assert_eq!(app.rows[0].title, "main");
        let wide = crate::ui::tests::screen(&mut app, 130, 30)?;
        for label in [
            "Branches",
            "Current",
            "origin/review",
            "View history",
            "Compare with",
        ] {
            assert!(wide.contains(label), "{label}: {wide}");
        }
        for width in 40..86 {
            let frame = crate::ui::tests::screen(&mut app, width, 12)?;
            assert!(frame.contains("Actions"), "width {width}");
        }
        app.place.item = 1;
        app.branch_key(KeyCode::Char('H'))?;
        let spec = app.place.scope.as_ref().unwrap();
        assert_eq!(spec.title, "topic");
        assert_eq!(
            history::tip_log(root, &spec.tip, None, 1, false, &AtomicBool::new(false))?[0].title,
            "base"
        );
        assert_eq!(git(root, &["branch", "--show-current"])?, "main");
        std::fs::write(root.join("note"), "staged")?;
        git(root, &["add", "note"])?;
        std::fs::write(root.join("note"), "disk")?;
        std::fs::write(root.join("other"), "new")?;
        app.reload_navigation()?;
        app.switch_branch("topic".into())?;
        app.choose_menu(1)?;
        apply(&mut app, "stash-push")?;
        apply(&mut app, "switch")?;
        let saved = app.profile.branch_stashes["main"][0].clone();
        assert!(!root.join("note").exists());
        std::fs::write(root.join("third"), "unrelated")?;
        git(root, &["stash", "push", "-u"])?;
        app.reload_navigation()?;
        app.switch_branch("main".into())?;
        apply(&mut app, "switch")?;
        app.choose_menu(0)?;
        assert_eq!(app.confirm.as_ref().unwrap().args[1], saved);
        apply(&mut app, "stash-apply")?;
        assert_eq!(git(root, &["show", ":note"])?, "staged");
        assert_eq!(std::fs::read_to_string(root.join("note"))?, "disk");
        assert_eq!(std::fs::read_to_string(root.join("other"))?, "new");
        assert!(!root.join("third").exists());
        assert_eq!(git(root, &["stash", "list"])?.lines().count(), 2);
        Ok(())
    }

    #[test]
    fn branch_switch_and_conflict_resolution_are_explicit() -> Result<()> {
        if !crate::ui::tests::isolated_ui_test(
            "ui::navigation::tests::branch_switch_and_conflict_resolution_are_explicit",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let path = "two words.txt";
        git(root, &["init", "-b", "main"])?;
        git(root, &["config", "user.email", "navigation@test.invalid"])?;
        git(root, &["config", "user.name", "Navigation"])?;
        let commit = |line: &str| -> Result<()> {
            std::fs::write(root.join(path), line)?;
            git(root, &["add", "--", path])?;
            git(root, &["commit", "-m", line])?;
            Ok(())
        };
        commit("base")?;
        git(root, &["branch", "topic"])?;
        std::fs::write(root.join(path), "draft")?;
        let mut app = App::open(Workspace::open(Repo::discover(root)?)?)?;
        app.switch_branch("topic".into())?;
        assert!(app.confirm.is_none());
        app.choose_menu(0)?;
        assert_eq!(git(root, &["branch", "--show-current"])?, "main");
        apply(&mut app, "switch")?;
        assert_eq!(app.ws.status.branch, "topic");
        assert_eq!(std::fs::read_to_string(root.join(path))?, "draft");
        commit("topic")?;
        git(root, &["checkout", "main"])?;
        commit("ours")?;
        assert!(git(root, &["merge", "topic"]).is_err());
        app.navigation = Pending::Remember(SyncPreference::Merge);
        app.after_navigation(&["merge".into(), "topic".into()], false)?;
        assert_eq!(app.sync_label(), "Resolve");
        assert!(app.resolver.is_some());
        app.resolution_key(KeyCode::Char('o'))?;
        app.resolution_key(KeyCode::Enter)?;
        let review = app.confirm.as_ref().unwrap();
        assert_eq!(review.args, ["resolve", path, "ours"]);
        assert!(review.message.contains("two words.txt") && review.preview.contains("ours"));
        assert!(app.profile.sync_preference.is_none());
        let report = app.resolver.as_ref().unwrap().execute(&app.ws.repo, review);
        app.confirm = None;
        app.after_resolution("resolve", report)?;
        assert_eq!(git(root, &["ls-files", "-u"])?, "");
        assert_eq!(std::fs::read_to_string(root.join(path))?, "ours");
        Ok(())
    }

    #[test]
    fn publish_pull_and_sync_with_different_branch_names() -> Result<()> {
        if !crate::ui::tests::isolated_ui_test(
            "ui::navigation::tests::publish_pull_and_sync_with_different_branch_names",
        )? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("repo");
        git(tmp.path(), &["init", "--bare", "server"])?;
        git(tmp.path(), &["init", "-b", "main", "repo"])?;
        git(&root, &["config", "user.email", "navigation@test.invalid"])?;
        git(&root, &["config", "user.name", "Navigation"])?;
        git(&root, &["commit", "--allow-empty", "-m", "base"])?;
        git(
            &root,
            &[
                "remote",
                "add",
                "origin",
                tmp.path().join("server").to_str().unwrap(),
            ],
        )?;
        let mut app = App::open(Workspace::open(Repo::discover(&root)?)?)?;
        app.sync_menu()?;
        app.choose_menu(0)?;
        apply(&mut app, "push")?;
        assert_eq!(
            app.confirm.as_ref().unwrap().args,
            ["track", "main", "refs/remotes/origin/main"]
        );
        apply(&mut app, "track")?;
        git(
            &root,
            &["update-ref", "refs/remotes/origin/obsolete", "HEAD"],
        )?;
        assert!(
            ops::execute(
                &root,
                &[
                    "fetch".into(),
                    "origin".into(),
                    "refs/heads/obsolete".into()
                ]
            )
            .is_err()
        );

        git(&root, &["branch", "-m", "local"])?;
        git(&root, &["commit", "--allow-empty", "-m", "new work"])?;
        app.reload_navigation()?;
        assert_eq!(app.sync_label(), "Push ↑1");
        app.sync_menu()?;
        app.choose_menu(0)?;
        assert_eq!(
            app.confirm.as_ref().unwrap().args[2],
            "refs/heads/local:refs/heads/main"
        );
        apply(&mut app, "push")?;
        assert_eq!(
            git(&root, &["rev-parse", "HEAD"])?,
            git(&root, &["rev-parse", "origin/main"])?
        );
        assert!(
            git(
                &root,
                &["ls-remote", "--heads", "origin", "refs/heads/local"]
            )?
            .is_empty()
        );
        for other in [
            "refs/heads/local:+refs/heads/main",
            "refs/heads/local:refs/tags/main",
            ":refs/heads/main",
        ] {
            assert!(ops::preview(&root, &["push".into(), "origin".into(), other.into()]).is_err());
        }

        // A sibling produces a commit, then an independent line of work.
        git(&root, &["worktree", "add", "--detach", "../peer", "HEAD"])?;
        let peer = tmp.path().join("peer");
        let advance = || -> Result<()> {
            git(&peer, &["commit", "--allow-empty", "-m", "elsewhere"])?;
            git(&peer, &["push", "origin", "HEAD:refs/heads/main"])?;
            Ok(())
        };
        advance()?;
        app.reload_navigation()?;
        assert_eq!(app.sync_label(), "Pull ↓1");
        app.sync_menu()?;
        app.choose_menu(0)?;
        assert_eq!(
            app.confirm.as_ref().unwrap().args,
            ["fetch", "origin", "refs/heads/main"]
        );
        apply(&mut app, "fetch")?;
        assert_eq!(
            app.confirm.as_ref().unwrap().args,
            ["ff", "refs/remotes/origin/main"]
        );
        apply(&mut app, "ff")?;
        assert_eq!(
            git(&root, &["rev-parse", "HEAD"])?,
            git(&peer, &["rev-parse", "HEAD"])?
        );

        git(&root, &["commit", "--allow-empty", "-m", "local work"])?;
        advance()?;
        app.reload_navigation()?;
        assert_eq!(app.sync_label(), "Compare ↑1 ↓1");
        app.sync_menu()?;
        app.choose_menu(1)?;
        apply(&mut app, "fetch")?;
        assert_eq!(
            app.confirm.as_ref().unwrap().args,
            ["rebase", "refs/remotes/origin/main"]
        );
        app.action(Action::Cancel)?;
        assert!(Profile::load(&app.ws.repo)?.sync_preference.is_none());
        app.sync_menu()?;
        app.choose_menu(0)?;
        apply(&mut app, "fetch")?;
        apply(&mut app, "merge")?;
        assert_eq!(
            Profile::load(&Repo::discover(&peer)?)?.sync_preference,
            Some(SyncPreference::Merge)
        );

        let target = tmp.path().join("new project");
        let create = ["init".to_owned(), target.to_string_lossy().to_string()];
        projects::execute(&app.ws.repo, &create)?;
        assert!(projects::execute(&app.ws.repo, &create).is_err());
        assert!(
            Profile::load(&Repo::discover(&target)?)?
                .sync_preference
                .is_none()
        );
        let choices = projects::choices()?;
        assert_eq!(choices.len(), 1);
        assert_eq!(
            projects::resolve(&choices[0].0.to_string())?,
            Repo::discover(&target)?
        );

        // A second clone has its own preference. Confirm it persists across
        // a real rebase, another divergence and worktree switches.
        git(tmp.path(), &["clone", "-b", "main", "server", "second"])?;
        let second = tmp.path().join("second");
        git(
            &second,
            &["config", "user.email", "navigation@test.invalid"],
        )?;
        git(&second, &["config", "user.name", "Navigation"])?;
        git(&second, &["commit", "--allow-empty", "-m", "second local"])?;
        advance()?;
        git(&second, &["fetch", "origin"])?;
        app.switch(Repo::discover(&second)?)?;
        app.sync_menu()?;
        app.choose_menu(1)?;
        apply(&mut app, "fetch")?;
        apply(&mut app, "rebase")?;
        advance()?;
        git(&second, &["fetch", "origin"])?;
        app.switch(Repo::discover(&peer)?)?;
        assert_eq!(app.profile.sync_preference, Some(SyncPreference::Merge));
        app.switch(Repo::discover(&second)?)?;
        app.reload_navigation()?;
        app.sync_menu()?;
        let first = app.menu.as_ref().unwrap().label(0);
        assert!(
            first.contains("Rebase") && first.contains("preferred"),
            "{first}"
        );
        assert!(app.confirm.is_none());
        Ok(())
    }
}
