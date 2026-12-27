//! Bulk discard is confined to the exact paths reviewed by the user. Never
//! clean a directory or reset a branch, even if the working tree looks empty.
use super::{changes::Index, selection::fingerprint, *};
use crate::repository::parse_status;
use std::collections::{BTreeMap, BTreeSet};

#[derive(PartialEq)]
enum Change {
    Restore,
    ReplaceUntracked,
    Added,
    Untracked,
}

impl Change {
    fn restore(&self) -> bool {
        matches!(self, Self::Restore | Self::ReplaceUntracked)
    }
}

struct Plan {
    head: Option<String>,
    files: BTreeMap<String, (Change, String)>,
    staged: BTreeSet<String>,
    stamp: String,
}

impl Plan {
    fn labels(&self) -> Vec<String> {
        self.files
            .iter()
            .map(|(path, (change, _))| {
                let label = match change {
                    Change::Restore => "Restore HEAD",
                    Change::ReplaceUntracked => "Replace untracked with HEAD",
                    Change::Added => "Remove added",
                    Change::Untracked => "Remove untracked",
                };
                format!("{label}  {path:?}")
            })
            .collect()
    }
}

fn read(root: &Path, untracked: bool, selected: &[String]) -> Result<Plan> {
    let raw = bytes(
        root,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--no-ahead-behind",
            "--no-renames",
            "--ignore-submodules=none",
            if untracked {
                "--untracked-files=all"
            } else {
                "--untracked-files=no"
            },
            "-z",
        ],
    )?;
    let status = parse_status(&raw)?;
    let mut stamp = Sha256::new();
    stamp.update([u8::from(untracked)]);
    stamp.update(hash(absolute(root)?.as_bytes()));
    stamp.update(hash(&raw));
    if let Some(data) = journal::read_index(root)? {
        stamp.update(hash(&data));
    }
    let extras: BTreeSet<_> = status
        .changes
        .iter()
        .filter(|c| c.xy == "??")
        .map(|c| &c.path)
        .collect();
    // With renames disabled a rename is exactly its old and new paths.
    // Count occurrences: a staged deletion and its untracked replacement
    // must BOTH be selected to authorize replacing the working file.
    let mut wanted = BTreeMap::new();
    for path in selected {
        stamp.update(hash(path.as_bytes()));
        *wanted.entry(path.as_str()).or_insert(0usize) += 1;
    }
    let mut files = BTreeMap::new();
    let mut staged = BTreeSet::new();
    for change in &status.changes {
        let path = absolute(&change.path)?;
        if !selected.is_empty() {
            let Some(left) = wanted.get_mut(path) else {
                continue;
            };
            ensure!(
                *left > 0,
                "Select both changes for {path:?} before discarding"
            );
            *left -= 1;
        }
        ensure!(
            !change.submodule.starts_with('S')
                && !change.xy.contains('U')
                && !matches!(change.xy.as_str(), "AA" | "DD"),
            "Resolve conflicts or submodule changes first"
        );
        let file = file_path(root, path)?;
        for parent in file.ancestors().skip(1).take_while(|p| *p != root) {
            ensure!(
                !parent.join(".git").try_exists()?,
                "Nested repository at {path:?}"
            );
        }
        let disk = selection::file_fingerprint(&file)?;
        // A staged deletion may have a different file at the same path.
        // Overwrite it only if explicitly included, never if ignored.
        let replacing = change.xy.starts_with('D') && disk != "absent";
        if replacing {
            ensure!(
                extras.contains(&change.path),
                "Untracked or ignored file blocks restoring {path:?}"
            );
        }
        if change.staged() || change.xy == ".A" {
            staged.insert(path.to_owned());
        }
        let action = if replacing {
            Change::ReplaceUntracked
        } else if change.xy == "??" {
            if files.contains_key(path) {
                continue;
            }
            Change::Untracked
        } else if change.xy.contains('A') {
            Change::Added
        } else {
            Change::Restore
        };
        stamp.update(hash(disk.as_bytes()));
        files.insert(path.to_owned(), (action, disk));
    }
    ensure!(
        wanted.values().all(|n| *n == 0),
        "Selection changed. Review discard again"
    );
    ensure!(!files.is_empty(), "No changes selected to discard");
    Ok(Plan {
        head: (!status.oid.is_empty()).then_some(status.oid),
        files,
        staged,
        stamp: format!("{:x}", stamp.finalize()),
    })
}

pub struct DiscardPlan {
    pub files: Vec<String>,
    pub args: Vec<String>,
}

/// Bind the confirmation to one worktree, branch, index and set of disk bytes.
/// A fresh preview alone cannot close the race between review and execution.
pub fn prepare_discard_all(root: &Path, untracked: bool) -> Result<DiscardPlan> {
    let plan = read(&verified_root(root)?, untracked, &[])?;
    Ok(DiscardPlan {
        files: plan.labels(),
        args: vec![
            "discard-all".into(),
            if untracked { "untracked" } else { "tracked" }.into(),
            plan.stamp,
        ],
    })
}

pub fn prepare_discard_selected(root: &Path, paths: &[String]) -> Result<DiscardPlan> {
    ensure!(!paths.is_empty(), "Select at least one change");
    let plan = read(&verified_root(root)?, true, paths)?;
    let mut args = vec![
        "discard-selected".into(),
        "selected".into(),
        plan.stamp.clone(),
    ];
    args.extend_from_slice(paths);
    Ok(DiscardPlan {
        files: plan.labels(),
        args,
    })
}

fn checked(root: &Path, a: &[String]) -> Result<Plan> {
    let untracked = match a[0].as_str() {
        "tracked" => false,
        "untracked" => true,
        "selected" if a.len() > 2 => true,
        _ => bail!("Choose tracked or untracked"),
    };
    let plan = read(root, untracked, &a[2..])?;
    ensure!(
        plan.stamp == a[1],
        "File list, content, branch or index changed. Review discard again"
    );
    Ok(plan)
}

pub(super) fn stash_paths(
    root: &Path,
    a: &[String],
) -> Result<(Vec<String>, Vec<String>, Vec<String>)> {
    ensure!(a[0] == "selected" && a.len() > 2, "Select files to stash");
    let plan = checked(root, a)?;
    let mut disk = Vec::new();
    let mut loose = Vec::new();
    for (path, (change, stamp)) in plan.files {
        match change {
            Change::ReplaceUntracked => {
                bail!("Resolve staged deletion and untracked replacement at {path:?} first")
            }
            Change::Untracked => loose.push(path),
            Change::Added if stamp == "absent" => (),
            _ => disk.push(path),
        }
    }
    Ok((plan.staged.into_iter().collect(), disk, loose))
}

pub(super) fn preview(root: &Path, a: &[String]) -> Result<String> {
    let plan = checked(root, a)?;
    if a[0] == "selected" {
        return Ok(format!(
            "Discard selected changes · {} path(s)\n\nIncludes staged changes. A local recovery copy will be saved first.\n\n{}",
            plan.files.len(),
            plan.labels().join("\n")
        ));
    }
    Ok(format!(
        "Discard changes in {} file(s).\n[{}] Untracked files\nIncludes staged changes. A local recovery copy will be saved first.\n\n{}",
        plan.files.len(),
        if a[0] == "untracked" { "x" } else { " " },
        plan.labels().join("\n"),
    ))
}

pub(super) fn execute(root: &Path, a: &[String], j: &mut Journal) -> Result<String> {
    no_sequence(root)?;
    let plan = checked(root, a)?;
    let original = j.index(root)?;
    for (path, (_, disk)) in &plan.files {
        j.snapshot_file(root, path, Some(disk))?;
    }
    let next = if let Some(head) = &plan.head {
        let index = Index::copy_from_worktree(root, original.as_deref())?;
        index.batch(
            root,
            &[
                "restore",
                "--staged",
                "--no-recurse-submodules",
                &format!("--source={head}"),
            ],
            plan.staged.iter().map(String::as_str),
        )?;
        index
    } else if a[0] == "selected" {
        let index = Index::copy_from_worktree(root, original.as_deref())?;
        index.batch(
            root,
            &["rm", "--cached", "-f"],
            plan.staged.iter().map(String::as_str),
        )?;
        index
    } else {
        Index::from_head(root)?
    };
    let apply = || -> Result<()> {
        // Re-read every byte and the complete path list *after* backup and
        // while holding Git's index.lock, before changing any working file.
        no_sequence(root)?;
        checked(root, a)?;
        next.batch(
            root,
            &["restore", "--worktree", "--no-recurse-submodules"],
            plan.files
                .iter()
                .filter(|(_, (c, _))| c.restore())
                .map(|(p, _)| p.as_str()),
        )?;
        for (path, (change, disk)) in &plan.files {
            if !change.restore() && disk != "absent" {
                ensure!(
                    fingerprint(root, path)? == *disk,
                    "File changed before removal: {path:?}"
                );
                fs::remove_file(file_path(root, path)?)?;
            }
        }
        Ok(())
    };
    if plan.staged.is_empty() || original.as_ref() == Some(&next.data()?) {
        Index::with_index_lock(root, &original, &plan.head, &plan.head, None, apply)?;
    } else {
        next.install_with(root, &original, &plan.head, j, apply)?;
    }
    let remaining = bytes(
        root,
        &[
            "status",
            "--no-renames",
            "--porcelain=v2",
            "--branch",
            "--no-ahead-behind",
            if a[0] == "selected" {
                "--untracked-files=all"
            } else {
                "--untracked-files=no"
            },
            "--ignore-submodules=none",
            "-z",
        ],
    )?;
    ensure!(
        parse_status(&remaining)?
            .changes
            .iter()
            .all(|c| a[0] == "selected"
                && !plan.files.contains_key(c.path.to_string_lossy().as_ref())),
        "Selected changes remain after discard. Review the working tree"
    );
    Ok(format!(
        "Discarded changes in {} file(s).\n\nRecovery copy {}\nInspect with :recovery {}\nExtract to a new directory with :extract {} DEST\nRead journal.txt to match files and staged versions.",
        plan.files.len(),
        j.id(),
        j.id(),
        j.id()
    ))
}
