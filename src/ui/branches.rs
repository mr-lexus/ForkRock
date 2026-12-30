//! Branch browsing and explicit multi-step workflows. All writes still use the
//! regular operation preview, confirmation, journal and Git's own checks.
use super::*;
use navigation::{Nav, Pending, git_text};

#[derive(Clone)]
pub(super) struct LogScope {
    pub title: String,
    pub tip: String,
    pub exclude: Option<String>,
}

#[derive(Debug)]
pub(super) struct Branch {
    pub reference: String,
    pub oid: String,
    pub upstream: String,
    pub tracking: String,
    pub subject: String,
    pub date: String,
}

impl Branch {
    pub fn local(&self) -> bool {
        self.reference.starts_with("refs/heads/")
    }
    pub fn name(&self) -> &str {
        self.reference
            .strip_prefix("refs/heads/")
            .or_else(|| self.reference.strip_prefix("refs/remotes/"))
            .unwrap_or(&self.reference)
    }
    pub fn check(&self, repo: &Repo) -> Result<()> {
        ensure!(
            git_text(
                repo,
                &["rev-parse", "--verify", "--end-of-options", &self.reference]
            )?
            .trim()
                == self.oid,
            "Branch changed · refresh with Ctrl+R"
        );
        Ok(())
    }
}

#[derive(Clone)]
pub(super) enum BranchAction {
    New,
    From(Arc<Branch>),
    Rename(Arc<Branch>),
    Delete(Arc<Branch>),
    Switch(Arc<Branch>),
    Log(Arc<Branch>),
    Leave(String),
    Restore(String, String),
}

pub(super) enum BranchInput {
    Create { base: String, track: Option<String> },
    Rename(Arc<Branch>),
}

pub(super) enum FollowUp {
    Track {
        remote: String,
        oid: String,
    },
    OfferSwitch(String),
    Leave {
        branch: String,
        target: String,
        before: Vec<String>,
    },
    Restore(String, String),
}

fn parse_refs(text: &str) -> Vec<Arc<Branch>> {
    text.lines()
        .filter_map(|row| {
            let mut parts = row.splitn(7, '\0');
            let reference = parts.next()?.to_owned();
            if !parts.next()?.is_empty() {
                return None;
            }
            let oid = parts.next()?.to_owned();
            let upstream = parts.next()?.to_owned();
            let tracking = parts
                .next()?
                .replace("ahead ", "↑")
                .replace("behind ", "↓")
                .replace(", ", " ");
            Some(Arc::new(Branch {
                reference,
                oid,
                upstream,
                tracking,
                date: parts.next()?.to_owned(),
                subject: plain_text(parts.next()?),
            }))
        })
        .collect()
}

fn stashes(repo: &Repo) -> Result<Vec<String>> {
    Ok(git_text(repo, &["stash", "list", "--format=%H"])?
        .lines()
        .map(str::to_owned)
        .collect())
}

pub(super) fn read_branches(repo: &Repo) -> Result<Vec<Arc<Branch>>> {
    let text = git_text(
        repo,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%00%(symref)%00%(objectname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(committerdate:relative)%00%(subject)",
            "refs/heads/",
            "refs/remotes/",
        ],
    )?;
    Ok(parse_refs(&text))
}

impl App {
    pub(super) fn missing_remote(profile: &Profile, reference: &str) -> bool {
        reference.strip_prefix("refs/remotes/").is_some_and(|name| {
            profile
                .fetch
                .values()
                .any(|server| server.missing.contains(name))
        })
    }

    pub(super) fn check_remote_branch(&self, reference: &str) -> Result<()> {
        if reference.starts_with("refs/remotes/") {
            ensure!(
                !Self::missing_remote(&Profile::load(&self.ws.repo)?, reference),
                "Branch missing on remote · Fetch again or choose another branch"
            );
        }
        Ok(())
    }

    pub(super) fn load_branches(&mut self) {
        let repo = self.ws.repo.clone();
        // Keep the current row on refresh, but never let a late load retarget a menu action.
        self.job(false, move |_| {
            Ok(Response::Branches(read_branches(&repo)?))
        });
    }

    pub(super) fn install_branches(&mut self, mut branches: Vec<Arc<Branch>>) {
        let selected = match self.target() {
            Some(Target::Branch(b)) => Some(b.reference.clone()),
            _ => None,
        };
        branches.sort_by_key(|b| self.branch_rank(b));
        self.branches = branches;
        self.rows();
        if let Some(selected) = selected
            && let Some(n) = self
                .rows
                .iter()
                .position(|row| matches!(&row.target,Target::Branch(b) if b.reference==selected))
        {
            self.place.item = n;
        }
    }

    fn branch_rank(&self, b: &Branch) -> (u8, usize) {
        if !b.local() {
            (3, 0)
        } else {
            self.local_branch_rank(b.name())
        }
    }

    pub(super) fn local_branch_rank(&self, name: &str) -> (u8, usize) {
        if name == self.ws.status.branch {
            (0, 0)
        } else if let Some(n) = self.profile.recent_branches.iter().position(|s| s == name) {
            (1, n)
        } else {
            (2, 0)
        }
    }

    pub(super) fn branch_rows(&self) -> Vec<Row> {
        self.branches
            .iter()
            .map(|b| {
                let key = ["Current", "Recent", "Local", "Remote"][self.branch_rank(b).0 as usize];
                let hint = if Self::missing_remote(&self.profile, &b.reference) {
                    "gone".into()
                } else if !b.local() {
                    String::new()
                } else if self
                    .ws
                    .members
                    .iter()
                    .any(|t| t.branch == b.name() && t.path != self.ws.repo.root)
                {
                    "open".into()
                } else if b.upstream.is_empty() {
                    "local".into()
                } else if b.tracking.is_empty() {
                    "✓".into()
                } else {
                    b.tracking.clone()
                };
                Row {
                    key: key.to_string(),
                    title: b.name().to_owned(),
                    hint,
                    target: Target::Branch(b.clone()),
                }
            })
            .collect()
    }

    pub(super) fn branch_items(&self, b: &Arc<Branch>) -> Vec<(String, Action)> {
        use BranchAction::*;
        let current = b.local() && b.name() == self.ws.status.branch;
        let mut items = Vec::new();
        let mut add = |icon: &str, label: &str, action| {
            items.push((format!("{}{label}", self.icon(icon)), action))
        };
        if current {
            add("  ", "Sync / Publish", Action::Command("sync".into()));
        } else {
            let label = if !b.local() {
                "Create tracking branch…"
            } else if self.ws.members.iter().any(|t| t.branch == b.name()) {
                "Open worktree"
            } else {
                "Switch branch"
            };
            add("  ", label, Action::Branch(Switch(b.clone())));
        }
        add("  ", "View history", Action::Branch(Log(b.clone())));
        if current {
            add("  ", "Compare with…", Action::Nav(Nav::CompareBranches));
        } else {
            add(
                "  ",
                "Compare with current",
                Action::Nav(Nav::Compare(b.reference.clone())),
            );
        }
        add(
            "  ",
            "New branch from here…",
            Action::Branch(From(b.clone())),
        );
        if b.local() {
            add("  ", "Rename…", Action::Branch(Rename(b.clone())));
            if !current {
                add(
                    "  ",
                    "Delete merged branch…",
                    Action::Branch(Delete(b.clone())),
                );
            } else {
                add(
                    "  ",
                    "Set upstream…",
                    Action::Nav(Nav::Track(b.name().into())),
                );
                if let Some(saved) = self.profile.branch_stashes.get(b.name()) {
                    for oid in saved.iter().rev() {
                        add(
                            "  ",
                            &format!("Restore edits · {}", short_id(oid)),
                            Action::Branch(Restore(b.name().into(), oid.clone())),
                        );
                    }
                }
            }
        }
        items
    }

    pub(super) fn branch_actions(&mut self) -> Result<()> {
        let (title, mut actions) = if let Some(Target::Branch(b)) = self.target() {
            (plain_text(b.name()), self.branch_items(&b))
        } else {
            ("Branches".into(), vec![])
        };
        actions.extend([
            (
                "New branch from HEAD…".into(),
                Action::Branch(BranchAction::New),
            ),
            (
                "Filter branches  /".into(),
                Action::Input(Mode::Filter, self.place.filter.clone()),
            ),
            ("Refresh  Ctrl+R".into(), Action::Command("refresh".into())),
            ("Back  Ctrl+O".into(), Action::Back),
        ]);
        self.menu(title, actions);
        Ok(())
    }

    pub(super) fn branch_key(&mut self, code: KeyCode) -> Result<()> {
        if code == KeyCode::Char('n') {
            return self.branch_action(BranchAction::New);
        }
        let Some(Target::Branch(b)) = self.target() else {
            bail!("Select a branch")
        };
        match code {
            KeyCode::Char('s') => self.branch_action(BranchAction::Switch(b)),
            KeyCode::Char('H') => self.branch_action(BranchAction::Log(b)),
            KeyCode::Char('C') if b.local() && b.name() == self.ws.status.branch => {
                self.navigate(Nav::CompareBranches)
            }
            KeyCode::Char('C') => self.navigate(Nav::Compare(b.reference.clone())),
            _ => Ok(()),
        }
    }

    pub(super) fn new_branch_from(&mut self, base: String) {
        self.branch_input = Some(BranchInput::Create { base, track: None });
        self.open_editor(Mode::BranchName, String::new());
    }

    pub(super) fn branch_action(&mut self, action: BranchAction) -> Result<()> {
        use BranchAction::*;
        self.ws.validate()?;
        match action {
            New => {
                ensure!(
                    !self.ws.status.oid.is_empty(),
                    "Create the first commit first"
                );
                self.new_branch_from(self.ws.status.oid.clone());
            }
            From(b) => {
                b.check(&self.ws.repo)?;
                self.new_branch_from(b.oid.clone());
            }
            Rename(b) => {
                let name = b.name().to_string();
                self.branch_input = Some(BranchInput::Rename(b));
                self.open_editor(Mode::BranchName, name);
            }
            Delete(b) => {
                b.check(&self.ws.repo)?;
                ensure!(
                    !self.ws.members.iter().any(|m| m.branch == b.name()),
                    "Branch is open in a worktree"
                );
                self.request(vec!["branch-delete".into(), b.name().into()])?;
            }
            Switch(b) => {
                b.check(&self.ws.repo)?;
                if b.local() {
                    return self.switch_branch(b.name().into());
                }
                self.check_remote_branch(&b.reference)?;
                let names = git_text(&self.ws.repo, &["remote"])?;
                let name = names
                    .lines()
                    .filter_map(|n| b.name().strip_prefix(n)?.strip_prefix('/'))
                    .min_by_key(|s| s.len())
                    .context("Remote no longer configured")?;
                self.branch_input = Some(BranchInput::Create {
                    base: b.oid.clone(),
                    track: Some(b.reference.clone()),
                });
                self.open_editor(Mode::BranchName, name.into());
            }
            Log(b) => {
                b.check(&self.ws.repo)?;
                self.show_branch_log(LogScope {
                    tip: b.oid.clone(),
                    exclude: None,
                    title: plain_text(b.name()),
                });
            }
            Leave(target) => {
                let branch = self.ws.status.branch.clone();
                ensure!(
                    branch != "(detached)" && !self.ws.status.oid.is_empty(),
                    "Save changes manually before leaving this checkout"
                );
                let before = stashes(&self.ws.repo)?;
                self.request(vec!["stash-push".into(), "untracked".into()])?;
                self.navigation = Pending::Branch(FollowUp::Leave {
                    branch,
                    target,
                    before,
                });
            }
            Restore(branch, oid) => {
                ensure!(
                    self.ws.status.branch == branch && self.ws.status.changes.is_empty(),
                    "Restore on the original clean branch"
                );
                self.request(vec!["stash-apply".into(), oid.clone(), "index".into()])?;
                self.navigation = Pending::Branch(FollowUp::Restore(branch, oid));
            }
        }
        Ok(())
    }

    pub(super) fn show_branch_log(&mut self, scope: LogScope) {
        self.record();
        self.place = Place {
            tab: Tab::History,
            scope: Some(scope),
            ..self.initial_place()
        };
        self.populate();
    }

    pub(super) fn submit_branch_name(&mut self, name: &str) -> Result<()> {
        ensure!(!name.is_empty(), "Enter a branch name");
        match self.branch_input.take().context("Select a base branch")? {
            BranchInput::Rename(b) => {
                b.check(&self.ws.repo)?;
                self.request(vec!["branch-rename".into(), b.name().into(), name.into()])?;
            }
            BranchInput::Create { base, track } => {
                self.request(vec!["branch".into(), name.into(), base.clone()])?;
                if let Some(remote) = track {
                    self.navigation = Pending::Branch(FollowUp::Track { remote, oid: base });
                }
            }
        }
        Ok(())
    }

    pub(super) fn follow_branch(&mut self, next: FollowUp, args: &[String]) -> Result<()> {
        self.reload_navigation()?;
        match next {
            FollowUp::Track { remote, oid } => {
                let name = args[1].clone();
                ensure!(
                    git_text(
                        &self.ws.repo,
                        &["rev-parse", "--verify", "--end-of-options", &remote]
                    )?
                    .trim()
                        == oid,
                    "Local branch created but remote moved · review tracking"
                );
                self.request(vec!["track".into(), name.clone(), remote])?;
                self.navigation = Pending::Branch(FollowUp::OfferSwitch(name));
            }
            FollowUp::OfferSwitch(name) => self.switch_branch(name)?,
            FollowUp::Leave {
                branch,
                target,
                before,
            } => {
                let chain = stashes(&self.ws.repo)?;
                ensure!(
                    chain.len() == before.len() + 1 && chain[1..] == before,
                    "Stash changed · review stash-list before switching"
                );
                self.save(|p| {
                    p.branch_stashes
                        .entry(branch.clone())
                        .or_default()
                        .push(chain[0].clone())
                })?;
                ensure!(
                    self.ws.status.branch == branch && self.ws.status.changes.is_empty(),
                    "Changes saved · review checkout before switching"
                );
                self.switch_branch(target)?;
            }
            FollowUp::Restore(branch, oid) => {
                self.save(|p| {
                    if let Some(entries) = p.branch_stashes.get_mut(&branch) {
                        entries.retain(|v| v != &oid);
                    }
                })?;
                self.tab(Tab::Changes);
                self.notice = "Edits restored · stash retained".into();
            }
        }
        Ok(())
    }

    pub(super) fn switched_branch(&mut self) -> Result<()> {
        let branch = self.ws.status.branch.clone();
        self.save(|p| {
            p.recent_branches.retain(|name| name != &branch);
            p.recent_branches.insert(0, branch.clone());
            p.recent_branches.truncate(6);
        })?;
        if let Some(saved) = self.profile.branch_stashes.get(&branch)
            && !saved.is_empty()
            && self.ws.status.changes.is_empty()
        {
            let chain = stashes(&self.ws.repo)?;
            if let Some(oid) = saved.iter().rev().find(|oid| chain.contains(oid)) {
                self.menu(
                    format!("Saved edits · {}", plain_text(&branch)),
                    vec![
                        (
                            format!("Restore {} · keep stash", short_id(oid)),
                            Action::Branch(BranchAction::Restore(branch, oid.clone())),
                        ),
                        ("Later".into(), Action::Cancel),
                    ],
                );
            }
        }
        Ok(())
    }

    pub(super) fn branch_updated(&mut self, args: &[String]) -> Result<()> {
        let old = &args[1];
        self.save(|p| {
            p.recent_branches.retain(|s| s != old);
            if let Some(base) = p.comparison_bases.remove(old)
                && let Some(new) = args.get(2)
            {
                p.comparison_bases.insert(new.clone(), base);
            }
            let reference = format!("refs/heads/{old}");
            p.comparison_bases.retain(|_, r| {
                if *r != reference {
                    return true;
                }
                if let Some(new) = args.get(2) {
                    *r = format!("refs/heads/{new}");
                    true
                } else {
                    false
                }
            });
            if let Some(new) = args.get(2)
                && let Some(mut pending) = p.branch_stashes.remove(old)
            {
                p.branch_stashes
                    .entry(new.clone())
                    .or_default()
                    .append(&mut pending);
            }
        })?;
        self.reload_navigation()?;
        self.tab(Tab::Branches);
        Ok(())
    }
}
