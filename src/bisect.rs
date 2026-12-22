//! Regression searches own a detached linked worktree, never the caller's checkout.
mod runner;
mod store;

use crate::git::git;
use anyhow::{Context, Result, bail, ensure};
use runner::Test;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use store::Store;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Vote {
    Good,
    Bad,
    Skip,
}

impl Vote {
    fn command(&self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Bad => "bad",
            Self::Skip => "skip",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Step {
    oid: String,
    vote: Vote,
}

#[derive(Debug, Serialize, Deserialize)]
enum Phase {
    Starting,
    Marking,
    Checkout(String),
    Ready,
    Testing,
    Finished,
    Resetting,
    Reset,
}

#[derive(Serialize, Deserialize)]
struct Session {
    version: u8,
    id: String,
    owner: String,
    good: String,
    bad: String,
    head: String,
    #[serde(default)]
    checkout_digest: Option<String>,
    phase: Phase,
    steps: Vec<Step>,
    result: Vec<String>,
    probes: Vec<String>,
}

fn command(cwd: &Path) -> Command {
    let mut cmd = git(cwd);
    cmd.args([
        "--no-replace-objects",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "submodule.recurse=false",
    ])
    .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

fn display(data: &[u8]) -> String {
    String::from_utf8_lossy(data)
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

fn output(out: Output) -> Result<Vec<u8>> {
    ensure!(
        out.status.success(),
        "Git {}: {} {}",
        out.status,
        display(&out.stderr),
        display(&out.stdout)
    );
    Ok(out.stdout)
}

fn checked(cwd: &Path, args: &[&str]) -> Result<Vec<u8>> {
    output(command(cwd).args(args).output()?)
}

fn text(cwd: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(checked(cwd, args)?)?
        .trim_end()
        .to_owned())
}

fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64) && oid.bytes().all(|c| c.is_ascii_hexdigit())
}

fn resolve(root: &Path, name: &str) -> Result<String> {
    let oid = text(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{name}^{{commit}}"),
        ],
    )?;
    ensure!(valid_oid(&oid), "Expected a full commit ID");
    Ok(oid)
}

pub fn endpoints(root: &Path, good: &str, bad: &str) -> Result<(String, String)> {
    let good = resolve(root, good)?;
    let bad = resolve(root, bad)?;
    check_range(root, &good, &bad)?;
    Ok((good, bad))
}

fn check_range(root: &Path, good: &str, bad: &str) -> Result<()> {
    ensure!(good != bad, "Good and bad must be different commits");
    ensure!(
        text(root, &["rev-parse", "--is-shallow-repository"])? == "false",
        "History is shallow. Fetch the complete history before starting bisect"
    );
    checked(root, &["merge-base", "--is-ancestor", good, bad])
        .context("Good must be an ancestor of bad. Check a common base first")?;
    Ok(())
}

// Git compares canonical blobs. A clean filter, ident or line-ending conversion
// can hide edits to the actual checkout. Hash the bytes without running another
// filter or reading files outside the checkout through links.
fn hash_file(
    cwd: &Path,
    name: &[u8],
    dirs: &mut BTreeSet<PathBuf>,
    digest: &mut Sha256,
) -> Result<()> {
    #[cfg(unix)]
    let relative = {
        use std::os::unix::ffi::OsStrExt;
        Path::new(std::ffi::OsStr::from_bytes(name))
    };
    #[cfg(windows)]
    let relative = Path::new(std::str::from_utf8(name)?);
    let mut path = cwd.to_owned();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            bail!("Unsafe path in bisect index")
        };
        path.push(name);
        if parts.peek().is_some() && !dirs.contains(&path) {
            store::regular(&path)?;
            dirs.insert(path.clone());
        }
    }
    let meta = path.symlink_metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        digest.update(meta.permissions().mode().to_le_bytes());
    }
    #[cfg(windows)]
    digest.update([u8::from(meta.permissions().readonly())]);
    if meta.is_symlink() {
        digest.update(b"L");
        digest.update(Sha256::digest(
            fs::read_link(path)?.as_os_str().as_encoded_bytes(),
        ));
    } else {
        ensure!(meta.is_file(), "Unexpected file type: {}", path.display());
        #[cfg(windows)]
        store::regular(&path)?;
        digest.update(b"F");
        let mut bytes = Sha256::new();
        io::copy(&mut fs::File::open(path)?, &mut bytes)?;
        digest.update(bytes.finalize());
    }
    Ok(())
}

fn clean(cwd: &Path, removing: bool) -> Result<String> {
    let args: &[&str] = if removing {
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--ignore-submodules=none",
            "--untracked-files=all",
            "--ignored",
        ]
    } else {
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--ignore-submodules=none",
            "--untracked-files=no",
        ]
    };
    ensure!(
        checked(cwd, args)?.is_empty(),
        "Changes in {}. Preserve them before continuing",
        cwd.display()
    );
    let entries = checked(cwd, &["ls-files", "--stage", "-v", "-z"])?;
    let mut digest = Sha256::new();
    digest.update(Sha256::digest(&entries));
    let mut dirs = BTreeSet::new();
    let mut files = BTreeSet::new();
    for entry in entries.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let tab = entry
            .iter()
            .position(|b| *b == b'\t')
            .context("Invalid index entry")?;
        let (header, name) = (&entry[..tab], &entry[tab + 1..]);
        ensure!(
            header.starts_with(b"H ") && header.ends_with(b" 0"),
            "Check sparse, unmerged or hidden index entries before continuing"
        );
        if header.starts_with(b"H 160000 ") {
            ensure!(!removing, "Preserving worktree with submodules");
            continue;
        }
        hash_file(cwd, name, &mut dirs, &mut digest)
            .with_context(|| format!("Cannot verify tracked data in {}", cwd.display()))?;
        if removing {
            files.insert(name);
        }
    }
    if removing {
        // Git's untracked-file listing may omit empty directories or paths
        // it cannot read. Never hand these to worktree remove unchecked.
        let mut dirs = vec![cwd.to_owned()];
        while let Some(dir) = dirs.pop() {
            let mut children = fs::read_dir(&dir)?.peekable();
            ensure!(
                children.peek().is_some(),
                "Preserving empty directory {}",
                dir.display()
            );
            for entry in children {
                let entry = entry?;
                let path = entry.path();
                if path == cwd.join(".git") {
                    continue;
                }
                if entry.file_type()?.is_dir() {
                    store::regular(&path)?;
                    dirs.push(path);
                    continue;
                }
                let relative = path.strip_prefix(cwd)?;
                #[cfg(windows)]
                let relative = relative
                    .to_str()
                    .context("Unsupported worktree filename")?
                    .replace('\\', "/");
                #[cfg(windows)]
                let bytes = relative.as_bytes();
                #[cfg(unix)]
                let bytes = relative.as_os_str().as_encoded_bytes();
                ensure!(
                    files.contains(bytes),
                    "Preserving an untracked path in {}",
                    cwd.display()
                );
            }
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}

impl Session {
    fn start(store: &Store, root: &Path, good: String, bad: String) -> Result<Self> {
        check_range(root, &good, &bad)?;
        let mut s = Self {
            version: 1,
            id: store.new_id()?,
            owner: String::new(),
            good,
            head: bad.clone(),
            bad,
            checkout_digest: None,
            phase: Phase::Starting,
            steps: vec![],
            result: vec![],
            probes: vec![],
        };
        let path = store.path(&s);
        store.save(&s)?;
        output(
            command(root)
                .args(["worktree", "add", "--detach"])
                .arg(&path)
                .arg(&s.bad)
                .output()?,
        )
        .with_context(|| format!("Check worktree registration at {}", path.display()))?;
        s.owner = store.ownership(&s)?.0;
        s.verify_head(store)?;
        s.checkout_digest = Some(clean(&path, false)?);
        store.save(&s)?;
        checked(
            &path,
            &["bisect", "start", "--no-checkout", &s.bad, &s.good, "--"],
        )?;
        s.reconcile(store)?;
        Ok(s)
    }

    fn unchanged(&self, path: &Path, removing: bool) -> Result<()> {
        let expected = self.checkout_digest.as_ref().with_context(|| {
            format!(
                "Unverified checkout at {}. Preserve it and use recover",
                path.display()
            )
        })?;
        ensure!(
            &clean(path, removing)? == expected,
            "Checkout bytes or modes changed in {}. Preserve local work before continuing",
            path.display()
        );
        Ok(())
    }

    fn verify_head(&self, store: &Store) -> Result<()> {
        let path = store.verify(self)?;
        ensure!(
            resolve(&path, "HEAD")? == self.head,
            "HEAD changed. Preserving {}",
            path.display()
        );
        Ok(())
    }

    fn expected(&self) -> (String, BTreeSet<String>) {
        let mut bad = self.bad.clone();
        let mut refs = BTreeSet::from([format!("refs/bisect/good-{0} {0}", self.good)]);
        for step in &self.steps {
            if step.vote == Vote::Bad {
                bad.clone_from(&step.oid);
            } else {
                refs.insert(format!(
                    "refs/bisect/{}-{1} {1}",
                    step.vote.command(),
                    step.oid
                ));
            }
        }
        refs.insert(format!("refs/bisect/bad {bad}"));
        (bad, refs)
    }

    fn check_log(&self, path: &Path) -> Result<()> {
        let log = checked(path, &["bisect", "log"])?;
        let lines = String::from_utf8_lossy(&log);
        let mut commands = lines.lines().filter(|l| l.starts_with("git bisect "));
        let start = commands.next().context("Missing bisect start")?;
        ensure!(
            start.starts_with("git bisect start ")
                && start.contains("--no-checkout")
                && start.contains(&self.good)
                && start.contains(&self.bad),
            "Bisect origin changed"
        );
        ensure!(
            commands.eq(self.steps.iter().map(|s| format!(
                "git bisect {} {}",
                s.vote.command(),
                s.oid
            ))),
            "Git bisect log changed externally. Check it before recovery"
        );
        let refs = text(
            path,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/bisect/",
            ],
        )?;
        ensure!(
            refs.lines().map(String::from).collect::<BTreeSet<_>>() == self.expected().1,
            "Bisect refs differ from the journal"
        );
        Ok(())
    }

    // BISECT_HEAD and HEAD can still be the last *good* test after completion.
    // Read at most the skipped candidates plus two, rather than a whole history.
    fn reconcile(&mut self, store: &Store) -> Result<()> {
        self.verify_head(store)?;
        let path = store.path(self);
        self.check_log(&path)?;
        let (bad, _) = self.expected();
        let skipped: BTreeSet<_> = self
            .steps
            .iter()
            .filter(|s| s.vote == Vote::Skip)
            .map(|s| s.oid.as_str())
            .collect();
        let remaining = text(
            &path,
            &[
                "rev-list",
                &format!("--max-count={}", skipped.len() + 2),
                "refs/bisect/bad",
                "--not",
                "--glob=refs/bisect/good-*",
            ],
        )?;
        let ids: Vec<_> = remaining.lines().collect();
        ensure!(
            !ids.is_empty() && ids.iter().all(|v| valid_oid(v)),
            "Incomplete bisect range"
        );
        if ids.iter().all(|id| *id == bad || skipped.contains(id)) {
            ensure!(ids.contains(&bad.as_str()), "Inconsistent bad boundary");
            self.result = ids.into_iter().map(String::from).collect();
            self.phase = Phase::Finished;
            store.save(self)?;
        } else {
            let next = resolve(&path, "BISECT_HEAD")?;
            ensure!(
                next != bad && next != self.good && self.steps.iter().all(|s| s.oid != next),
                "Git has not selected a new candidate. Use recover"
            );
            self.phase = Phase::Checkout(next);
            store.save(self)?;
            self.checkout(store)?;
        }
        Ok(())
    }

    fn checkout(&mut self, store: &Store) -> Result<()> {
        let Phase::Checkout(next) = &self.phase else {
            bail!("No pending checkout")
        };
        let path = store.verify(self)?;
        self.check_log(&path)?;
        ensure!(resolve(&path, "BISECT_HEAD")? == *next, "Candidate changed");
        let actual = resolve(&path, "HEAD")?;
        ensure!(
            actual == self.head || actual == *next,
            "Unexpected worktree HEAD"
        );
        self.unchanged(&path, false)?;
        if actual != *next {
            checked(
                &path,
                &[
                    "checkout",
                    "--detach",
                    "--no-overwrite-ignore",
                    "--no-recurse-submodules",
                    next,
                    "--",
                ],
            )
            .with_context(|| format!("Checkout paused. Check {} and use resume", path.display()))?;
        }
        self.head.clone_from(next);
        self.verify_head(store)?;
        self.checkout_digest = Some(clean(&path, false)?);
        self.phase = Phase::Ready;
        store.save(self)
    }

    fn ready(&self, store: &Store) -> Result<()> {
        ensure!(
            matches!(self.phase, Phase::Ready),
            "No candidate ready. Check status"
        );
        self.verify_head(store)?;
        let path = store.path(self);
        self.check_log(&path)?;
        ensure!(
            resolve(&path, "BISECT_HEAD")? == self.head,
            "Bisect candidate changed"
        );
        self.unchanged(&path, false)
    }

    fn mark(&mut self, store: &Store, vote: Vote) -> Result<()> {
        self.ready(store)?;
        self.mark_verified(store, vote)
    }

    fn mark_verified(&mut self, store: &Store, vote: Vote) -> Result<()> {
        let path = store.path(self);
        self.steps.push(Step {
            vote: vote.clone(),
            oid: self.head.clone(),
        });
        self.phase = Phase::Marking;
        store.save(self)?;
        let out = command(&path)
            .args(["bisect", vote.command(), &self.head])
            .output()?;
        // Git returns 2 when skips prevent a unique answer. Confirm from refs.
        let skipped = out.status.code() == Some(2);
        if !skipped {
            output(out)?;
        }
        self.reconcile(store)?;
        ensure!(
            !skipped || self.result.len() > 1,
            "Inconsistent bisect result after Skip"
        );
        Ok(())
    }

    fn resume(&mut self, store: &Store) -> Result<()> {
        match self.phase {
            Phase::Starting | Phase::Marking => self.reconcile(store),
            Phase::Checkout(_) => self.checkout(store),
            Phase::Ready => self.ready(store),
            Phase::Resetting => self.reset(store),
            Phase::Testing => {
                bail!("A test may still be running. Verify termination and use recover")
            }
            Phase::Finished | Phase::Reset => Ok(()),
        }
    }

    fn reset(&mut self, store: &Store) -> Result<()> {
        ensure!(
            !matches!(
                self.phase,
                Phase::Testing | Phase::Starting | Phase::Marking
            ),
            "Unconfirmed operation. Check status and use resume or recover"
        );
        if matches!(self.phase, Phase::Reset) {
            return Ok(());
        }
        self.verify_head(store)?;
        let path = store.path(self);
        let admin = store.ownership(self)?.1;
        if !matches!(self.phase, Phase::Resetting) || admin.join("BISECT_START").try_exists()? {
            self.check_log(&path)?;
            self.phase = Phase::Resetting;
            store.save(self)?;
            checked(&path, &["bisect", "reset", "HEAD"])?;
        }
        self.verify_head(store)?;
        ensure!(
            !admin.join("BISECT_START").try_exists()?
                && checked(&path, &["for-each-ref", "refs/bisect/"])?.is_empty(),
            "Bisect reset incomplete"
        );
        self.phase = Phase::Reset;
        store.save(self)
    }

    fn cleanup(&self, root: &Path, store: &Store) -> Result<String> {
        ensure!(
            matches!(self.phase, Phase::Reset),
            "Use reset before cleanup"
        );
        let path = store.path(self);
        self.verify_head(store)?;
        let admin = store.ownership(self)?.1;
        ensure!(
            !admin.join("BISECT_START").try_exists()?,
            "Another bisect is active"
        );
        let reachable = checked(
            &path,
            &[
                "for-each-ref",
                "--count=1",
                "--contains",
                &self.head,
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ],
        )?;
        ensure!(
            !reachable.is_empty(),
            "Unique detached HEAD. Save it on a branch first"
        );
        self.unchanged(&path, true)?;
        self.verify_head(store)?;
        output(
            command(root)
                .args(["worktree", "remove"])
                .arg(&path)
                .output()?,
        )?;
        ensure!(
            !path.try_exists()? && !admin.try_exists()?,
            "Check worktree removal"
        );
        store.archive(self)?;
        fs::remove_dir(path.parent().unwrap())
            .context("Worktree removed, check remaining session folder")?;
        Ok(format!("Removed clean bisect worktree: {}", path.display()))
    }

    fn test(
        &mut self,
        store: &Store,
        args: &[String],
        auto: bool,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, &str),
    ) -> Result<String> {
        let test = Test::parse(args, &store.path(self))?;
        let mut report = String::new();
        // Later iterations follow checkout(), which already verified the new
        // candidate and read its tracked bytes. Do not scan it twice in a row.
        self.ready(store)?;
        loop {
            if cancel.load(Ordering::Acquire) {
                report.push_str("Cancelled before test\n");
                break;
            }
            self.phase = Phase::Testing;
            store.save(self)?;
            progress(self.steps.len() + 1, &self.head);
            let probe = test.run(&store.path(self), cancel)?;
            let at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
            let entry = format!("Test {at} {} {}", self.head, probe.reason);
            self.probes.push(entry.clone());
            self.phase = Phase::Ready;
            store.save(self)?;
            self.ready(store)?;
            report.push_str(&format!("{entry}\n"));
            let vote = match probe.code {
                Some(0) => Some(Vote::Good),
                Some(1) => Some(Vote::Bad),
                Some(125) => Some(Vote::Skip),
                _ => None,
            };
            if !auto || vote.is_none() || cancel.load(Ordering::Acquire) {
                report.push_str(&format!("Paused without marking\n{}\n", probe.output));
                break;
            }
            self.mark_verified(store, vote.unwrap())?;
            if matches!(self.phase, Phase::Finished) {
                break;
            }
        }
        Ok(report)
    }

    fn summary(&self, store: &Store, log: bool) -> String {
        let mut data = format!(
            "Bisect: {:?}\nWorktree: {}\nGood: {}\nBad: {}\n",
            self.phase,
            store.path(self).display(),
            self.good,
            self.bad
        );
        match self.result.as_slice() {
            [oid] => data.push_str(&format!("First bad commit: {oid}\n")),
            [] if matches!(self.phase, Phase::Ready | Phase::Testing) => {
                data.push_str(&format!("Candidate: {}\n", self.head))
            }
            [] => (),
            many => data.push_str(&format!(
                "Possible first bad commits:\n{}\n",
                many.join("\n")
            )),
        }
        if log {
            for (i, step) in self.steps.iter().enumerate() {
                if i + 1 == self.steps.len() && matches!(self.phase, Phase::Marking) {
                    data.push_str("Pending: ");
                }
                data.push_str(&format!("{} {}\n", step.vote.command(), step.oid));
            }
            for entry in &self.probes {
                data.push_str(&format!("{entry}\n"));
            }
        }
        display(data.as_bytes())
    }
}

/// Return every possible first bad commit, including ambiguous results after Skip.
pub fn result_oids(root: &Path) -> Result<Vec<String>> {
    let store = Store::open(root)?;
    let Some(s) = store.load()? else {
        return Ok(Vec::new());
    };
    if matches!(s.phase, Phase::Finished) {
        s.verify_head(&store)?;
        s.check_log(&store.path(&s))?;
    }
    for oid in &s.result {
        ensure!(resolve(root, oid)? == *oid, "Missing result commit {oid}");
    }
    Ok(s.result)
}

/// Open a History card directly only if there is exactly one result.
pub fn result_oid(root: &Path) -> Result<Option<String>> {
    let mut ids = result_oids(root)?;
    Ok(if ids.len() == 1 { ids.pop() } else { None })
}

/// The caller confirms commands that write or execute code. A second call never restarts a test.
pub fn execute(root: &Path, args: &[String], cancel: &AtomicBool) -> Result<String> {
    execute_with_progress(root, args, cancel, |_, _| {})
}

pub fn execute_with_progress(
    root: &Path,
    args: &[String],
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, &str),
) -> Result<String> {
    let (verb, rest) = args.split_first().context("Expected bisect command")?;
    let store = Store::open(root)?;
    let read = matches!(verb.as_str(), "status" | "log");
    let _lock = if read { None } else { Some(store.lock()?) };
    let saved = store.load()?;
    if verb == "start" {
        let [good, bad] = rest else {
            bail!("Usage: bisect start GOOD BAD")
        };
        let (good, bad) = endpoints(root, good, bad)?;
        let mut report = String::new();
        if let Some(previous) = saved {
            ensure!(
                matches!(previous.phase, Phase::Reset),
                "Bisect already active. Use status or reset"
            );
            report.push_str(&format!(
                "Previous worktree preserved: {}\n",
                store.path(&previous).display()
            ));
            store.archive(&previous)?;
        }
        let s = Session::start(&store, root, good, bad)?;
        return Ok(report + &s.summary(&store, false));
    }
    let mut s = saved.context("No ForkRock bisect session in this repository")?;
    ensure!(
        rest.is_empty() || matches!(verb.as_str(), "test" | "run"),
        "Unexpected arguments"
    );
    let mut report = String::new();
    match verb.as_str() {
        "status" | "log" => {
            if !matches!(s.phase, Phase::Reset)
                && let Err(e) = s
                    .verify_head(&store)
                    .and_then(|_| s.check_log(&store.path(&s)))
            {
                report = format!("Warning: journal only. {e:#}\n");
            }
        }
        "good" => s.mark(&store, Vote::Good)?,
        "bad" => s.mark(&store, Vote::Bad)?,
        "skip" => s.mark(&store, Vote::Skip)?,
        "resume" => s.resume(&store)?,
        "recover" => {
            ensure!(!matches!(s.phase, Phase::Reset), "Session already reset");
            check_range(root, &s.good, &s.bad)?;
            report = format!(
                "Previous worktree preserved: {}\n",
                store.path(&s).display()
            );
            if matches!(s.phase, Phase::Marking) {
                s.steps.pop();
                report.push_str(
                    "Unconfirmed last mark excluded. Inspect the previous worktree log.\n",
                );
            }
            store.archive(&s)?;
            let mut fresh = Session::start(&store, root, s.good, s.bad)?;
            for step in s.steps {
                if fresh.head != step.oid || cancel.load(Ordering::Acquire) {
                    report
                        .push_str("Replay paused. Remaining marks kept in the previous journal.\n");
                    break;
                }
                fresh.mark(&store, step.vote)?;
            }
            s = fresh;
        }
        "reset" => s.reset(&store)?,
        "cleanup" => return s.cleanup(root, &store),
        "test" | "run" => report = s.test(&store, rest, verb == "run", cancel, &mut progress)?,
        _ => bail!(
            "Expected start GOOD BAD, status, good, bad, skip, test, run, log, resume, recover, reset or cleanup"
        ),
    }
    Ok(report + &s.summary(&store, verb == "log"))
}
