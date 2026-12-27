use super::*;

pub(super) fn sides(root: &Path, path: &str) -> Result<String> {
    let f = file_path(root, path)?;
    let records = paths(root, &["ls-files", "-u", "-z", "--", path])?;
    ensure!(!records.is_empty(), "No unmerged entries");
    let mut parts = Vec::new();
    for row in records {
        let header = row.split_once('\t').context("Invalid conflict record")?.0;
        let mut fields = header.split_whitespace();
        let kind = fields.next().context("Missing conflict mode")?;
        let oid = fields.next().context("Missing conflict object")?;
        let stage = match fields.next() {
            Some("1") => "base",
            Some("2") => "ours",
            Some("3") => "theirs",
            _ => bail!("Unknown stage"),
        };
        let view = if kind == "160000" {
            "[submodule]".to_string()
        } else {
            display(&bytes(root, &["cat-file", "blob", oid])?)
        };
        parts.push(format!("--- {stage} {kind} {oid}\n{view}"));
    }
    if f.symlink_metadata().is_ok_and(|m| m.is_file()) {
        parts.push(format!("--- working tree\n{}", display(&fs::read(f)?)));
    }
    Ok(parts.join("\n"))
}
fn display(data: &[u8]) -> String {
    if data.contains(&0) {
        return format!("[binary · {} bytes]", data.len());
    }
    String::from_utf8_lossy(data).into_owned()
}

fn tty(root: &Path, args: &[&str]) -> Result<()> {
    ensure!(
        std::io::stdin().is_terminal() && std::io::stderr().is_terminal(),
        "This action needs an interactive terminal"
    );
    let status = command(root, args).status()?;
    ensure!(
        status.success(),
        "Git stopped; inspect status and the current operation"
    );
    Ok(())
}

fn resolve(root: &Path, a: &[String], tool: bool, j: &mut Journal) -> Result<String> {
    let p = arg(a, 0)?;
    file_path(root, p)?;
    let before = bytes(root, &["ls-files", "-u", "-z", "--", p])?;
    ensure!(!before.is_empty(), "Path is not conflicted");
    j.index(root)?;
    j.file(root, p)?;
    ensure!(
        bytes(root, &["ls-files", "-u", "-z", "--", p])? == before,
        "Conflict changed"
    );
    if tool {
        tty(root, &["mergetool", "--", p])?;
    } else {
        match arg(a, 1)? {
            "manual" => {
                bytes(root, &["add", "--", p])?;
            }
            "delete" => {
                bytes(root, &["rm", "--", p])?;
            }
            side @ ("ours" | "theirs") => {
                let option = format!("--{side}");
                bytes(root, &["checkout", &option, "--", p])?;
                ensure!(
                    bytes(root, &["ls-files", "-u", "-z", "--", p])? == before,
                    "Conflict changed during checkout"
                );
                bytes(root, &["add", "--", p])?;
            }
            _ => bail!("Choose ours, theirs, manual or delete"),
        }
    }
    ensure!(
        bytes(root, &["ls-files", "-u", "-z", "--", p])?.is_empty(),
        "Conflict remains"
    );
    Ok(format!("Resolved {p:?}; review index before continuing"))
}

pub(super) fn safe_checkout(root: &Path, oid: &str) -> Result<()> {
    let extra = paths(root, &["ls-files", "--others", "-z"])?;
    if extra.is_empty() {
        return Ok(());
    }
    let paths = paths(root, &["ls-tree", "-r", "--name-only", "-z", oid])?;
    reject_collisions(extra, paths)
}

fn reject_collisions(extra: Vec<String>, paths: Vec<String>) -> Result<()> {
    let collision = |a: &str, b: &str| {
        a == b
            || a.strip_prefix(b).is_some_and(|s| s.starts_with('/'))
            || b.strip_prefix(a).is_some_and(|s| s.starts_with('/'))
    };
    let targets = paths
        .iter()
        .map(|x| x.to_lowercase())
        .collect::<std::collections::BTreeSet<_>>();
    for file in extra {
        let name = file.trim_end_matches('/').to_lowercase();
        let prefix = format!("{name}/");
        let matches = targets
            .range(prefix.clone()..)
            .next()
            .is_some_and(|p| collision(&name, p))
            || name
                .match_indices('/')
                .any(|(i, _)| targets.contains(&name[..i]))
            || targets.contains(&name);
        ensure!(!matches, "Untracked or ignored data at risk: {file:?}");
    }
    Ok(())
}

// A revert writes paths from the selected parent. Cherry-pick writes the commit tree.
// Check the entire series before Git can apply its first commit.
fn check_replay(root: &Path, op: &str, oid: &str, mainline: Option<usize>) -> Result<()> {
    let parents = checked_parents(root, oid)?;
    let parents: Vec<_> = parents.split_whitespace().collect();
    ensure!(
        parents.len() <= 1 || mainline.is_some(),
        "Select a merge parent with -m N"
    );
    let n = mainline.unwrap_or(1);
    ensure!(
        n > 0 && (mainline.is_none() || n <= parents.len()),
        "Invalid mainline parent"
    );
    if op == "cherry-pick" {
        safe_checkout(root, oid)?;
    } else if let Some(parent) = parents.get(n - 1) {
        safe_checkout(root, parent)?;
    }
    Ok(())
}

pub(super) fn replay(root: &Path, op: &str, a: &[String]) -> Result<Vec<String>> {
    let (mainline, rest) = if arg(a, 0)? == "-m" {
        (Some(arg(a, 1)?.parse::<usize>()?), &a[2..])
    } else {
        (None, a)
    };
    ensure!(!rest.is_empty(), "Select at least one commit");
    let mut args = vec![op.to_owned()];
    if let Some(n) = mainline {
        args.extend(["-m".into(), n.to_string()]);
    }
    if op == "revert" {
        args.push("--no-edit".into());
    }
    for r in rest {
        let oid = rev(root, r)?;
        check_replay(root, op, &oid, mainline)?;
        args.push(oid);
    }
    Ok(args)
}

pub(super) fn undo_parent(root: &Path, oid: &str) -> Result<Option<String>> {
    let parents = checked_parents(root, oid)?;
    ensure!(
        parents.split_whitespace().count() <= 1,
        "Select a merge parent explicitly with reset"
    );
    Ok((!parents.is_empty()).then_some(parents))
}

fn reset(root: &Path, undo: bool, a: &[String], j: &mut Journal) -> Result<()> {
    no_sequence(root)?;
    let old = rev(root, "HEAD")?;
    let mode = arg(a, 0)?;
    ensure!(
        matches!(mode, "soft" | "mixed") || (!undo && mode == "hard"),
        "Choose soft or mixed. Hard requires explicit reset"
    );
    let target = if undo {
        undo_parent(root, &old)?
    } else {
        Some(rev(root, arg(a, 1)?)?)
    };
    let original = j.dirty(root)?;
    j.rescue(root, &old, "before-reset")?;
    let Some(target) = target else {
        let name = text(root, &["symbolic-ref", "HEAD"])?;
        ensure!(name.starts_with("refs/heads/"), "Select a local branch");
        // Prepare the empty index and acquire Git's lock before deleting the
        // root ref. A busy index must never turn mixed undo into soft undo.
        let empty = if mode == "mixed" {
            let next = changes::Index::from(None)?;
            next.run(root, &["read-tree", "--empty"], None)?;
            Some(next.data()?)
        } else {
            None
        };
        return changes::Index::with_index_lock(
            root,
            &original,
            &Some(old.clone()),
            &None,
            empty.as_deref(),
            || {
                ensure!(
                    text(root, &["symbolic-ref", "HEAD"])? == name,
                    "Branch changed"
                );
                bytes(root, &["update-ref", "-d", &name, &old])?;
                Ok(())
            },
        );
    };
    if mode == "hard" {
        safe_checkout(root, &target)?;
    }
    ensure!(head(root)?.as_ref() == Some(&old), "HEAD changed");
    bytes(root, &["reset", &format!("--{mode}"), &target, "--"])?;
    ensure!(
        head(root)?.as_ref() == Some(&target),
        "Unexpected reset result"
    );
    Ok(())
}

fn safe_rebase(root: &Path, target: &str) -> Result<()> {
    let extra = paths(root, &["ls-files", "--others", "-z"])?;
    if extra.is_empty() {
        return Ok(());
    }
    // A replayed commit may create and later remove a path absent from both tips.
    let writes = paths(
        root,
        &[
            "log",
            "--no-merges",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--format=",
            "--name-only",
            "--diff-filter=AMT",
            "-z",
            &format!("{target}..HEAD"),
            "--",
        ],
    )?;
    reject_collisions(extra, writes)
}

fn safe_remaining(root: &Path, which: &str) -> Result<()> {
    let path = match which {
        "cherry-pick" | "revert" => "sequencer/todo",
        "rebase" => "rebase-merge/git-rebase-todo",
        _ => return Ok(()),
    };
    let todo = gitpath(root, path)?;
    if !todo.try_exists()? {
        return Ok(());
    }
    let extras = paths(root, &["ls-files", "--others", "-z"])?;
    if extras.is_empty() {
        return Ok(());
    }
    for line in fs::read_to_string(todo)?.lines() {
        let mut words = line.split_whitespace();
        let Some(command) = words.next() else {
            continue;
        };
        if command.starts_with('#')
            || matches!(
                command,
                "break" | "b" | "drop" | "d" | "noop" | "label" | "l" | "update-ref" | "u"
            )
        {
            continue;
        }
        ensure!(
            matches!(
                command,
                "pick"
                    | "p"
                    | "revert"
                    | "reword"
                    | "r"
                    | "edit"
                    | "e"
                    | "fixup"
                    | "f"
                    | "squash"
                    | "s"
            ),
            "Custom sequencer action. Check untracked files before continuing in Git"
        );
        let id = words
            .find(|s| !matches!(*s, "-c" | "-C"))
            .context("Missing sequencer commit")?;
        let oid = rev(root, id)?;
        if command == "revert" {
            for parent in text(root, &["show", "-s", "--format=%P", &oid])?.split_whitespace() {
                safe_checkout(root, parent)?
            }
        } else {
            safe_checkout(root, &oid)?
        }
    }
    Ok(())
}

fn resume(root: &Path, action: &str, which: &str, j: &mut Journal) -> Result<()> {
    ensure!(
        matches!(which, "merge" | "rebase" | "cherry-pick" | "revert"),
        "Unknown sequence"
    );
    ensure!(which != "merge" || action != "skip", "Merge cannot skip");
    let repo = crate::repository::Repo::discover(root)?;
    let stamp = conflict::sequence_stamp(&repo)?;
    if action != "abort" {
        safe_remaining(root, which)?;
    }
    if action == "continue" {
        ensure!(
            bytes(root, &["ls-files", "-u", "-z"])?.is_empty(),
            "Resolve all conflicts first"
        );
    }
    if action == "abort" || action == "skip" {
        if let Some(oid) = head(root)? {
            j.rescue(root, &oid, "before-abort")?;
        }
        if let Ok(oid) = rev(root, "ORIG_HEAD") {
            safe_checkout(root, &oid)?;
        }
    }
    j.dirty(root)?;
    ensure!(
        repo.unchanged() && stamp == conflict::sequence_stamp(&repo)?,
        "Operation or files changed while creating the recovery journal. Review again"
    );
    let flag = format!("--{action}");
    let args = [which, &flag];
    if action == "continue" && std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
        tty(root, &args)?;
    } else {
        bytes(root, &args)?;
    }
    Ok(())
}

pub(in crate::ops) fn execute(
    root: &Path,
    op: &str,
    a: &[String],
    j: &mut Journal,
    expected: Option<(&str, &str)>,
) -> Result<String> {
    match op {
        "resolve" | "mergetool" => return resolve(root, a, op == "mergetool", j),
        "undo" | "reset" => reset(root, op == "undo", a, j)?,
        "continue" | "skip" | "abort" => resume(root, op, arg(a, 0)?, j)?,
        _ => {
            no_sequence(root)?;
            let old = head(root)?;
            j.dirty(root)?;
            if let Some(oid) = &old {
                j.rescue(root, oid, "before-integrate")?;
            }
            if matches!(op, "cherry-pick" | "revert") {
                let resolved = replay(root, op, a)?;
                let args: Vec<_> = resolved.iter().map(String::as_str).collect();
                if let Some((branch, tip)) = expected {
                    ensure!(
                        old.as_deref() == Some(tip)
                            && text(root, &["symbolic-ref", "HEAD"])? == branch
                            && bytes(
                                root,
                                &[
                                    "status",
                                    "--porcelain",
                                    "--untracked-files=no",
                                    "--ignore-submodules=none"
                                ]
                            )?
                            .is_empty(),
                        "Cherry-pick target changed · review again"
                    );
                }
                ensure!(head(root)? == old, "HEAD changed");
                let mut cmd = command(root, &args);
                if expected.is_some() {
                    cmd.env("GIT_NO_REPLACE_OBJECTS", "1");
                }
                check(run(cmd, None)?, op).context(
                    "Inspect applied commits, conflicts and sequencer before continuing",
                )?;
            } else {
                let target = rev(root, arg(a, 0)?)?;
                safe_checkout(root, &target)?;
                if matches!(op, "rebase" | "rebase-i") {
                    safe_rebase(root, &target)?;
                }
                ensure!(head(root)? == old, "HEAD changed");
                match op {
                    "rebase-i" => {
                        let mut args = vec![
                            "rebase",
                            "--interactive",
                            "--no-autostash",
                            "--no-update-refs",
                        ];
                        if a.get(1).is_some_and(|s| s == "autosquash") {
                            args.push("--autosquash");
                        }
                        args.push(&target);
                        tty(root, &args)?;
                    }
                    "rebase" => {
                        bytes(
                            root,
                            &["rebase", "--no-autostash", "--no-update-refs", &target],
                        )?;
                    }
                    "ff" | "merge" | "squash" => {
                        let flag = match op {
                            "ff" => "--ff-only",
                            "merge" => "--no-ff",
                            _ => "--squash",
                        };
                        bytes(
                            root,
                            &[
                                "merge",
                                "--no-edit",
                                "--no-autostash",
                                "--no-overwrite-ignore",
                                flag,
                                &target,
                            ],
                        )?;
                        if op == "squash" {
                            ensure!(head(root)? == old, "Unexpected HEAD after squash");
                        }
                    }
                    _ => bail!("Unknown integration action"),
                }
            }
        }
    }
    Ok(format!(
        "{}\nrecovery {}",
        text(root, &["status", "--short", "--branch"])?,
        j.id()
    ))
}
