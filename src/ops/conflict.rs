//! Conflict review for the TUI. A selection is bound to the exact Git state
//! and the bytes on disk when the file was opened, not just its display text.
mod blocks;
use super::{
    changes::Index,
    selection::{file_fingerprint, fingerprint},
    *,
};
use crate::repository::Repo;
pub use blocks::{Block, Take};

#[derive(Debug)]
struct Stage {
    mode: String,
    oid: String,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Blocks,
    Left,
    Right,
    Delete,
    Manual,
}

pub struct Conflict {
    path: String,
    repo: Repo,
    version: String,
    stamp: String,
    file: Option<Vec<u8>>,
    stages: [Option<Stage>; 3],
    blocks: Vec<Block>,
    width: usize,
    picks: Vec<Option<Take>>,
    choice: Choice,
}

fn as_text(data: &[u8]) -> Option<&str> {
    if data.contains(&0) {
        return None;
    }
    std::str::from_utf8(data).ok()
}

fn label(bytes: Option<&[u8]>) -> String {
    let Some(data) = bytes else {
        return "[absent]".into();
    };
    if data.is_empty() {
        return "[empty]".into();
    }
    as_text(data).map_or_else(
        || format!("[binary · {} bytes · {}]", data.len(), &hash(data)[..12]),
        str::to_owned,
    )
}

// An operation can change without moving HEAD (e.g. abort and restart
// against a different source). Include its affected control files.
fn version(repo: &Repo) -> Result<String> {
    let mut stamp = repo_version(&repo.root)?;
    for item in [
        "MERGE_HEAD",
        "ORIG_HEAD",
        "REBASE_HEAD",
        "REVERT_HEAD",
        "CHERRY_PICK_HEAD",
        "rebase-merge/onto",
        "rebase-merge/orig-head",
        "rebase-merge/head-name",
        "rebase-merge/git-rebase-todo",
        "rebase-apply/next",
        "sequencer/todo",
    ] {
        let path = repo.admin.join(item);
        if path.try_exists()? {
            ensure!(
                path.symlink_metadata()?.is_file(),
                "Unsafe operation metadata"
            );
            stamp.push_str(item);
            stamp.push_str(&hash(&fs::read(path)?));
        }
    }
    Ok(hash(stamp.as_bytes()))
}

/// Used for Continue, Skip and Abort as well as a fresh review after an editor
/// returns. Changes of equal length must invalidate the previous confirmation.
pub fn sequence_stamp(repo: &Repo) -> Result<String> {
    let mut stamp = version(repo)?;
    for change in repo.status()?.changes {
        let path = change
            .path
            .to_str()
            .context("Review non-UTF-8 paths in Git")?;
        stamp.push_str(&hash(path.as_bytes()));
        stamp.push_str(&fingerprint(&repo.root, path)?);
    }
    Ok(hash(stamp.as_bytes()))
}

pub fn review_index(repo: &Repo) -> Result<String> {
    let patch = bytes(
        &repo.root,
        &[
            "diff",
            "--cached",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--stat",
            "--patch",
            "--",
        ],
    )?;
    if patch.is_empty() {
        return Ok("No staged changes".into());
    }
    Ok(String::from_utf8_lossy(&patch).into_owned())
}

impl Conflict {
    pub fn open(repo: &Repo, path: &str) -> Result<Self> {
        repo.verify()?;
        let root = &repo.root;
        let version = version(repo)?;
        let stamp = fingerprint(root, path)?;
        let source = file_path(root, path)?;
        let file = if stamp == "absent" {
            None
        } else {
            ensure!(
                source.symlink_metadata()?.is_file(),
                "Handle symbolic links with Git"
            );
            Some(fs::read(source)?)
        };
        let mut stages = [None, None, None];
        for row in paths(root, &["ls-files", "-u", "-z", "--", path])? {
            let (meta, name) = row.split_once('\t').context("Missing conflict metadata")?;
            ensure!(name == path, "Conflict path changed");
            let mut fields = meta.split_whitespace();
            let mode = fields.next().context("Missing mode")?;
            ensure!(
                matches!(mode, "100644" | "100755"),
                "Resolve submodules and symbolic links in Git"
            );
            let oid = fields.next().context("Missing object")?;
            let n = match fields.next() {
                Some("1") => 0,
                Some("2") => 1,
                Some("3") => 2,
                _ => bail!("Unexpected conflict stage"),
            };
            let bytes = bytes(
                root,
                &["cat-file", "--filters", &format!("--path={path}"), oid],
            )?;
            stages[n] = Some(Stage {
                mode: mode.into(),
                oid: oid.into(),
                bytes,
            });
        }
        ensure!(
            stages.iter().any(Option::is_some),
            "Conflict no longer exists"
        );
        let width = paths(
            root,
            &["check-attr", "-z", "conflict-marker-size", "--", path],
        )?
        .get(2)
        .and_then(|s| s.parse().ok())
        .filter(|w| *w > 0)
        .unwrap_or(7);
        let blocks = if stages[1].is_some()
            && stages[2].is_some()
            && stages.iter().flatten().all(|s| as_text(&s.bytes).is_some())
        {
            file.as_deref()
                .and_then(as_text)
                .and_then(|s| blocks::parse(s, width))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let result = Self {
            repo: repo.clone(),
            path: path.into(),
            version,
            stamp,
            file,
            stages,
            width,
            picks: vec![None; blocks.len()],
            blocks,
            choice: Choice::Blocks,
        };
        result.validate()?;
        Ok(result)
    }

    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    pub fn choice(&self) -> Choice {
        self.choice
    }
    pub fn picks(&self) -> &[Option<Take>] {
        &self.picks
    }
    pub fn has_side(&self, left: bool) -> bool {
        self.stages[if left { 1 } else { 2 }].is_some()
    }
    pub fn has_file(&self) -> bool {
        self.file.is_some()
    }
    pub fn content(&self) -> &str {
        self.file.as_deref().and_then(as_text).unwrap_or("")
    }
    pub fn views(&self) -> [String; 3] {
        self.stages
            .each_ref()
            .map(|s| label(s.as_ref().map(|x| x.bytes.as_slice())))
    }
    pub fn choose(&mut self, n: usize, pick: Option<Take>) -> Result<()> {
        *self.picks.get_mut(n).context("Select a text block")? = pick;
        self.choice = Choice::Blocks;
        Ok(())
    }
    pub fn select(&mut self, choice: Choice) -> Result<()> {
        match choice {
            Choice::Left | Choice::Right => ensure!(
                self.has_side(choice == Choice::Left),
                "This version is absent. Choose Delete to remove this path"
            ),
            Choice::Manual => {
                let file = self
                    .file
                    .as_deref()
                    .context("No working file. Choose Delete to remove the path")?;
                ensure!(
                    !as_text(file).is_some_and(|s| blocks::markers(s, self.width)),
                    "Conflict markers remain. Edit the working file first"
                );
            }
            _ => (),
        }
        self.choice = choice;
        Ok(())
    }
    fn side(&self) -> Option<&Stage> {
        match self.choice {
            Choice::Left => self.stages[1].as_ref(),
            Choice::Right => self.stages[2].as_ref(),
            _ => None,
        }
    }
    pub fn preview(&self) -> String {
        match self.choice {
            Choice::Delete => "[remove this path]".into(),
            Choice::Blocks if !self.blocks.is_empty() => {
                blocks::compose(self.content(), &self.blocks, &self.picks)
            }
            _ => label(
                self.side()
                    .map(|s| s.bytes.as_slice())
                    .or(self.file.as_deref()),
            ),
        }
    }
    pub fn ready(&self) -> bool {
        self.choice != Choice::Blocks
            || (!self.picks.is_empty() && self.picks.iter().all(Option::is_some))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.repo.unchanged()
                && version(&self.repo)? == self.version
                && fingerprint(&self.repo.root, &self.path)? == self.stamp,
            "HEAD, operation, index or file changed. Reload and review"
        );
        Ok(())
    }
    pub fn apply(&self) -> Result<String> {
        self.repo.verify()?;
        self.validate()?;
        ensure!(self.ready(), "Choose a result for each block first");
        let root = &self.repo.root;
        let mut j = Journal::begin(root, "resolve")?;
        let result = self.stage(&mut j);
        j.finish(root, result)
    }
    fn stage(&self, j: &mut Journal) -> Result<String> {
        let root = &self.repo.root;
        let path = self.path();
        let original = j.index(root)?;
        j.file(root, path)?;
        let head = head(root)?;
        let next = Index::copy_from_worktree(root, original.as_deref())?;
        let mut result = None;
        let mut mode = None;
        match self.choice {
            Choice::Delete => {
                next.run(root, &["update-index", "--force-remove", "--", path], None)?;
            }
            Choice::Manual => {
                next.run(root, &["add", "--", path], None)?;
            }
            _ => {
                let (oid, kind) = if let Some(side) = self.side() {
                    result = Some(side.bytes.clone());
                    mode = Some(side.mode.as_str());
                    (side.oid.clone(), side.mode.as_str())
                } else {
                    let bytes_out = self.preview().into_bytes();
                    let attr = format!("--path={path}");
                    let oid = string(next.run(
                        root,
                        &["hash-object", "-w", "--stdin", &attr],
                        Some(&bytes_out),
                    )?)?;
                    ensure!(
                        bytes(root, &["cat-file", "--filters", &attr, &oid])? == bytes_out,
                        "Checkout conversion changes the result. Use an external editor"
                    );
                    result = Some(bytes_out);
                    let left = self.stages[1].as_ref().context("Missing first side")?;
                    let right = self.stages[2].as_ref().context("Missing second side")?;
                    ensure!(
                        left.mode == right.mode,
                        "Different file modes. Choose a file or edit manually"
                    );
                    (oid, left.mode.as_str())
                };
                next.run(
                    root,
                    &["update-index", "--add", "--cacheinfo", kind, &oid, path],
                    None,
                )?;
            }
        }
        ensure!(
            next.run(root, &["ls-files", "-u", "-z", "--", path], None)?
                .is_empty(),
            "Conflict remains"
        );
        next.install_with(root, &original, &head, j, || {
            self.validate()?;
            if self.choice != Choice::Manual {
                self.write_result(result.as_deref(), mode)?;
            }
            Ok(())
        })?;
        Ok(format!("Resolved {path:?} · recovery {}", j.id()))
    }

    fn write_result(&self, data: Option<&[u8]>, _mode: Option<&str>) -> Result<()> {
        let root = &self.repo.root;
        let file = file_path(root, self.path())?;
        let parent = file.parent().context("Missing parent")?;
        let mut replacement = None;
        if let Some(data) = data {
            let mut tmp = NamedTempFile::new_in(parent)?;
            tmp.write_all(data)?;
            if self.has_file() {
                tmp.as_file()
                    .set_permissions(file.symlink_metadata()?.permissions())?;
            }
            #[cfg(unix)]
            if let Some(mode) = _mode {
                use std::os::unix::fs::PermissionsExt;
                let mut perm = tmp.as_file().metadata()?.permissions();
                let bits = perm.mode() & 0o666;
                perm.set_mode(if mode == "100755" {
                    bits | ((bits & 0o444) >> 2)
                } else {
                    bits
                });
                tmp.as_file().set_permissions(perm)?;
            }
            tmp.as_file().sync_all()?;
            replacement = Some(tmp);
        }
        // Move the existing file aside, then install only into a vacant path.
        // Never replace a different file that arrived while the editor was open.
        let tmp = TempDir::new_in(parent)?;
        let old = tmp.path().join("before");
        ensure!(
            fingerprint(root, self.path())? == self.stamp,
            "Working file changed"
        );
        if self.has_file() {
            fs::rename(&file, &old)?;
        }
        let write = (|| -> Result<()> {
            ensure!(file_fingerprint(&old)? == self.stamp, "Concurrent edit");
            if let Some(tmp) = replacement {
                tmp.persist_noclobber(&file)?;
            }
            ensure!(file_fingerprint(&old)? == self.stamp, "Concurrent edit");
            ensure!(
                if let Some(expected) = data {
                    fs::read(&file)? == expected
                } else {
                    file.symlink_metadata()
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                },
                "Result changed"
            );
            Ok(())
        })();
        if let Err(e) = write {
            if self.has_file() && fs::hard_link(&old, &file).is_err() {
                let saved = tmp.keep();
                bail!(
                    "File changed. Backup saved at {:?}. {e:#}",
                    saved.join("before")
                );
            }
            return Err(e);
        }
        Ok(())
    }
}
