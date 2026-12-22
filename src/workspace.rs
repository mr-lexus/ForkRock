//! Keep one observer per active view. No global chdir, checkout or shared UI selection.
use crate::repository::{Repo, Status, Worktree};
use anyhow::{Context, Result, ensure};
use notify::{RecursiveMode, Watcher};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Summary {
    pub state: Result<Status, String>,
    pub operation: Option<String>,
    pub observed: Instant,
}

#[derive(Clone, Debug)]
pub struct Workspace {
    pub repo: Repo,
    pub status: Status,
    pub members: Vec<Worktree>,
    pub summaries: BTreeMap<PathBuf, Summary>,
    pub unavailable: Option<String>,
}

impl Workspace {
    pub fn open(repo: Repo) -> Result<Self> {
        repo.verify()?;
        let members = repo.worktrees()?;
        let status = if repo.bare {
            Status {
                branch: "bare".into(),
                ..Status::default()
            }
        } else {
            repo.status()?
        };
        Ok(Self {
            repo,
            status,
            members,
            summaries: BTreeMap::new(),
            unavailable: None,
        })
    }
    pub fn resolve(&self, tree: &Worktree) -> Result<Repo> {
        ensure!(!tree.stale, "Missing checkout. Repair the worktree first.");
        let other = Repo::discover(&tree.path)?;
        ensure!(
            other.root.canonicalize()? == tree.path.canonicalize()?
                && self.repo.common.canonicalize()? == other.common.canonicalize()?,
            "Different repository at that location"
        );
        Ok(other)
    }
    pub fn summary(&self, tree: &Worktree) -> Summary {
        let mut operation = None;
        let result = self.resolve(tree).and_then(|r| {
            operation = r.operation().map(str::to_string);
            r.status()
        });
        Summary {
            state: result.map_err(|e| e.to_string()),
            operation,
            observed: Instant::now(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.unavailable.is_none(), "Worktree unavailable");
        self.repo.verify()?;
        if !self.repo.bare {
            ensure!(
                self.repo.status()? == self.status,
                "Changes detected · refresh and review again"
            );
        }
        Ok(())
    }
    pub fn current(&self) -> Result<&Worktree> {
        self.members
            .iter()
            .find(|t| t.path == self.repo.root)
            .context("Active checkout missing")
    }
}

pub enum Update {
    Active(Result<(Status, Vec<Worktree>), String>),
    Other(PathBuf, Summary),
}

pub struct Monitor {
    thread: Option<thread::JoinHandle<()>>,
    rx: mpsc::Receiver<Update>,
    stop: Arc<AtomicBool>,
    wake: mpsc::SyncSender<()>,
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

impl Monitor {
    pub fn start(initial: &Workspace) -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let (wake, signals) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        // The worker replaces the status and member list on its first read.
        // Don't duplicate thousands of changed paths or cached sibling reports.
        let returning = initial.unavailable.is_some();
        let mut work = Workspace {
            repo: initial.repo.clone(),
            status: if initial.repo.bare {
                initial.status.clone()
            } else {
                Status::default()
            },
            members: Vec::new(),
            summaries: BTreeMap::new(),
            unavailable: None,
        };
        let watcher_wake = wake.clone();
        let thread = thread::spawn(move || {
            // A cached checkout is visible but read-only. Collapse rapid
            // switches before launching a scan, unless explicitly refreshed.
            if returning {
                let _ = signals.recv_timeout(Duration::from_millis(250));
                if flag.load(Ordering::Acquire) {
                    return;
                }
            }
            // The one-second reconciliation remains active when OS notifications are lost.
            let mut watcher =
                notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                    if !matches!(result,Ok(ref event) if event.kind.is_access()) {
                        let _ = watcher_wake.try_send(());
                    }
                })
                .ok();
            if let Some(w) = &mut watcher {
                let _ = w.watch(&work.repo.root, RecursiveMode::Recursive);
            }
            // A slow or disconnected sibling must never starve the active checkout.
            let (request, others) = mpsc::sync_channel::<Worktree>(1);
            let other_tx = tx.clone();
            let sibling = work.clone();
            let sibling_stop = flag.clone();
            let reader = thread::spawn(move || {
                while let Ok(tree) = others.recv() {
                    if sibling_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let summary = sibling.summary(&tree);
                    if other_tx.send(Update::Other(tree.path, summary)).is_err() {
                        break;
                    }
                }
            });
            let mut cursor = 0;
            while !flag.load(Ordering::Acquire) {
                let result = (|| -> Result<_> {
                    ensure!(
                        work.repo.unchanged(),
                        "Worktree removed or moved. Reopen or repair it before writing."
                    );
                    let trees = work.repo.worktrees()?;
                    ensure!(
                        trees.iter().any(|t| t.path == work.repo.root),
                        "Worktree no longer registered"
                    );
                    work.members.clone_from(&trees);
                    let status = if work.repo.bare {
                        work.status.clone()
                    } else {
                        work.repo.status()?
                    };
                    Ok((status, trees))
                })();
                if tx
                    .send(Update::Active(result.map_err(|e| e.to_string())))
                    .is_err()
                {
                    break;
                }
                let siblings: Vec<_> = work
                    .members
                    .iter()
                    .filter(|w| w.path != work.repo.root && !w.bare && !w.stale)
                    .collect();
                if !siblings.is_empty()
                    && request
                        .try_send(siblings[cursor % siblings.len()].clone())
                        .is_ok()
                {
                    cursor += 1;
                }
                if signals.recv_timeout(Duration::from_millis(950)).is_ok() {
                    thread::sleep(Duration::from_millis(125));
                    let _ = signals.try_recv();
                }
            }
            drop(request);
            drop(watcher);
            let _ = reader.join();
        });
        Self {
            thread: Some(thread),
            rx,
            stop,
            wake,
        }
    }
    /// Release Git processes and directory watches before moving or removing a checkout.
    pub fn pause(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.refresh();
        // Disconnect first so a sender blocked on a full UI queue can finish.
        self.rx = mpsc::channel().1;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
    pub fn paused(&self) -> bool {
        self.thread.is_none()
    }
    pub fn refresh(&self) {
        let _ = self.wake.try_send(());
    }
    pub fn updates(&self) -> impl Iterator<Item = Update> + '_ {
        self.rx.try_iter()
    }
}
