//! Build the whole series before the first commit. A group never implicitly includes
//! existing staged paths, and subsequent groups stop if a hook changes the plan.
use super::{changes::Index, *};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    message: String,
    changes: Vec<Selection>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    path: String,
    staged: bool,
    hunk: Option<usize>,
}

struct Step {
    message: String,
    commit: Index,
    expected_tree: String,
    next_index: Option<Index>,
    summary: String,
}

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    state: String,
    disk: String,
    pending: String,
}

pub(super) fn retry(root: &Path, id: &str) -> Result<String> {
    let checkpoint: Checkpoint = serde_json::from_slice(&journal::retry_data(root, id)?)?;
    ensure!(
        checkpoint.state == repo_version(root)? && checkpoint.disk == content(root)?,
        "The failed step may already have committed, or files changed. Inspect recovery and select remaining changes manually"
    );
    Ok(checkpoint.pending)
}

fn content(root: &Path) -> Result<String> {
    // A refreshed stat entry must never invalidate a byte-for-byte CAS.
    // Ask Git to inspect a copy instead of touching the user's index.
    let copy = Index::from(journal::read_index(root)?.as_deref())?;
    Ok(hash(&copy.run(
        root,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--binary",
        ],
        None,
    )?))
}

fn parents(root: &Path, oid: &str) -> Result<String> {
    text(root, &["show", "-s", "--format=%P", oid])
}

pub(super) fn commit(
    root: &Path,
    cmd: Command,
    msg: &str,
    tree: &str,
    expected_parents: &str,
    j: &mut Journal,
) -> Result<String> {
    ensure!(
        !msg.trim().is_empty() && !msg.contains('\0'),
        "Enter a commit message"
    );
    j.save("message", msg.as_bytes())?;
    j.log(&format!(
        "commit expected tree={tree} parents={expected_parents}"
    ))?;
    let out = run(cmd, Some(msg.as_bytes()))?;
    let after = head(root)?;
    j.log(&format!("commit exit={} actual HEAD={after:?}", out.status))?;
    check(out, "commit")?;
    let id = after.context("No HEAD after commit. Inspect reflog")?;
    let actual_tree = text(root, &["show", "-s", "--format=%T", &id])?;
    ensure!(
        parents(root, &id)? == expected_parents,
        "Commit {id} has unexpected parents. Do not retry"
    );
    ensure!(
        actual_tree == tree,
        "Commit {id} exists but a hook or concurrent writer changed the tree. Inspect HEAD and the staged diff"
    );
    let actual_message = text(root, &["show", "-s", "--format=%B", &id])?;
    ensure!(
        actual_message.trim_end() == msg.trim_end(),
        "Commit {id} exists with an altered message. Review before continuing"
    );
    Ok(id)
}

pub(super) fn execute(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
    ensure!(
        a.len() == 1,
        "Supply the message or JSON as a single argument"
    );
    let msg = arg(a, 0)?;
    if op == "groups" {
        return groups(root, msg, Some(j));
    }
    if op == "groups-retry" {
        return groups(root, &retry(root, msg)?, Some(j));
    }
    let prior = head(root)?;
    let index = j.index(root)?;
    let expected_tree = Index::from(index.as_deref())?.tree(root)?;
    let mut expected_parents = prior.clone().unwrap_or_default();
    let mut args = vec!["commit", "--file=-"];
    if op == "amend" {
        no_sequence(root)?;
        let oid = prior.as_deref().context("No commit to amend")?;
        expected_parents = checked_parents(root, oid)?;
        j.rescue(root, oid, "amend")?;
        args.push("--amend");
    } else {
        let merge = gitpath(root, "MERGE_HEAD")?;
        if merge.try_exists()? {
            for oid in fs::read_to_string(merge)?.lines() {
                expected_parents.push(' ');
                expected_parents.push_str(&rev(root, oid)?);
            }
        }
    }
    ensure!(
        head(root)? == prior && journal::read_index(root)? == index,
        "Index or HEAD changed"
    );
    let id = commit(
        root,
        command(root, &args),
        msg,
        &expected_tree,
        &expected_parents,
        j,
    )?;
    let result = text(root, &["show", "-s", "--format=%h %an <%ae> %s", &id])?;
    Ok(format!("{result}\nrecovery {}", j.id()))
}

fn selection_patch(root: &Path, sel: &Selection) -> Result<Vec<u8>> {
    let path = &sel.path;
    let absolute = file_path(root, path)?;
    if let Some(h) = sel.hunk {
        return changes::patch(root, path, sel.staged, h, None, false);
    }
    ensure!(!absolute.is_dir(), "Select files individually");
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--full-index",
        "--no-renames",
        "--binary",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    if sel.staged {
        args.push("--cached");
    }
    args.extend(["--", path]);
    let patch = bytes(root, &args)?;
    ensure!(
        !patch.is_empty(),
        "No {} changes for {path:?}. Stage new files first",
        if sel.staged { "staged" } else { "unstaged" }
    );
    Ok(patch)
}

pub(super) fn groups(root: &Path, json: &str, mut journal: Option<&mut Journal>) -> Result<String> {
    no_sequence(root)?;
    let selected: Vec<Group> = serde_json::from_str(json)
        .context("Expected an array of {message,changes:[{path,staged,hunk?}]}")?;
    ensure!(!selected.is_empty(), "No groups");
    let mut previous = head(root)?;
    let mut current = journal::read_index(root)?;
    let initial = current.clone();
    let mut accumulated = Index::from_head(root)?;
    let mut remainder = Index::from(current.as_deref())?;
    let mut plans = Vec::new();
    let mut summaries = Vec::new();
    let mut chosen = std::collections::BTreeSet::new();
    let unchanged = content(root)?;
    for (n, group) in selected.iter().enumerate() {
        ensure!(
            !group.message.trim().is_empty() && !group.changes.is_empty(),
            "Incomplete group {}",
            n + 1
        );
        let before = accumulated.tree(root)?;
        let mut reconcile = false;
        for change in &group.changes {
            ensure!(
                chosen.insert((&change.path, change.staged, change.hunk)),
                "Repeated selection"
            );
            let patch = selection_patch(root, change)?;
            accumulated.apply(root, &patch, false).with_context(|| {
                format!(
                    "Group {} depends on other changes; reorder or combine groups",
                    n + 1
                )
            })?;
            if !change.staged {
                remainder.apply(root, &patch, false)?;
                reconcile = true;
            }
        }
        let tree = accumulated.tree(root)?;
        ensure!(tree != before, "Group {} has no changes", n + 1);
        let staged = remainder.tree(root)?;
        let summary = string(accumulated.run(
            root,
            &[
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--stat",
                &before,
                &tree,
            ],
            None,
        )?)?;
        let left = string(remainder.run(
            root,
            &[
                "diff",
                "--cached",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--stat",
                &tree,
            ],
            None,
        )?)?;
        summaries.push(format!(
            "{} · {}\n{summary}\nremaining staged\n{left}\nTree {before} → {tree} index {staged}",
            n + 1,
            group.message
        ));
        let next = Index::from(Some(&accumulated.data()?))?;
        let rest = Index::from(Some(&remainder.data()?))?;
        plans.push(Step {
            message: group.message.clone(),
            commit: accumulated,
            expected_tree: tree,
            next_index: reconcile.then_some(remainder),
            summary,
        });
        accumulated = next;
        remainder = rest;
    }
    ensure!(
        head(root)? == previous
            && journal::read_index(root)? == initial
            && content(root)? == unchanged,
        "Selection changed during preparation"
    );
    let Some(j) = journal.take() else {
        return Ok(summaries.join("\n"));
    };
    ensure!(j.index(root)? == current, "Index changed");
    j.save("groups.json", json.as_bytes())?;
    for (path, _, _) in chosen {
        j.file(root, path)?;
    }
    let mut results = Vec::new();
    let mut disk_expected = unchanged;
    for (n, step) in plans.into_iter().enumerate() {
        no_sequence(root)?;
        ensure!(
            head(root)? == previous && journal::read_index(root)? == current,
            "State changed before group {}",
            n + 1
        );
        let disk_before = content(root)?;
        ensure!(
            disk_before == disk_expected,
            "Working files changed before next group. Reselect"
        );
        let pending = &selected[n..];
        let reused = pending.iter().flat_map(|g| &g.changes).any(|change| {
            change.hunk.is_some()
                && selected[..n]
                    .iter()
                    .flat_map(|g| &g.changes)
                    .any(|prior| prior.path == change.path)
        });
        if !reused {
            let checkpoint = Checkpoint {
                state: repo_version(root)?,
                disk: disk_before.clone(),
                pending: serde_json::to_string(pending)?,
            };
            j.save("retry.json", &serde_json::to_vec(&checkpoint)?)?;
        }
        if let Some(next) = &step.next_index {
            j.save("planned-index", &next.data()?)?;
        }
        j.log(&format!("group {}", n + 1))?;
        let id = commit(
            root,
            step.commit.cmd(root, &["commit", "--file=-"]),
            &step.message,
            &step.expected_tree,
            previous.as_deref().unwrap_or(""),
            j,
        )
        .with_context(|| {
            format!(
                "Stopped at group {}. Review recovery before retrying",
                n + 1
            )
        })?;
        previous = Some(id.clone());
        ensure!(
            journal::read_index(root)? == current && content(root)? == disk_before,
            "Commit {id} exists but the real index or disk changed. Reconcile manually"
        );
        if let Some(next) = step.next_index {
            next.install(root, &current, &previous, j)?;
            current = Some(next.data()?);
        }
        disk_expected = content(root)?;
        ensure!(
            head(root)? == previous && journal::read_index(root)? == current,
            "External change after group {}",
            n + 1
        );
        j.log(&format!("verified group {} {id}", n + 1))?;
        results.push(format!("{id} {}", step.summary));
    }
    Ok(format!("{}\nrecovery {}", results.join("\n"), j.id()))
}
