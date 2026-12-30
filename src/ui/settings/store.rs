//! Interface settings are user-owned. Linked worktrees share the same override file.
use super::{LineNumbers, Profile, Repo, Result, Scope, Theme, ensure};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::ui) struct Options {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai: Option<forkrock::ai::Connection>,
    pub theme: Option<Theme>,
    pub icons: Option<bool>,
    pub numbers: Option<LineNumbers>,
    pub mouse: Option<bool>,
    pub split: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    // Repository mappings remain in Profile.keys for compatibility with :map.
    pub keys: BTreeMap<String, String>,
}

impl Options {
    fn read(path: &Path) -> Result<Self> {
        ensure!(!path.is_symlink(), "Refusing to read linked settings");
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("Invalid settings at {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn update(path: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))?;
        forkrock::profile::with_write_lock(lock, "Another process is updating settings", || {
            let mut next = Self::read(path)?;
            change(&mut next);
            let mut file = tempfile::NamedTempFile::new_in(
                path.parent().context("Missing settings directory")?,
            )?;
            serde_json::to_writer_pretty(&mut file, &next)?;
            file.flush()?;
            file.as_file().sync_all()?;
            file.persist(path)?;
            Ok(next)
        })
    }
}

pub(in crate::ui) struct Preferences {
    path: PathBuf,
    pub global: Options,
    pub local: Options,
    pub legacy_icons: bool,
    pub env_icons: Option<bool>,
}

impl Preferences {
    pub(in crate::ui) fn load(repo: &Repo) -> Result<Self> {
        let path = Profile::path(repo)?.with_extension("preferences.json");
        Ok(Self {
            global: Options::read(&path.with_file_name("preferences.json"))?,
            local: Options::read(&path)?,
            legacy_icons: !path.with_file_name("plain-icons").try_exists()?,
            env_icons: std::env::var("FORKROCK_ICONS")
                .ok()
                .map(|s| !matches!(s.as_str(), "plain" | "0" | "off")),
            path,
        })
    }

    pub(in crate::ui) fn update(
        &mut self,
        scope: Scope,
        change: impl FnOnce(&mut Options),
    ) -> Result<()> {
        match scope {
            Scope::Application => {
                self.global =
                    Options::update(&self.path.with_file_name("preferences.json"), change)?
            }
            Scope::Repository => self.local = Options::update(&self.path, change)?,
        }
        Ok(())
    }

    pub(in crate::ui) fn icons(&self) -> bool {
        self.env_icons
            .or(self.local.icons)
            .or(self.global.icons)
            .unwrap_or(self.legacy_icons)
    }

    pub(in crate::ui) fn split(&self) -> bool {
        self.local.split.or(self.global.split).unwrap_or(false)
    }

    pub(in crate::ui) fn wrap(&self) -> bool {
        self.local.wrap.or(self.global.wrap).unwrap_or(false)
    }

    pub(in crate::ui) fn mouse(&self) -> bool {
        self.local.mouse.or(self.global.mouse).unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_preserve_other_fields_and_reject_bad_data_or_busy_writers() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("preferences.json");
        Options::update(&path, |p| p.mouse = Some(false))?;
        Options::update(&path, |p| p.theme = Some(Theme::Nord))?;
        let persisted = Options::read(&path)?;
        assert_eq!(persisted.mouse, Some(false));
        assert_eq!(persisted.theme, Some(Theme::Nord));

        let lock = fs::OpenOptions::new()
            .write(true)
            .open(path.with_extension("lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock)?;
        assert!(Options::update(&path, |p| p.theme = None).is_err());
        assert_eq!(Options::read(&path)?.theme, Some(Theme::Nord));
        drop(lock);

        fs::write(&path, b"broken")?;
        assert!(Options::update(&path, |p| p.mouse = None).is_err());
        assert_eq!(fs::read(path)?, b"broken");
        Ok(())
    }
}
