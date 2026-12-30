//! Network refresh is independent of the cancellable preview and local status monitor.
use super::*;
use forkrock::{ops::FetchSource, profile::FetchPreference};
use navigation::{Nav, Pending};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

const PERIOD: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug)]
pub(super) enum FetchAction {
    Dropdown,
    Options(String),
    Once(FetchSource),
    Enable(FetchSource),
    Disable(String),
    Stop,
}

struct Job {
    name: String,
    task: Task<Refresh>,
}

enum Refresh {
    Success(FetchSource, BTreeSet<String>),
    PermissionChanged,
}

#[derive(Default)]
pub(super) struct Fetcher {
    job: Option<Job>,
    refresh_view: bool,
    due: BTreeMap<String, Instant>,
    errors: BTreeSet<String>,
    selected: String,
    minute: u64,
}

impl Drop for Fetcher {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.task.cancel.store(true, Ordering::Release);
            let _ = job.task.rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn setting<'a>(profile: &'a mut Profile, source: &FetchSource) -> &'a mut FetchPreference {
    let pref = profile.fetch.entry(source.name.clone()).or_default();
    if pref.fingerprint != source.fingerprint {
        *pref = FetchPreference {
            fingerprint: source.fingerprint.clone(),
            ..Default::default()
        };
    }
    pref
}

impl App {
    pub(super) fn remote_name(&self) -> &str {
        if let Some((name, _)) = self.ws.status.upstream.split_once('/') {
            name
        } else if !self.fetch.selected.is_empty() {
            &self.fetch.selected
        } else if self.profile.fetch.len() == 1 {
            self.profile.fetch.keys().next().unwrap()
        } else {
            ""
        }
    }

    pub(super) fn fetch_age(&self, name: &str) -> String {
        match self.profile.fetch.get(name).and_then(|p| p.last_success) {
            None => "never".into(),
            Some(t) => match now().saturating_sub(t) / 60 {
                0 => "now".into(),
                m @ 1..60 => format!("{m}m"),
                m @ 60..1440 => format!("{}h", m / 60),
                m => format!("{}d", m / 1440),
            },
        }
    }

    pub(super) fn fetch_running(&self) -> bool {
        self.fetch.job.is_some()
    }

    pub(super) fn fetch_failed(&self, name: &str) -> bool {
        self.fetch.errors.contains(name)
    }

    pub(super) fn tracking_missing(&self) -> bool {
        let status = &self.ws.status;
        !status.upstream.is_empty()
            && (status.delta.is_empty()
                || self
                    .profile
                    .fetch
                    .get(self.remote_name())
                    .is_some_and(|p| p.missing.contains(&status.upstream)))
    }

    pub(super) fn fetch_menu(&mut self) -> Result<()> {
        self.open_fetch(false)
    }

    fn open_fetch(&mut self, dropdown: bool) -> Result<()> {
        self.ws.validate()?;
        if let Some(job) = &self.fetch.job {
            self.menu(
                format!("Fetching {}…", plain_text(&job.name)),
                vec![
                    ("Keep fetching".into(), Action::Cancel),
                    (
                        "Stop Fetch".into(),
                        Action::Nav(Nav::Fetch(FetchAction::Stop)),
                    ),
                ],
            );
            return Ok(());
        }
        let names = forkrock::repository::output(&self.ws.repo.root, &["remote"])?;
        let names = std::str::from_utf8(&names)?.lines().collect::<Vec<_>>();
        let current = self.remote_name().to_owned();
        if names.contains(&current.as_str()) {
            return self.fetch_for(&current, dropdown);
        }
        match names.as_slice() {
            [] => self.menu(
                "No remote configured",
                vec![(
                    "Add remote…".into(),
                    Action::Input(Mode::Command, "remote-add origin ".into()),
                )],
            ),
            [name] => return self.fetch_for(name, dropdown),
            _ => self.menu(
                "Fetch from…",
                names
                    .into_iter()
                    .map(|name| {
                        (
                            plain_text(name),
                            Action::Nav(Nav::Fetch(FetchAction::Options(name.into()))),
                        )
                    })
                    .collect(),
            ),
        }
        Ok(())
    }

    fn fetch_for(&mut self, name: &str, dropdown: bool) -> Result<()> {
        let source = FetchSource::read(&self.ws.repo.root, name)?;
        // Opening the arrow must never start a job, even for an approved remote.
        if !dropdown
            && !self.fetch_failed(name)
            && self
                .profile
                .fetch
                .get(name)
                .is_some_and(|p| p.automatic && p.fingerprint == source.fingerprint)
        {
            return self.start_fetch(name.to_owned(), None);
        }
        self.fetch_options(source)
    }

    fn fetch_options(&mut self, source: FetchSource) -> Result<()> {
        let name = &source.name;
        let pref = self.profile.fetch.get(name);
        let changed = pref.is_some_and(|p| p.fingerprint != source.fingerprint);
        let label = if self.fetch_failed(name) {
            "Retry Fetch"
        } else {
            "Fetch once"
        };
        let mut items = vec![(
            format!("{label} · {name}"),
            Action::Nav(Nav::Fetch(FetchAction::Once(source.clone()))),
        )];
        let automatic = pref.is_some_and(|p| p.automatic) && !changed;
        let (caption, setting) = if automatic {
            (
                "Disable automatic Fetch",
                FetchAction::Disable(name.clone()),
            )
        } else {
            (
                "Enable automatic Fetch every 5 min…",
                FetchAction::Enable(source.clone()),
            )
        };
        items.push((caption.into(), Action::Nav(Nav::Fetch(setting))));
        items.push((
            "Manual Fetch · sign in using Git…".into(),
            Action::Run(vec!["fetch".into(), name.clone()]),
        ));
        let prefix = if changed { "Address changed" } else { "Fetch" };
        self.menu(
            format!("{prefix} · {name} · {}", plain_text(&source.display)),
            items,
        );
        Ok(())
    }

    pub(super) fn fetch_action(&mut self, action: FetchAction) -> Result<()> {
        match action {
            FetchAction::Dropdown => {
                self.open_fetch(true)?;
                let menu = self.menu.as_mut().context("Expected Fetch options")?;
                menu.dropdown = true;
                menu.items
                    .push(("Sync options  F4".into(), Action::Command("sync".into())));
                menu.filter();
            }
            FetchAction::Options(name) => {
                let source = FetchSource::read(&self.ws.repo.root, &name)?;
                self.fetch_options(source)?;
            }
            FetchAction::Once(source) => self.start_fetch(source.name.clone(), Some(source))?,
            FetchAction::Enable(source) => {
                self.request(vec!["fetch".into(), source.name.clone()])?;
                let prompt = self.confirm.as_mut().context("Review Fetch access")?;
                prompt.message = format!(
                    "Allow automatic Fetch for {} in this project and its worktrees?\nOn open and every 5 minutes. No automatic pull or push.\n\n{}",
                    plain_text(&source.name),
                    prompt.message,
                );
                self.navigation = Pending::EnableFetch(source);
            }
            FetchAction::Disable(name) => {
                self.save(|profile| {
                    if let Some(pref) = profile.fetch.get_mut(&name) {
                        pref.automatic = false;
                    }
                })?;
                self.fetch.due.remove(&name);
                if let Some(job) = &self.fetch.job
                    && job.name == name
                {
                    job.task.cancel.store(true, Ordering::Release);
                }
                self.notice = format!("Automatic Fetch disabled · {name}");
            }
            FetchAction::Stop => {
                if let Some(job) = &self.fetch.job {
                    job.task.cancel.store(true, Ordering::Release);
                }
            }
        }
        Ok(())
    }

    pub(super) fn approve_fetch(&mut self, source: FetchSource) -> Result<()> {
        ensure!(
            FetchSource::read(&self.ws.repo.root, &source.name)? == source,
            "Fetch destination changed. Review access again"
        );
        self.save(|profile| setting(profile, &source).automatic = true)?;
        self.start_fetch(source.name, None)
    }

    fn start_fetch(&mut self, name: String, once: Option<FetchSource>) -> Result<()> {
        ensure!(!self.fetch_running(), "Fetch is already running");
        let repo = self.ws.repo.clone();
        self.fetch.selected.clone_from(&name);
        self.fetch.due.insert(name.clone(), Instant::now() + PERIOD);
        self.fetch.job = Some(Job {
            name: name.clone(),
            task: Task::start(false, move |cancel| {
                repo.verify()?;
                let source = if let Some(source) = once {
                    source
                } else {
                    let source = FetchSource::read(&repo.root, &name)?;
                    // Another window may have withdrawn approval since we opened.
                    let profile = Profile::load(&repo)?;
                    if !profile
                        .fetch
                        .get(&name)
                        .is_some_and(|p| p.automatic && p.fingerprint == source.fingerprint)
                    {
                        return Ok(Refresh::PermissionChanged);
                    }
                    source
                };
                let missing = source.refresh(&repo.root, cancel)?;
                Ok(Refresh::Success(source, missing))
            }),
        });
        self.dirty = true;
        Ok(())
    }

    pub(super) fn manual_fetch_result(&mut self, args: &[String], success: bool) -> Result<()> {
        let name = &args[1];
        self.fetch.selected.clone_from(name);
        if !success {
            self.fetch.errors.insert(name.clone());
            return Ok(());
        }
        let source = FetchSource::read(&self.ws.repo.root, name)?;
        self.save(|profile| {
            let pref = setting(profile, &source);
            pref.last_success = Some(now());
            if let Some(branch) = args.get(2).and_then(|s| s.strip_prefix("refs/heads/")) {
                pref.missing.remove(&format!("{name}/{branch}"));
            }
        })?;
        self.fetch.errors.remove(name);
        Ok(())
    }

    pub(super) fn poll_fetch(&mut self) -> Result<()> {
        let minute = now() / 60;
        if minute != self.fetch.minute {
            self.fetch.minute = minute;
            self.dirty = true;
        }
        if let Some(job) = &self.fetch.job {
            let result = match job.task.rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                other => other.context("Fetch worker stopped").and_then(|r| r),
            };
            let name = job.name.clone();
            self.fetch.job = None;
            self.monitor.refresh();
            self.dirty = true;
            match result {
                Ok(Refresh::Success(source, missing)) => {
                    // New remote refs and publication changes need not move HEAD or affect status.
                    self.fetch.refresh_view =
                        matches!(self.place.tab, Tab::Branches | Tab::History);
                    let unavailable = missing.contains(&self.ws.status.upstream);
                    self.save(|profile| {
                        let pref = setting(profile, &source);
                        pref.last_success = Some(now());
                        pref.missing = missing;
                    })?;
                    if self.fetch.errors.remove(&name)
                        && self.notice.starts_with(&format!("Fetch {name} "))
                    {
                        self.notice.clear();
                    }
                    if self.editor.is_none() && self.confirm.is_none() && self.notice.is_empty() {
                        self.notice = if unavailable {
                            "Upstream not advertised · check tracking before sync".into()
                        } else {
                            format!("Fetched {name}")
                        };
                    }
                }
                Ok(Refresh::PermissionChanged) => {
                    let old = self.profile.fetch.get(&name).map(|p| p.fingerprint.clone());
                    self.save(|p| {
                        if let Some(pref) = p.fetch.get_mut(&name)
                            && Some(&pref.fingerprint) == old.as_ref()
                            && pref.automatic
                        {
                            p.fetch.remove(&name);
                        }
                    })?;
                    self.notice = format!("Fetch {name} paused · review access with F5");
                    self.fetch.errors.insert(name);
                }
                Err(error) => {
                    self.notice = format!("Fetch {name} · {error} · F5 Retry");
                    self.fetch.errors.insert(name);
                }
            }
        }
        if self.ws.repo.bare
            || self.ws.unavailable.is_some()
            || self.menu.is_some()
            || self.confirm.is_some()
            || self.editor.is_some()
            || self.busy.as_ref().is_some_and(|j| j.write)
        {
            return Ok(());
        }
        if self.fetch.refresh_view {
            // populate() replaces the foreground job. Let it finish and preserve the selection.
            if self.busy.is_some() || self.deferred.is_some() || self.resolver.is_some() {
                return Ok(());
            }
            self.fetch.refresh_view = false;
            match self.place.tab {
                Tab::Branches => self.populate(),
                Tab::History if self.place.history.pair.is_none() => {
                    self.place.selected_oid = self.current_oid();
                    self.populate();
                }
                _ => {}
            }
        }
        let time = Instant::now();
        if let Some((name, _)) = self.profile.fetch.iter().find(|(name, p)| {
            p.automatic && self.fetch.due.get(*name).is_none_or(|due| time >= *due)
        }) {
            self.start_fetch(name.clone(), None)?;
        }
        Ok(())
    }
}

#[test]
fn fetch_updates_open_branches_and_history_without_moving_head() -> Result<()> {
    use crate::ui::tests::{isolated_ui_test, ready};
    use forkrock::repository::output as git;
    use history::Publication;

    if !isolated_ui_test("ui::fetch::fetch_updates_open_branches_and_history_without_moving_head")?
    {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("client");
    let server = tmp.path().join("origin.git");
    let url = server.to_str().unwrap();
    git(
        tmp.path(),
        &["init", "--bare", "--template=", "-b", "main", "origin.git"],
    )?;
    git(tmp.path(), &["init", "--template=", "-b", "main", "client"])?;
    git(&root, &["config", "user.email", "fetch@test.invalid"])?;
    git(&root, &["config", "user.name", "Fetch"])?;
    git(&root, &["commit", "--allow-empty", "-m", "base"])?;
    git(&root, &["remote", "add", "origin", url])?;
    git(&root, &["push", "-u", "origin", "main"])?;
    git(&root, &["commit", "--allow-empty", "-m", "local"])?;
    let mut app = App::open(Workspace::open(Repo::discover(&root)?)?)?;
    let fetch = |app: &mut App| -> Result<()> {
        app.fetch_menu()?;
        app.choose_menu(0)?;
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.fetch_running() || app.fetch.refresh_view {
            ensure!(Instant::now() < deadline, "Fetch timed out");
            app.tick()?;
            thread::sleep(Duration::from_millis(15));
        }
        ready(app)
    };
    app.tab(Tab::Branches);
    ready(&mut app)?;
    let has_topic = |app: &App| app.branches.iter().any(|b| b.name() == "origin/topic");
    assert!(!has_topic(&app));
    git(&server, &["branch", "topic"])?;
    fetch(&mut app)?;
    assert!(has_topic(&app));

    app.tab(Tab::History);
    ready(&mut app)?;
    let selected = app.current_oid().context("Expected selected commit")?;
    assert_eq!(app.log[0].publication, Some(Publication::Local));
    // Publish from the server side so the client's origin/main stays at the base.
    git(
        &server,
        &["fetch", root.to_str().unwrap(), "main:refs/heads/main"],
    )?;
    fetch(&mut app)?;
    assert_eq!(app.log[0].publication, Some(Publication::Published));
    assert_eq!(app.current_oid(), Some(selected));
    Ok(())
}

#[cfg(test)]
mod tests;
