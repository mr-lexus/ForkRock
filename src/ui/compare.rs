//! The upstream and the chosen comparison base are independent. In particular,
//! inspecting incoming commits must never replace a saved base.
use super::*;
use forkrock::profile::SyncPreference;
use navigation::{Nav, Pending};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    Integrate(&'static str),
    RememberBase,
    Overview,
    Outgoing,
    Incoming,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Compare {
    Open,
    Choose,
    Local,
    Other,
    Files,
    IncomingFiles,
    Direct,
    Forecast,
    Integrate(&'static str),
    Menu,
}

impl App {
    pub(super) fn start_compare(&mut self, reference: String, side: View) -> Result<()> {
        self.ws.validate()?;
        self.check_remote_branch(&reference)?;
        ensure!(
            !self.ws.repo.bare && !self.ws.status.oid.is_empty(),
            "Choose a worktree with a commit"
        );
        self.page("Compare", "Reading branch tips…");
        self.place.cmd = vec!["branch-compare".into(), reference.clone()];
        let root = self.ws.repo.root.clone();
        self.job(false, move |cancel| {
            Ok(Response::Compared(
                Arc::new(history::compare_branches(&root, &reference, cancel)?),
                side,
            ))
        });
        Ok(())
    }

    pub(super) fn accept_compare(&mut self, c: Arc<history::Comparison>, side: View) -> Result<()> {
        if side == View::RememberBase
            && !c.branch.is_empty()
            && self.profile.comparison_bases.get(c.current_name()) != Some(&c.reference)
        {
            self.save(|p| {
                p.comparison_bases
                    .insert(c.current_name().to_owned(), c.reference.clone());
            })?;
        }
        let title = format!(
            "Compare · {} {} ↔ {} {}",
            c.current_name(),
            short_id(&c.head),
            c.other_name(),
            short_id(&c.other)
        );
        self.preview = Preview::from(&title, &c.summary);
        self.place.comparison = Some(c);
        match side {
            View::Integrate(op)
                if self.editor.is_none() && self.menu.is_none() && self.confirm.is_none() =>
            {
                self.compare_action(Compare::Integrate(op))?
            }
            View::Integrate(_) => self.notice = "Review the comparison to integrate".into(),
            View::Incoming => self.compare_action(Compare::Other)?,
            View::Outgoing => self.compare_action(Compare::Local)?,
            View::RememberBase | View::Overview => {}
        }
        Ok(())
    }

    pub(super) fn compare_menu(&mut self) -> Result<()> {
        use Compare::*;
        let c = self
            .place
            .comparison
            .as_ref()
            .context("Select a comparison first")?;
        let (ours, theirs) = (plain_text(c.current_name()), plain_text(c.other_name()));
        let mut items: Vec<_> = [
            (format!("Only in {ours} · {} commits", c.left), Local),
            (format!("Only in {theirs} · {} commits", c.right), Other),
            (format!("Changes since base · {ours}"), Files),
            (format!("Changes since base · {theirs}"), IncomingFiles),
            (format!("Direct diff · {theirs} → {ours}"), Direct),
            ("Merge preview".into(), Forecast),
            ("Choose another branch…".into(), Choose),
        ]
        .into_iter()
        .map(|(s, a)| (s, Action::Compare(a)))
        .collect();
        if !c.bases.is_empty() && !c.branch.is_empty() && c.right > 0 {
            if c.left == 0 {
                items.push((
                    format!("Fast-forward {ours} to {theirs}…"),
                    Action::Compare(Integrate("ff")),
                ));
            }
            for (method, label) in [
                ("merge", format!("Merge {theirs} into {ours}…")),
                ("squash", format!("Squash {theirs} into {ours}…")),
                ("rebase", format!("Rebase {ours} onto {theirs}…")),
            ] {
                let preferred = matches!(
                    (method, self.profile.sync_preference),
                    ("merge", Some(SyncPreference::Merge))
                        | ("rebase", Some(SyncPreference::Rebase))
                );
                items.push((
                    if preferred {
                        format!("{label} · preferred")
                    } else {
                        label
                    },
                    Action::Compare(Integrate(method)),
                ));
            }
        }
        items.push(("Back  Ctrl+O".into(), Action::Back));
        self.menu("Compare branches", items);
        Ok(())
    }

    pub(super) fn compare_action(&mut self, action: Compare) -> Result<()> {
        use Compare::*;
        match action {
            Open => {
                if let Some(base) = self.profile.comparison_bases.get(&self.ws.status.branch)
                    && !Self::missing_remote(&self.profile, base)
                    && navigation::git_text(
                        &self.ws.repo,
                        &["show-ref", "--verify", "--hash", base],
                    )
                    .is_ok()
                {
                    return self.start_compare(base.clone(), View::Overview);
                }
                return self.navigate(Nav::CompareBranches);
            }
            Choose => return self.navigate(Nav::CompareBranches),
            Menu => return self.compare_menu(),
            _ => {}
        }
        let c = self.place.comparison.clone().context("Reopen Compare")?;
        match action {
            Local | Other => {
                let (title, tip, exclude, count) = if action == Other {
                    (c.other_name(), &c.other, &c.head, c.right)
                } else {
                    (c.current_name(), &c.head, &c.other, c.left)
                };
                if count == 0 {
                    self.notice = format!("No unique commits in {}", plain_text(title));
                } else {
                    self.show_branch_log(branches::LogScope {
                        tip: tip.clone(),
                        exclude: Some(exclude.clone()),
                        title: format!("Only {title} · {count}"),
                    });
                }
            }
            Files | IncomingFiles | Direct => {
                let from = if action == Direct {
                    &c.other
                } else {
                    ensure!(
                        c.bases.len() == 1,
                        "Select direct diff · no unique common ancestor"
                    );
                    &c.bases[0]
                };
                let to = if action == IncomingFiles {
                    &c.other
                } else {
                    &c.head
                };
                let source = if action == Direct {
                    c.other_name()
                } else {
                    "Common base"
                };
                let target = if action == IncomingFiles {
                    c.other_name()
                } else {
                    c.current_name()
                };
                self.show_range_files(from.clone(), to.clone(), format!("{source} → {target}"));
            }
            Forecast | Integrate(_) => {
                let root = self.ws.repo.root.clone();
                let verb = match action {
                    Integrate(v) => Some(v),
                    _ => None,
                };
                if let Some(v) = verb {
                    self.ws.validate()?;
                    self.check_remote_branch(&c.reference)?;
                    ensure!(
                        !c.branch.is_empty() && !c.bases.is_empty(),
                        "Select a branch with a common ancestor"
                    );
                    ensure!(
                        self.ws.status.changes.is_empty() && self.ws.repo.operation().is_none(),
                        "Commit or stash local edits and finish any current operation first"
                    );
                    ensure!(c.right > 0, "Already up to date");
                    ensure!(
                        v != "ff" || c.left == 0,
                        "Branches diverged · use Merge or Rebase"
                    );
                }
                self.job(false, move |cancel| {
                    let forecast = c.forecast(&root, cancel)?;
                    Ok(Response::Forecast(c, verb, forecast))
                });
            }
            Open | Choose | Menu => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn review_integration(
        &mut self,
        c: Arc<history::Comparison>,
        op: Option<&'static str>,
        forecast: String,
    ) -> Result<()> {
        let Some(op) = op else {
            self.page("Merge preview", &forecast);
            return Ok(());
        };
        if self.editor.is_some() || self.menu.is_some() || self.confirm.is_some() {
            bail!("Reopen Compare to review the operation");
        }
        self.check_remote_branch(&c.reference)?;
        c.validate(&self.ws.repo.root, &AtomicBool::new(false))?;
        let (target, current) = (plain_text(c.other_name()), plain_text(c.current_name()));
        let intent = match op {
            "ff" => format!("Fast-forward {current} to {target}"),
            "merge" => format!("Merge {target} into {current} · create a merge commit"),
            "squash" => format!(
                "Squash {target} into {current} · review staged result and commit separately"
            ),
            "rebase" => format!(
                "Rebase {current} onto {target} · rewrite local commits\nA merge forecast cannot predict every replay conflict."
            ),
            _ => bail!("Unknown integration method"),
        };
        self.request(vec![op.into(), c.other.clone()])?;
        let prompt = self.confirm.as_mut().context("Missing confirmation")?;
        prompt.message = clean(&format!(
            "{intent}\n{} unique here · {} unique there\n\n{forecast}\n\n{}",
            c.left, c.right, prompt.message
        ));
        self.navigation = match op {
            "merge" => Pending::Remember(SyncPreference::Merge),
            "rebase" => Pending::Remember(SyncPreference::Rebase),
            _ => Pending::None,
        };
        Ok(())
    }
}
