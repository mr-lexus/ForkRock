//! Prepare exactly one commit in a private index. The real index remains the
//! source of truth for external staging and is installed only after Git returns.
use super::{changes::Index, *};
use crate::repository::{Repo, Status, clean};
use std::collections::{BTreeMap, BTreeSet};

/// A selection in one of the two Git diffs. The row numbers are inclusive and
/// relative to the hunk body (the same convention as stage-lines).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub path: String,
    pub staged: bool,
    pub hunk: Option<usize>,
    pub lines: Option<(usize, usize)>,
}

#[derive(Debug)]
pub struct CommitPlan {
    pub author: String,
    pub branch: String,
    pub files: Vec<String>,
    pub remaining: Vec<String>,
    pub summary: String,
    pub patch: String,
    repo: Repo,
    head: Option<String>,
    original: Option<Vec<u8>>,
    disk: BTreeMap<String, String>,
    tree: String,
    selected: Index,
    next: Option<Index>,
}

#[derive(Default)]
struct Layer {
    whole: bool,
    hunks: BTreeMap<usize, Vec<(usize, usize)>>,
}

impl Layer {
    fn include(&mut self, pick: &Pick) -> Result<()> {
        if let Some(h) = pick.hunk {
            ensure!(!self.whole, "Remove duplicate whole-file selection");
            if let Some(range) = pick.lines {
                ensure!(
                    !self.hunks.get(&h).is_some_and(Vec::is_empty),
                    "Remove duplicate whole-hunk selection"
                );
                self.hunks.entry(h).or_default().push(range);
            } else {
                ensure!(
                    self.hunks.insert(h, vec![]).is_none(),
                    "Remove duplicate partial selection"
                );
            }
        } else {
            ensure!(
                pick.lines.is_none() && self.hunks.is_empty(),
                "Expected a hunk for selected lines"
            );
            self.whole = true;
        }
        Ok(())
    }

    fn any(&self) -> bool {
        self.whole || !self.hunks.is_empty()
    }

    fn apply_hunks(&self, root: &Path, path: &str, staged: bool, target: &Index) -> Result<()> {
        // Descending order keeps earlier offsets valid even when a later
        // hunk changes the line count.
        for (&hunk, rows) in self.hunks.iter().rev() {
            let patch = changes::patch_ranges(root, path, staged, hunk, rows, false)?;
            target.apply(root, &patch, false)?;
        }
        Ok(())
    }

    // A new file has one all-additions hunk. Use Git's canonical blob, keeping
    // its mode, line endings and any missing final newline in the private index.
    fn select_new_lines(&self, root: &Path, path: &str, target: &Index) -> Result<()> {
        let rows = self
            .hunks
            .get(&0)
            .context("Expected the first hunk of a new file")?;
        ensure!(self.hunks.len() == 1, "New file changed. Refresh the diff");
        let blob = target.blob(root, path)?;
        ensure!(
            !blob.contains(&0) && std::str::from_utf8(&blob).is_ok(),
            "Select the entire binary or non-UTF-8 file"
        );
        let lines: Vec<_> = blob.split_inclusive(|&b| b == b'\n').collect();
        let mut selected = vec![rows.is_empty(); lines.len()];
        for &(lo, hi) in rows {
            ensure!(
                lo <= hi && hi < lines.len(),
                "New file changed. Refresh the diff"
            );
            selected[lo..=hi].fill(true);
        }
        let mut data = Vec::new();
        for (line, include) in lines.into_iter().zip(selected) {
            if include {
                data.extend_from_slice(line);
            }
        }
        changes::put(target, root, path, &data)
    }
}

#[derive(Default)]
struct FilePick {
    staged: Layer,
    disk: Layer,
    has_staged: bool,
    new_file: bool,
}

fn group(status: &Status, picks: &[Pick]) -> Result<BTreeMap<String, FilePick>> {
    ensure!(!picks.is_empty(), "Select changes to commit");
    let mut staged = BTreeSet::new();
    let mut disk = BTreeSet::new();
    let mut renames = BTreeMap::new();
    let mut created = BTreeSet::new();
    for change in &status.changes {
        let path = absolute(&change.path)?;
        if change.staged() {
            staged.insert(path);
        }
        if change.unstaged() || change.xy == "??" {
            disk.insert(path);
        }
        if change.xy.starts_with('A') || matches!(change.xy.as_str(), "??" | ".A") {
            created.insert((path, change.staged()));
        }
        if let Some(old) = &change.old {
            let staged_rename = change.xy.starts_with('R');
            if staged_rename || change.xy.ends_with('R') {
                let old = absolute(old)?;
                if staged_rename {
                    staged.insert(old);
                } else {
                    disk.insert(old);
                }
                renames.insert((path, staged_rename), old);
            }
        }
    }
    let mut files = BTreeMap::<String, FilePick>::new();
    for p in picks {
        let layer = if p.staged { &staged } else { &disk };
        ensure!(
            layer.contains(p.path.as_str()),
            "Selection changed for {:?}. Review again",
            p.path
        );
        let file = files.entry(p.path.clone()).or_default();
        if p.staged {
            file.staged.include(p)?;
        } else {
            file.disk.include(p)?;
        }
        if let Some(&old) = renames.get(&(p.path.as_str(), p.staged)) {
            ensure!(p.hunk.is_none(), "Select the entire rename");
            let prior = files.entry(old.to_owned()).or_default();
            if p.staged {
                prior.staged.whole = true;
            } else {
                prior.disk.whole = true;
            }
        }
    }
    for (path, file) in &mut files {
        file.has_staged = staged.contains(path.as_str());
        file.new_file = created.contains(&(path.as_str(), file.has_staged));
    }
    Ok(files)
}

// A stat tuple alone misses same-size rewrites and symlink target changes.
// Only paths selected from the working tree are read.
pub(super) fn fingerprint(root: &Path, path: &str) -> Result<String> {
    let path = file_path(root, path)?;
    file_fingerprint(&path)
}

pub(super) fn file_fingerprint(path: &Path) -> Result<String> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_symlink() => Ok(format!("link {:?}", fs::read_link(path)?)),
        Ok(meta) if meta.is_file() => {
            let mut digest = Sha256::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                digest.update(meta.permissions().mode().to_le_bytes());
            }
            std::io::copy(&mut File::open(path)?, &mut digest)?;
            Ok(format!("{:x}", digest.finalize()))
        }
        Ok(_) => bail!("Select individual files, not a directory or submodule"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("absent".into()),
        Err(e) => Err(e.into()),
    }
}

/// For a mixed file compose the selected disk edits with just the selected
/// staged edits. Reject overlapping changes rather than losing previous work.
fn combine(
    root: &Path,
    path: &str,
    original: &Index,
    candidate: &Index,
    selected: &Index,
) -> Result<()> {
    let mut mode = None;
    for idx in [original, candidate, selected] {
        let row = idx.run(root, &["ls-files", "-s", "-z", "--", path], None)?;
        let m = row.split(|&c| c == b' ').next().unwrap_or_default();
        ensure!(
            matches!(m, b"100644" | b"100755") && mode.as_deref().is_none_or(|v| v == m),
            "Mixed creation, deletion or mode change. Select both layers of {path:?}"
        );
        mode = Some(m.to_vec());
    }
    let base = original.blob(root, path)?;
    let ours = selected.blob(root, path)?;
    let theirs = candidate.blob(root, path)?;
    ensure!(
        ![&base, &ours, &theirs].iter().any(|v| v.contains(&0)),
        "Mixed binary changes. Select both layers of {path:?}"
    );
    let merged = changes::merge(root, &ours, &base, &theirs).context(
        "Disk edit depends on staged changes. Select both layers or only the staged version",
    )?;
    ensure!(
        merged != ours && changes::merge(root, &base, &ours, &merged)? == theirs,
        "Cannot separate staged and disk changes. Review both layers"
    );
    changes::put(selected, root, path, &merged)
}

// 'candidate' starts at the real index and accumulates only the selected
// disk changes. Relative to the new commit it is exactly the staged remainder.
fn prepare_files(
    root: &Path,
    files: &BTreeMap<String, FilePick>,
    original: Option<&[u8]>,
    candidate: &Index,
    selected: &Index,
) -> Result<String> {
    let mut add = Vec::new();
    let mut restore = Vec::new();
    for (path, file) in files {
        if file.new_file && !file.has_staged && !file.disk.hunks.is_empty() {
            // Only selected rows of an untracked file should reach the index.
            changes::check_conversion(root, path)?;
            candidate.batch(root, &["add"], [path.as_str()])?;
            file.disk.select_new_lines(root, path, candidate)?;
            restore.push(path.as_str());
            continue;
        }
        if file.new_file && !file.staged.hunks.is_empty() {
            ensure!(
                !file.disk.any(),
                "Select only staged lines or the entire new file"
            );
            changes::check_conversion(root, path)?;
            restore.push(path.as_str());
            continue;
        }
        if file.disk.whole {
            add.push(path.as_str());
        }
        if !file.has_staged || file.staged.whole {
            restore.push(path.as_str());
        }
        file.disk.apply_hunks(root, path, false, candidate)?;
    }
    candidate.batch(root, &["add"], add)?;
    let tree = candidate.tree(root)?;
    selected.batch(root, &["restore", "--source", &tree, "--staged"], restore)?;
    for (path, file) in files {
        if file.new_file && !file.staged.hunks.is_empty() {
            // Keep the entire originally staged blob as the staged remainder.
            file.staged.select_new_lines(root, path, selected)?;
            continue;
        }
        if file.has_staged && !file.staged.whole {
            file.staged.apply_hunks(root, path, true, selected)?;
            if file.disk.any() {
                let before = Index::from(original)?;
                combine(root, path, &before, candidate, selected)?;
            }
        }
    }
    Ok(tree)
}

fn author(root: &Path) -> Result<String> {
    let identity = text(root, &["var", "GIT_AUTHOR_IDENT"])?;
    Ok(identity
        .rsplitn(3, ' ')
        .last()
        .unwrap_or(&identity)
        .to_owned())
}

fn changed_paths(root: &Path, base: &str, tree: &str) -> Result<Vec<String>> {
    paths(
        root,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--ignore-submodules=none",
            base,
            tree,
            "--",
        ],
    )
}

fn diff(root: &Path, base: &str, tree: &str) -> Result<String> {
    let patch = bytes(
        root,
        &[
            "diff",
            "--patch",
            "--full-index",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=none",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            tree,
            "--",
        ],
    )?;
    Ok(String::from_utf8_lossy(&patch).into_owned())
}

/// Use None for a normal commit of the full index. Some selects only the
/// supplied changes and keeps every other staged edit for later.
pub fn prepare_commit(root: &Path, selection: Option<&[Pick]>) -> Result<CommitPlan> {
    let repo = Repo::discover(root)?;
    ensure!(
        !repo.bare && root.canonicalize()? == repo.root.canonicalize()?,
        "Expected a worktree root"
    );
    let original = journal::read_index(root)?;
    let status = repo.status()?;
    ensure!(
        repo.operation().is_none(),
        "Finish active Git operation first"
    );
    let author = author(root)?;
    let selected = Index::from_head(root)?;
    let base = selected.tree(root)?;
    let candidate = Index::copy_from_worktree(root, original.as_deref())?;
    let mut disk = BTreeMap::new();
    let (selected, remainder) = if let Some(picks) = selection {
        let files = group(&status, picks)?;
        for (path, file) in &files {
            if file.disk.any() {
                disk.insert(path.clone(), fingerprint(root, path)?);
            }
        }
        let next_tree = prepare_files(root, &files, original.as_deref(), &candidate, &selected)?;
        (selected, Some((candidate, next_tree, files)))
    } else {
        (candidate, None)
    };
    let tree = selected.tree(root)?;
    ensure!(tree != base, "No changes selected for commit");
    let files = changed_paths(root, &base, &tree)?;
    let (remaining, next) = if let Some((candidate, next_tree, expected)) = remainder {
        ensure!(
            files.len() == expected.len() && files.iter().all(|f| expected.contains_key(f)),
            "Selected paths changed or cancel each other ({} selected, {} changed). Review again",
            expected.len(),
            files.len()
        );
        let remaining = changed_paths(root, &tree, &next_tree)?;
        (remaining, (!disk.is_empty()).then_some(candidate))
    } else {
        (Vec::new(), None)
    };
    let patch = diff(root, &base, &tree)?;
    let branch = status.branch;
    let mut summary = format!("Author: {author}\nBranch: {branch}");
    for (label, paths) in [("Commit", &files), ("Remaining staged", &remaining)] {
        summary.push_str(&format!("\n{label} ({})", paths.len()));
        for path in paths {
            summary.push_str(&format!("\n  {path:?}"));
        }
    }
    // The final HEAD diff alone hides an intermediate version when a line
    // was edited again after staging. Show that version even for index mode.
    let included: BTreeSet<_> = files.iter().map(String::as_str).collect();
    for change in status.changes.iter().filter(|c| c.staged() && c.unstaged()) {
        let path = absolute(&change.path)?;
        if included.contains(path) {
            if !disk.contains_key(path) {
                disk.insert(path.to_owned(), fingerprint(root, path)?);
            }
            summary.push_str("\n\nMixed · Index → Disk (comparison only)\n");
            summary.push_str(&repo.diff(change, crate::repository::Layer::Disk)?);
        }
    }
    summary.push_str("\n\nFinal commit · HEAD → Commit");
    let plan = CommitPlan {
        author,
        branch,
        files,
        remaining,
        summary,
        patch,
        repo,
        head: (!status.oid.is_empty()).then_some(status.oid),
        original,
        disk,
        tree,
        selected,
        next,
    };
    plan.validate()?;
    Ok(plan)
}

impl CommitPlan {
    fn check_disk(&self) -> Result<()> {
        for (path, stamp) in &self.disk {
            if fingerprint(&self.repo.root, path)? != *stamp {
                let comparison = self
                    .selected
                    .run(
                        &self.repo.root,
                        &[
                            "diff",
                            "--no-color",
                            "--no-ext-diff",
                            "--no-textconv",
                            "--",
                            path,
                        ],
                        None,
                    )
                    .with_context(|| format!("{path:?} changed. Cannot reload comparison"))?;
                let patch = clean(&String::from_utf8_lossy(&comparison));
                bail!("{path:?} changed. Review again\nPlanned commit → current disk\n{patch}");
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        let root = &self.repo.root;
        ensure!(
            self.repo.unchanged() && self.repo.operation().is_none(),
            "Worktree state changed"
        );
        self.check_disk()?;
        let branch = opt(root, &["symbolic-ref", "-q", "HEAD"])?;
        let branch = branch
            .as_deref()
            .map(|name| name.strip_prefix("refs/heads/").unwrap_or(name));
        ensure!(
            self.author == author(root)?
                && branch.unwrap_or("(detached)") == self.branch
                && head(root)? == self.head
                && journal::read_index(root)? == self.original,
            "Author, branch, HEAD or index changed. Review again"
        );
        Ok(())
    }

    /// Consuming the plan prevents accidental double submission from the UI.
    pub fn commit(self, root: &Path, message: &str) -> Result<String> {
        ensure!(
            root.canonicalize()? == self.repo.root.canonicalize()?,
            "Worktree changed"
        );
        self.repo.verify()?;
        let mut j = Journal::begin(root, "commit")?;
        let result = self.record(root, message, &mut j);
        j.finish(root, result)
    }

    fn record(self, root: &Path, message: &str, j: &mut Journal) -> Result<String> {
        no_sequence(root)?;
        ensure!(
            j.index(root)? == self.original,
            "Index changed. Review again"
        );
        if let Some(next) = &self.next {
            j.save("planned-index", &next.data()?)?;
        }
        ensure!(
            !gitpath(root, "index.lock")?.try_exists()?,
            "Index busy. Review again after the other writer finishes"
        );
        self.validate()?;
        let result = series::commit(
            root,
            self.selected.cmd(root, &["commit", "--file=-"]),
            message,
            &self.tree,
            self.head.as_deref().unwrap_or(""),
            j,
        );
        let id = match result {
            Ok(id) => id,
            Err(error) => {
                if let Ok(Some(id)) = head(root)
                    && Some(&id) != self.head.as_ref()
                {
                    let actual = diff(root, &self.tree, &id)
                        .map(|patch| clean(&patch))
                        .unwrap_or_else(|_| {
                            "Cannot load comparison. Inspect HEAD before continuing.".into()
                        });
                    bail!("HEAD is now {id}. Do not retry. {error:#}\n{actual}");
                }
                return Err(error);
            }
        };
        ensure!(
            head(root)?.as_deref() == Some(&id) && journal::read_index(root)? == self.original,
            "Commit {id} exists but HEAD or index changed. Inspect recovery before continuing"
        );
        if let Some(next) = &self.next {
            next.install(root, &self.original, &Some(id.clone()), j)
                .with_context(|| {
                    format!("Commit {id} exists. Reconcile index before continuing")
                })?;
        }
        self.check_disk()
            .with_context(|| format!("Commit {id} exists. Review changed files"))?;
        Ok(format!("Committed {id}\nrecovery {}", j.id()))
    }
}
