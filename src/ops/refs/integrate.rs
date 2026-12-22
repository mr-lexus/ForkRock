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

fn safe_checkout(root: &Path, oid: &str) -> Result<()> {
    let extra = paths(root, &["ls-files", "--others", "-z"])?;
    if extra.is_empty() {
        return Ok(());
    }
    let paths = paths(root, &["ls-tree", "-r", "--name-only", "-z", oid])?;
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

fn reset(root: &Path, undo: bool, a: &[String], j: &mut Journal) -> Result<()> {
    no_sequence(root)?;
    let old = rev(root, "HEAD")?;
    let mode = arg(a, 0)?;
    ensure!(
        matches!(mode, "soft" | "mixed") || (!undo && mode == "hard"),
        "Choose soft or mixed. Hard requires explicit reset"
    );
    j.dirty(root)?;
    j.rescue(root, &old, "before-reset")?;
    let target = if undo {
        let parents = text(root, &["show", "-s", "--format=%P", &old])?;
        ensure!(
            parents.split_whitespace().count() <= 1,
            "Select a merge parent explicitly with reset"
        );
        if parents.is_empty() {
            let name = text(root, &["symbolic-ref", "HEAD"])?;
            ensure!(name.starts_with("refs/heads/"), "Select a local branch");
            bytes(root, &["update-ref", "-d", &name, &old])?;
            ensure!(head(root)?.is_none(), "Branch changed after undo");
            if mode == "mixed" {
                bytes(root, &["read-tree", "--empty"])?;
            }
            return Ok(());
        }
        parents
    } else {
        rev(root, arg(a, 1)?)?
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

fn resume(root: &Path, action: &str, which: &str, j: &mut Journal) -> Result<()> {
    ensure!(
        matches!(which, "merge" | "rebase" | "cherry-pick" | "revert"),
        "Unknown sequence"
    );
    ensure!(which != "merge" || action != "skip", "Merge cannot skip");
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
    let flag = format!("--{action}");
    let args = [which, &flag];
    if action == "continue" && std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
        tty(root, &args)?;
    } else {
        bytes(root, &args)?;
    }
    Ok(())
}

pub(super) fn execute(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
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
                let mut args = vec![op];
                let mut rest = a;
                if arg(a, 0)? == "-m" {
                    let n = arg(a, 1)?;
                    ensure!(n.parse::<usize>()? > 0, "Select a parent");
                    args.extend(["-m", n]);
                    rest = &a[2..];
                }
                ensure!(!rest.is_empty(), "Select at least one commit");
                if op == "revert" {
                    args.push("--no-edit");
                }
                let ids = rest
                    .iter()
                    .map(|v| rev(root, v))
                    .collect::<Result<Vec<_>>>()?;
                args.extend(ids.iter().map(String::as_str));
                ensure!(head(root)? == old, "HEAD changed");
                bytes(root, &args).context(
                    "Inspect applied commits, conflicts and sequencer before continuing",
                )?;
            } else {
                let target = rev(root, arg(a, 0)?)?;
                safe_checkout(root, &target)?;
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
