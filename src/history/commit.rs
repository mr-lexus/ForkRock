//! List the files first, then load only the patch selected by the user.
use super::{Entry, Repo, changes::raw_change, search::records};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug)]
pub struct CommitFile {
    oid: String,
    parent: Option<String>,
    /// One-based parent number, only needed to disambiguate merge sides.
    pub merge_side: Option<usize>,
    pub status: String,
    pub path: String,
    pub old_path: String,
    /// Lines added and removed. Git reports no numeric counts for binary files.
    pub lines: Option<(u64, u64)>,
}

impl CommitFile {
    pub fn oid(&self) -> &str {
        &self.oid
    }

    /// The selected revision has no blob for a deleted file.
    pub fn source(&self) -> &str {
        if self.status == "D" {
            self.parent.as_deref().unwrap_or(&self.oid)
        } else {
            &self.oid
        }
    }

    pub fn parent(&self) -> Option<&str> {
        self.parent.as_deref()
    }

    pub fn patch(&self, root: &Path, cancel: &AtomicBool) -> Result<String> {
        let repo = Repo { root, cancel };
        let mut args = vec![
            "diff-tree",
            "-r",
            "--root",
            "-M",
            "--no-commit-id",
            "--no-ext-diff",
            "--no-textconv",
            "--no-relative",
            "--no-color",
            "--patch",
            "--unified=3",
            "--inter-hunk-context=0",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ];
        if let Some(parent) = &self.parent {
            args.push(parent);
        }
        args.extend([self.oid.as_str(), "--", &self.path]);
        if self.old_path != self.path {
            args.push(&self.old_path);
        }
        repo.text(&args)
    }
}

/// Keep each merge parent separate, even when a path changes on several sides.
pub fn commit_files(root: &Path, rev: &str, cancel: &AtomicBool) -> Result<Vec<CommitFile>> {
    let repo = Repo { root, cancel };
    let oid = repo.resolve(rev)?;
    let data = repo.history_data(
        &BTreeSet::from([oid.clone()]),
        &BTreeSet::new(),
        false,
        Some(1),
    )?;
    let commits = records(&data, &repo.boundaries()?)?;
    let commit = commits.first().context("Commit unavailable")?;
    ensure!(!commit.boundary, "Shallow boundary · parent unavailable");
    let mut files = vec![];
    for i in 0..commit.parents.len().max(1) {
        files.extend(repo.list_pair(
            commit.parents.get(i).copied(),
            &oid,
            (commit.parents.len() > 1).then_some(i + 1),
        )?);
    }
    Ok(files)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Publication {
    Local,
    Published,
}

/// Reachability is relative to the branch's configured upstream, not to all
/// remotes. A hit from a search across other branches can be in neither set.
pub fn mark_publication(root: &Path, entries: &mut [Entry], cancel: &AtomicBool) -> Result<()> {
    let repo = Repo { root, cancel };
    if entries.is_empty() || !repo.boundaries()?.is_empty() {
        return Ok(());
    }
    let upstream = repo.run(
        &["rev-parse", "--verify", "--quiet", "@{upstream}^{commit}"],
        &[],
        &[1, 128],
    )?;
    if !upstream.status.success() {
        return Ok(());
    }
    let upstream = std::str::from_utf8(&upstream.stdout)?.trim();
    // Batch the displayed OIDs. Walking the set difference prunes shared
    // history and avoids running merge-base for every displayed row.
    let outside = |tip: &str| -> Result<HashSet<String>> {
        let mut input = format!("^{tip}\n");
        for e in entries.iter().filter(|e| !e.oid.is_empty()) {
            check_oid(&e.oid)?;
            input.push_str(&e.oid);
            input.push('\n');
        }
        let bytes = repo
            .run(&["rev-list", "--stdin"], input.as_bytes(), &[])?
            .stdout;
        let wanted = entries
            .iter()
            .map(|e| e.oid.as_str())
            .collect::<HashSet<_>>();
        Ok(std::str::from_utf8(&bytes)?
            .lines()
            .filter(|s| wanted.contains(s))
            .map(String::from)
            .collect())
    };
    let unpublished = outside(upstream)?;
    let elsewhere = if unpublished.is_empty() {
        HashSet::new()
    } else {
        outside("HEAD")?
    };
    for e in entries {
        e.publication = if e.oid.is_empty() {
            None
        } else if !unpublished.contains(&e.oid) {
            Some(Publication::Published)
        } else if !elsewhere.contains(&e.oid) {
            Some(Publication::Local)
        } else {
            None
        };
    }
    Ok(())
}

#[derive(Default)]
pub struct CommitView {
    pub message: String,
    pub author: String,
    pub date: String,
    pub parents: Vec<String>,
    pub files: Vec<CommitFile>,
}

pub(super) fn check_oid(oid: &str) -> Result<()> {
    ensure!(
        matches!(oid.len(), 40 | 64) && oid.bytes().all(|c| c.is_ascii_hexdigit()),
        "Expected a full commit ID"
    );
    Ok(())
}

/// Selection is in display order. A filtered list or a graph can place
/// unrelated commits next to each other. Do not silently include hidden rows.
pub fn browse_commits(
    root: &Path,
    selection: &[String],
    parent: usize,
    cancel: &AtomicBool,
) -> Result<CommitView> {
    let repo = Repo { root, cancel };
    let first = selection.first().context("Select a commit")?;
    for id in selection {
        check_oid(id)?;
    }
    let boundaries = repo.boundaries()?;
    ensure!(
        !selection.iter().any(|id| boundaries.contains(id)),
        "Shallow boundary · parent unavailable"
    );
    let mut newest = first;
    let mut oldest = first;
    if selection.len() > 1 {
        let input = selection.join("\n") + "\n";
        let bytes = repo
            .run(
                &["rev-list", "--parents", "--no-walk=unsorted", "--stdin"],
                input.as_bytes(),
                &[],
            )?
            .stdout;
        let records = std::str::from_utf8(&bytes)?
            .lines()
            .map(|s| {
                let mut fields = s.split_ascii_whitespace();
                (fields.next(), fields.next())
            })
            .collect::<Vec<_>>();
        ensure!(
            records
                .iter()
                .map(|r| r.0)
                .eq(selection.iter().map(|s| Some(s.as_str()))),
            "Selection changed"
        );
        let last = selection.last().unwrap();
        if records.windows(2).all(|pair| pair[0].1 == pair[1].0) {
            oldest = last;
        } else {
            ensure!(
                records.windows(2).all(|pair| pair[0].0 == pair[1].1),
                "Select consecutive commits on one first-parent chain"
            );
            newest = last;
        }
    }
    let data = repo.history_data(
        &BTreeSet::from([oldest.clone()]),
        &BTreeSet::new(),
        false,
        Some(1),
    )?;
    let commits = records(&data, &boundaries)?;
    let base = commits.first().context("Commit unavailable")?;
    ensure!(parent < base.parents.len().max(1), "Parent unavailable");
    let empty;
    let from = if base.parents.is_empty() && selection.len() > 1 {
        // Obtain the empty tree ID for the repository's hash format without writing objects.
        empty = repo.text(&["hash-object", "-t", "tree", "--stdin"])?;
        Some(empty.trim())
    } else {
        base.parents.get(parent).copied()
    };
    let files = repo.list_pair(from, newest, (base.parents.len() > 1).then_some(parent + 1))?;
    let message = if selection.len() == 1 {
        base.title.to_owned()
    } else {
        format!(
            "{} commits · {} → {}",
            selection.len(),
            super::short(oldest),
            super::short(newest)
        )
    };
    Ok(CommitView {
        message,
        author: if selection.len() == 1 {
            base.author.to_owned()
        } else {
            String::new()
        },
        date: if selection.len() == 1 {
            base.date.to_owned()
        } else {
            String::new()
        },
        parents: base.parents.iter().map(|s| (*s).into()).collect(),
        files,
    })
}

pub fn range_files(
    root: &Path,
    from: &str,
    to: &str,
    cancel: &AtomicBool,
) -> Result<Vec<CommitFile>> {
    let repo = Repo { root, cancel };
    repo.list_pair(Some(&repo.resolve(from)?), &repo.resolve(to)?, None)
}

impl Repo<'_> {
    fn list_pair(
        &self,
        parent: Option<&str>,
        oid: &str,
        merge_side: Option<usize>,
    ) -> Result<Vec<CommitFile>> {
        let mut args = vec![
            "diff-tree",
            "-r",
            "--root",
            "-M",
            "--no-commit-id",
            "--no-ext-diff",
            "--no-textconv",
            "--no-relative",
            "--raw",
            "--numstat",
            "-z",
        ];
        args.extend(parent);
        args.extend([oid, "--"]);
        let bytes = self.bytes(&args)?;
        let mut fields = std::str::from_utf8(&bytes)
            .context("Path is not UTF-8 · incomplete listing")?
            .split_terminator('\0')
            .peekable();
        let mut files = vec![];
        while let Some(header) = fields.next_if(|item| item.starts_with(':')) {
            let change = raw_change(header, &mut fields)?;
            files.push(CommitFile {
                oid: oid.into(),
                parent: parent.map(str::to_owned),
                merge_side,
                status: change.status,
                path: change.path,
                old_path: change.old_path,
                lines: None,
            })
        }
        // --raw gives status and paths, --numstat gives line counts in the
        // same traversal. Verify every pair, including NUL-separated renames.
        for file in &mut files {
            self.check()?;
            let mut stats = fields
                .next()
                .context("Missing numstat row")?
                .splitn(3, '\t');
            let add = stats.next().context("Missing additions")?;
            let del = stats.next().context("Missing deletions")?;
            let path = stats.next().context("Missing numstat path")?;
            if path.is_empty() {
                ensure!(
                    fields.next() == Some(file.old_path.as_str())
                        && fields.next() == Some(file.path.as_str()),
                    "Inconsistent rename statistics"
                );
            } else {
                ensure!(path == file.path, "Inconsistent diff statistics");
            }
            if (add, del) != ("-", "-") {
                file.lines = Some((add.parse()?, del.parse()?));
            }
        }
        ensure!(fields.next().is_none(), "Unmatched numstat data");
        Ok(files)
    }
}

/// Resolve actions by object id. The reflog selector is a display label only.
pub fn stash_list(root: &Path, cancel: &AtomicBool) -> Result<Vec<Entry>> {
    let repo = Repo { root, cancel };
    let list = repo.text(&["stash", "list", "--no-color", "--format=%H%x09%gd%x09%gs"])?;
    list.lines()
        .map(|line| {
            let mut fields = line.splitn(3, '\t');
            let oid = fields.next().context("Missing stash object")?;
            check_oid(oid)?;
            Ok(Entry {
                oid: oid.into(),
                detail: fields.next().context("Missing stash selector")?.into(),
                title: fields.next().context("Missing stash description")?.into(),
                ..Entry::default()
            })
        })
        .collect()
}

pub fn stash_view(root: &Path, oid: &str, cancel: &AtomicBool) -> Result<CommitView> {
    let repo = Repo { root, cancel };
    let mut view = browse_commits(root, &[oid.into()], 0, cancel)?;
    let parents = std::mem::take(&mut view.parents);
    ensure!((2..=3).contains(&parents.len()), "Invalid stash");
    // Default diff is against the pre-stash HEAD. Include index-only edits
    // whose working file had already been restored, and the optional third tree.
    let displayed: HashSet<_> = view.files.iter().map(|f| f.path.clone()).collect();
    for mut f in repo.list_pair(Some(&parents[0]), &parents[1], None)? {
        if !displayed.contains(&f.path) {
            f.status = format!("I{}", f.status);
            view.files.push(f);
        }
    }
    if let Some(extra) = parents.get(2) {
        view.files.extend(repo.list_pair(None, extra, None)?);
    }
    for f in &mut view.files {
        f.merge_side = None;
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn commit_files_bind_to_literal_paths_and_parent_edges() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let git = |args: &[&str]| -> Result<String> {
            let out = crate::git::git(root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", root.join("no-user-config"))
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args(args)
                .output()?;
            ensure!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            Ok(String::from_utf8(out.stdout)?.trim().to_owned())
        };
        let cancel = AtomicBool::new(false);
        git(&["init", "-q", "--template=", "-b", "main"])?;
        fs::write(root.join("[id].txt"), "one\n")?;
        fs::write(root.join("i.txt"), "not included\n")?;
        git(&["add", "."])?;
        git(&["commit", "-qm", "root"])?;
        let first = git(&["rev-parse", "HEAD"])?;
        let files = commit_files(root, "HEAD", &cancel)?;
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].lines, Some((1, 0)));
        let file = files.iter().find(|f| f.path == "[id].txt").unwrap();
        assert_eq!(file.status, "A");
        let patch = file.patch(root, &cancel)?;
        assert!(patch.contains("+one"));
        assert!(!patch.contains("+not included"));

        git(&["switch", "-qc", "rename"])?;
        fs::rename(root.join("[id].txt"), root.join("new name.txt"))?;
        git(&["add", "-A"])?;
        git(&["commit", "-qm", "rename"])?;
        let renamed = git(&["rev-parse", "HEAD"])?;
        let range = range_files(root, &first, &renamed, &cancel)?;
        assert_eq!(range.len(), 1);
        assert_eq!(range[0].lines, Some((0, 0)));
        assert_eq!(range[0].old_path, "[id].txt");
        assert_eq!(range[0].path, "new name.txt");
        assert!(
            range[0]
                .patch(root, &cancel)?
                .contains("rename from [id].txt")
        );
        let root_pair = browse_commits(root, &[renamed.clone(), first.clone()], 0, &cancel)?;
        assert_eq!(root_pair.files.len(), 2);
        assert!(
            root_pair
                .files
                .iter()
                .all(|f| f.status == "A" && f.lines == Some((1, 0)))
        );
        assert!(
            root_pair.files[0]
                .patch(root, &cancel)?
                .contains("new file mode")
        );
        git(&["switch", "-q", "main"])?;
        fs::remove_file(root.join("i.txt"))?;
        git(&["add", "-A"])?;
        git(&["commit", "-qm", "delete"])?;
        let deleted = git(&["rev-parse", "HEAD"])?;
        assert!(browse_commits(root, &[deleted.clone(), renamed.clone()], 0, &cancel).is_err());
        let deletion = commit_files(root, "HEAD", &cancel)?.remove(0);
        assert_eq!(deletion.status, "D");
        assert_eq!(deletion.source(), first);

        git(&["merge", "-q", "--no-ff", "-m", "merge", "rename"])?;
        let merge = commit_files(root, "HEAD", &cancel)?;
        assert_eq!(merge.len(), 2);
        assert_eq!(merge[0].merge_side, Some(1));
        assert_eq!(merge[0].old_path, "[id].txt");
        assert!(
            merge[0]
                .patch(root, &cancel)?
                .contains("rename to new name.txt")
        );
        assert_eq!(merge[1].merge_side, Some(2));
        assert_eq!(merge[1].path, "i.txt");
        assert!(merge[1].patch(root, &cancel)?.contains("-not included"));
        let head = git(&["rev-parse", "HEAD"])?;
        let p2 = browse_commits(root, std::slice::from_ref(&head), 1, &cancel)?;
        assert_eq!(p2.files.len(), 1);
        assert_eq!(p2.files[0].source(), renamed);
        assert_eq!(p2.files[0].lines, Some((0, 1)));
        assert!(browse_commits(root, &[head.clone(), first.clone()], 0, &cancel).is_err());
        let combined = browse_commits(root, &[deleted, head.clone()], 0, &cancel)?;
        assert_eq!(combined.files.len(), 2);
        assert!(
            combined
                .files
                .iter()
                .all(|f| f.oid() == head && f.parent() == Some(&first))
        );
        git(&["branch", "--set-upstream-to=rename", "main"])?;
        let mut entries = super::super::log(root, "", false, 100, &cancel)?;
        mark_publication(root, &mut entries, &cancel)?;
        assert_eq!(entries[0].publication, Some(Publication::Local));
        assert_eq!(
            entries.last().unwrap().publication,
            Some(Publication::Published)
        );
        // Reading a selected file must not re-resolve HEAD at patch time.
        assert_eq!(file.patch(root, &cancel)?, patch);
        assert!(commit_files(root, "--all", &cancel).is_err());
        assert!(commit_files(root, "HEAD", &AtomicBool::new(true)).is_err());
        Ok(())
    }
}
