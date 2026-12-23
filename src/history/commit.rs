//! List the files first, then load only the patch selected by the user.
use super::{Repo, search::records};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;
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
    let parents = repo
        .edges(&commits, false, false)?
        .remove(&oid)
        .unwrap_or_default();
    let mut files = vec![];
    for (i, edge) in parents.into_iter().enumerate() {
        for change in edge.changes {
            files.push(CommitFile {
                oid: oid.clone(),
                parent: edge.parent.clone(),
                merge_side: (commit.parents.len() > 1).then_some(i + 1),
                status: change.status,
                path: change.path,
                old_path: change.old_path,
            });
        }
    }
    Ok(files)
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
        let file = files.iter().find(|f| f.path == "[id].txt").unwrap();
        assert_eq!(file.status, "A");
        let patch = file.patch(root, &cancel)?;
        assert!(patch.contains("+one"));
        assert!(!patch.contains("+not included"));

        git(&["switch", "-qc", "rename"])?;
        fs::rename(root.join("[id].txt"), root.join("new name.txt"))?;
        git(&["add", "-A"])?;
        git(&["commit", "-qm", "rename"])?;
        git(&["switch", "-q", "main"])?;
        fs::remove_file(root.join("i.txt"))?;
        git(&["add", "-A"])?;
        git(&["commit", "-qm", "delete"])?;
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
        // Reading a selected file must not re-resolve HEAD at patch time.
        assert_eq!(file.patch(root, &cancel)?, patch);
        assert!(commit_files(root, "--all", &cancel).is_err());
        assert!(commit_files(root, "HEAD", &AtomicBool::new(true)).is_err());
        Ok(())
    }
}
