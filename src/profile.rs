//! User-owned settings and review data. Each update locks, reloads and replaces one document.
use crate::{repository::Repo, state_dir};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Profile {
    schema: u32,
    pub recent_branches: Vec<String>,
    /// Full ref names selected manually, keyed by local branch.
    pub comparison_bases: BTreeMap<String, String>,
    /// Full stash OIDs, never positions in the repository-wide stash reflog.
    pub branch_stashes: BTreeMap<String, Vec<String>>,
    pub known: BTreeMap<PathBuf, String>,
    pub pinned: BTreeSet<PathBuf>,
    pub queries: BTreeMap<String, String>,
    pub recent: Vec<String>,
    pub no_history: bool,
    pub widths: BTreeMap<String, u16>,
    pub draft: BTreeMap<String, String>,
    pub conflicts: BTreeMap<String, Vec<String>>,
    pub reviewed: BTreeMap<String, Review>,
    pub review_tip: BTreeMap<String, String>,
    pub light: bool,
    pub line_numbers: LineNumbers,
    pub keys: BTreeMap<String, String>,
    /// Last successful choice for diverged branches, shared by linked worktrees.
    pub sync_preference: Option<SyncPreference>,
    /// Fetch approval and freshness belong to one effective URL per remote.
    pub fetch: BTreeMap<String, FetchPreference>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineNumbers {
    #[default]
    Focus,
    Off,
    Always,
}

impl LineNumbers {
    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus only",
            Self::Off => "Off",
            Self::Always => "Always",
        }
    }

    pub fn next_mode(self) -> Self {
        match self {
            Self::Focus => Self::Off,
            Self::Off => Self::Always,
            Self::Always => Self::Focus,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FetchPreference {
    pub fingerprint: String,
    pub automatic: bool,
    pub last_success: Option<u64>,
    /// No-prune fetches keep obsolete refs. Do not treat them as current.
    pub missing: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncPreference {
    Merge,
    Rebase,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Review {
    pub path: String,
    pub oid: String,
    pub side: String,
    pub version: String,
    pub note: String,
    pub decision: String,
    pub excerpt: String,
    pub worktree: String,
    pub checkout: String,
    pub scope: String,
    /// One-based line number in the original unified diff.
    pub first: usize,
    pub before: Vec<String>,
    pub after: Vec<String>,
    pub ambiguous: bool,
}
pub fn hash(s: &[u8]) -> String {
    format!("{:x}", Sha256::digest(s))
}

/// Hold a user-state lock only for the duration of a single update.
pub fn with_write_lock<T>(
    file: fs::File,
    busy: &'static str,
    write: impl FnOnce() -> Result<T>,
) -> Result<T> {
    fs2::FileExt::try_lock_exclusive(&file).context(busy)?;
    let result = write();
    // On Unix a child between fork and exec can still own a duplicate of the
    // open file description. Closing our handle alone may leave the lock held.
    let unlocked = fs2::FileExt::unlock(&file);
    let value = result?;
    unlocked.context("Cannot release the state file lock")?;
    Ok(value)
}

impl Profile {
    fn read(path: &Path) -> Result<Self> {
        ensure!(!path.is_symlink(), "Refusing to read a linked profile");
        let bytes = match fs::read(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let p: Self = serde_json::from_slice(&bytes).with_context(||format!("Invalid profile at {}. Keep the damaged file and inspect the adjacent .before-v1 backup before restoring.",path.display()))?;
        ensure!(
            p.schema <= 1,
            "Unsupported profile version. Update ForkRock first."
        );
        Ok(p)
    }
    pub fn path(repo: &Repo) -> Result<PathBuf> {
        let path = repo.common.canonicalize()?;
        Ok(state_dir()?.join(format!(
            "{}.json",
            hash(path.as_os_str().as_encoded_bytes())
        )))
    }
    pub fn load(repo: &Repo) -> Result<Self> {
        Self::read(&Self::path(repo)?)
    }
    pub fn update(path: &Path, change: impl FnOnce(&mut Profile)) -> Result<Profile> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))?;
        with_write_lock(lock, "Another process is updating the profile", || {
            Self::write_profile(path, change)
        })
    }
    fn write_profile(path: &Path, change: impl FnOnce(&mut Profile)) -> Result<Profile> {
        let mut current = Self::read(path)?;
        if current.schema == 0 && path.try_exists()? {
            let previous = fs::read(path)?;
            let backup = path.with_extension("before-v1");
            if backup.try_exists()? {
                ensure!(
                    !backup.is_symlink() && fs::read(&backup)? == previous,
                    "Different profile backup exists. Preserve it before migrating."
                );
            } else {
                let mut copy =
                    tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
                copy.write_all(&previous)?;
                copy.as_file().sync_all()?;
                copy.persist_noclobber(&backup)?;
            }
        }
        current.schema = 1;
        change(&mut current);
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        serde_json::to_writer_pretty(&mut temp, &current)?;
        temp.flush()?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(current)
    }
    pub fn save_draft(&mut self, path: &Path, key: &str, text: String) -> Result<bool> {
        let mut conflict = false;
        let old = self.draft.get(key);
        let latest = Self::update(path, |p| {
            if old != p.draft.get(key) && p.draft.get(key) != Some(&text) {
                conflict = true;
                p.conflicts.entry(key.to_string()).or_default().push(text);
            } else {
                p.draft.insert(key.to_string(), text);
            }
        })?;
        *self = latest;
        Ok(!conflict)
    }
    pub fn remember(&mut self, query: String) {
        if !self.no_history && !query.is_empty() {
            self.recent.retain(|q| q != &query);
            self.recent.insert(0, query);
            self.recent.truncate(50);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inherited_handle_does_not_block_the_next_profile_update() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        for fail in [false, true] {
            let file = fs::File::create(path.with_extension("lock"))?;
            let inherited = file.try_clone()?;
            let result = with_write_lock(file, "Profile busy", || {
                assert!(Profile::update(&path, |_| panic!("concurrent writer")).is_err());
                ensure!(!fail, "interrupted update");
                Ok(())
            });
            assert_eq!(result.is_err(), fail);
            assert!(Profile::update(&path, |p| p.light = true)?.light);
            drop(inherited);
        }
        Ok(())
    }
    #[test]
    fn interrupted_upgrade_keeps_profile_and_rejects_unknown_versions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        let backup = path.with_extension("before-v1");
        let original =
            br#"{"keys":{"J":"j"},"draft":{"main":"draft"},"reviewed":{"old":{"note":"check"}}}"#;
        fs::write(&path, original)?;
        let p = Profile::update(&path, |p| p.light = true)?;
        assert_eq!(fs::read(&backup)?, original);
        assert_eq!(p.reviewed["old"].note, "check");
        // Simulate exit after the backup became durable but before the replacement.
        fs::write(&path, original)?;
        let migrated = Profile::update(&path, |_| {})?;
        assert_eq!(migrated.keys["J"], "j");
        assert_eq!(migrated.draft["main"], "draft");
        assert_eq!(migrated.schema, 1);
        for data in [r#"{"schema":999}"#, "{", r#"{"schema":0,"light":true}"#] {
            fs::write(&path, data)?;
            assert!(Profile::update(&path, |_| {}).is_err());
            assert_eq!(fs::read_to_string(&path)?, data);
            assert_eq!(fs::read(&backup)?, original);
        }
        Ok(())
    }
    #[test]
    fn concurrent_drafts_preserve_both() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        let mut a = Profile::default();
        let mut b = Profile::default();
        assert!(a.save_draft(&path, "same", "first".into())?);
        assert!(!b.save_draft(&path, "same", "second".into())?);
        let p = Profile::read(&path)?;
        assert_eq!(p.draft["same"], "first");
        assert_eq!(p.conflicts["same"], ["second"]);
        Ok(())
    }
}
