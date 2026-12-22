//! The journal belongs to the user profile. The repository never supplies a cleanup path.
use super::{Session, checked, text};
use anyhow::{Context, Result, ensure};
use fs2::FileExt;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};

pub(super) struct Store {
    pub common: PathBuf,
    dir: PathBuf,
    active: PathBuf,
}

pub(super) fn regular(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(!meta.is_symlink(), "Unexpected symlink: {}", path.display());
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Unexpected reparse point: {}",
            path.display()
        );
    }
    Ok(())
}

fn identity(path: &Path) -> Result<String> {
    regular(path)?;
    let meta = path.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!("{}-{}", meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        Ok(meta.creation_time().to_string())
    }
}

fn git_path(root: &Path, args: &[&str]) -> Result<PathBuf> {
    let data = checked(root, args)?;
    let bytes = data.strip_suffix(b"\n").unwrap_or(&data);
    #[cfg(unix)]
    let path: &Path = {
        use std::os::unix::ffi::OsStrExt;
        Path::new(std::ffi::OsStr::from_bytes(bytes))
    };
    #[cfg(windows)]
    let path = Path::new(std::str::from_utf8(bytes)?);
    Ok(path.canonicalize()?)
}

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        let common = git_path(
            root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let mut hash = Sha256::new();
        hash.update(common.as_os_str().as_encoded_bytes());
        hash.update(identity(&common)?);
        let key = format!("{:x}", hash.finalize());
        let dir = crate::state_dir()?.join("bisect").join(key);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&dir)?;
        regular(dir.parent().unwrap())?;
        regular(&dir)?;
        let active = dir.join("session.json");
        Ok(Self {
            common,
            dir,
            active,
        })
    }

    pub fn lock(&self) -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join("session.lock"))?;
        FileExt::try_lock_exclusive(&file).context("Another bisect command is in progress")?;
        Ok(file)
    }

    pub fn load(&self) -> Result<Option<Session>> {
        if !self.active.try_exists()? {
            return Ok(None);
        }
        regular(&self.active)?;
        let s: Session = serde_json::from_reader(File::open(&self.active)?)?;
        ensure!(
            s.id.strip_prefix("trial-")
                .is_some_and(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric())),
            "Invalid bisect session ID"
        );
        ensure!(s.version == 1, "Unsupported bisect journal version");
        ensure!(
            super::valid_oid(&s.good)
                && super::valid_oid(&s.bad)
                && super::valid_oid(&s.head)
                && s.steps.iter().all(|v| super::valid_oid(&v.oid))
                && s.result.iter().all(|v| super::valid_oid(v)),
            "Invalid commit ID in bisect journal"
        );
        Ok(Some(s))
    }

    pub fn save(&self, s: &Session) -> Result<()> {
        let mut tmp = NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut tmp, s)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.active)?;
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    pub fn new_id(&self) -> Result<String> {
        let mut builder = Builder::new();
        builder.prefix("trial-").rand_bytes(12);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        // Never allow TempDir::drop to remove user-created files on error.
        let dir = builder.tempdir_in(&self.dir)?.keep();
        Ok(dir.file_name().unwrap().to_string_lossy().into_owned())
    }

    pub fn archive(&self, s: &Session) -> Result<()> {
        regular(&self.active)?;
        fs::rename(&self.active, self.dir.join(format!("{}.json", s.id)))?;
        Ok(())
    }

    pub fn path(&self, s: &Session) -> PathBuf {
        self.dir.join(&s.id).join("worktree")
    }

    pub fn ownership(&self, s: &Session) -> Result<(String, PathBuf)> {
        let path = self.path(s);
        regular(path.parent().unwrap())?;
        let root_id = identity(&path)?;
        regular(&path.join(".git"))?;
        ensure!(path.join(".git").is_file(), "Expected a linked worktree");
        let admin = git_path(&path, &["rev-parse", "--absolute-git-dir"])?;
        let expected = self.common.join("worktrees");
        ensure!(
            admin.parent() == Some(expected.as_path()),
            "Unexpected Git directory"
        );
        let admin_id = identity(&admin)?;
        let back = fs::read(admin.join("gitdir"))?;
        let name = path.join(".git").canonicalize()?;
        let raw = back.strip_suffix(b"\n").unwrap_or(&back);
        #[cfg(unix)]
        let backlink = {
            use std::os::unix::ffi::OsStrExt;
            Path::new(std::ffi::OsStr::from_bytes(raw))
        };
        #[cfg(windows)]
        let backlink = Path::new(std::str::from_utf8(raw)?);
        ensure!(
            admin.join(backlink).canonicalize()? == name,
            "Worktree registration changed"
        );
        ensure!(
            git_path(&path, &["rev-parse", "--show-toplevel"])? == path.canonicalize()?,
            "Unexpected worktree root"
        );
        let mut hash = Sha256::new();
        hash.update(format!("{root_id}/{admin_id}/"));
        hash.update(fs::read(path.join(".git"))?);
        Ok((format!("{:x}", hash.finalize()), admin))
    }

    pub fn verify(&self, s: &Session) -> Result<PathBuf> {
        let path = self.path(s);
        let (owner, admin) = self.ownership(s)?;
        ensure!(
            s.owner == owner,
            "Worktree identity changed. Preserving {}",
            path.display()
        );
        for marker in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-apply",
            "rebase-merge",
            "sequencer",
            "index.lock",
            "locked",
        ] {
            ensure!(
                !admin.join(marker).try_exists()?,
                "Worktree is busy or locked: {marker}"
            );
        }
        ensure!(
            text(&path, &["rev-parse", "--symbolic-full-name", "HEAD"])? == "HEAD",
            "Expected detached HEAD. Preserving the worktree"
        );
        Ok(path)
    }
}
