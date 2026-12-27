use super::*;

pub(super) fn list(root: &Path) -> Result<String> {
    text(
        root,
        &["stash", "list", "--no-color", "--format=%H %gd %gs"],
    )
}
fn entries(root: &Path) -> Result<Vec<String>> {
    Ok(text(root, &["stash", "list", "--format=%H"])?
        .lines()
        .map(str::to_owned)
        .collect())
}

pub(super) fn execute(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
    if op == "stash-selected" {
        return selected(root, a, j);
    }
    let old = entries(root)?;
    if op == "stash-push" {
        no_sequence(root)?;
        let mut args = vec!["stash", "push"];
        let mut files = false;
        for token in a {
            if files {
                file_path(root, token)?;
                args.push(token);
            } else {
                match token.as_str() {
                    "keep-index" => args.push("--keep-index"),
                    s if s.starts_with("message=") => args.extend(["-m", &s[8..]]),
                    "untracked" => args.push("--include-untracked"),
                    "--" => {
                        files = true;
                        args.push("--");
                    }
                    _ => bail!("Expected keep-index, untracked or -- PATH..."),
                }
            }
        }
        ensure!(args.last() != Some(&"--"), "Missing stash paths");
        j.dirty(root)?;
        // A whole-tree stash -u uses a magic root pathspec internally. Forcing
        // literal pathspecs here makes Git record untracked files but leave them
        // on disk. Keep literal handling whenever the caller supplied paths.
        if !files && args.contains(&"--include-untracked") {
            let mut cmd = git(root);
            cmd.args(&args);
            check(run(cmd, None)?, "stash")?;
        } else {
            bytes(root, &args)?;
        }
        let new = entries(root)?;
        ensure!(
            new.len() == old.len() + 1 && new[1..] == old,
            "No stash created or list changed concurrently. Inspect stash-list"
        );
        return list(root);
    }
    let oid = arg(a, usize::from(op == "stash-branch"))?;
    let pos = old
        .iter()
        .position(|v| v == oid)
        .context("Choose an existing full stash OID from stash-list")?;
    ensure!(
        old.iter().filter(|v| v.as_str() == oid).count() == 1,
        "Ambiguous duplicate stash OID"
    );
    ensure!(
        matches!(
            op,
            "stash-pop" | "stash-drop" | "stash-apply" | "stash-branch"
        ),
        "Unknown stash action"
    );
    if op != "stash-drop" {
        let restore_index = op == "stash-branch" || a.get(1).is_some_and(|s| s == "index");
        ensure!(
            a.len() == 1 || (a.len() == 2 && restore_index),
            "Expected OID [index]"
        );
        // A stash can bring back ignored paths from its working tree, index
        // or untracked parent. Inspect them before switching branches or applying.
        integrate::safe_checkout(root, oid)?;
        let parents = text(root, &["show", "-s", "--format=%P", oid])?;
        let parents: Vec<_> = parents.split_whitespace().collect();
        ensure!((2..=3).contains(&parents.len()), "Unexpected stash layout");
        if restore_index {
            integrate::safe_checkout(root, parents[1])?;
        }
        if let Some(untracked) = parents.get(2) {
            integrate::safe_checkout(root, untracked)?;
        }
        j.dirty(root)?;
        if op == "stash-branch" {
            let branch_name = arg(a, 0)?;
            branch(root, branch_name)?;
            let base = rev(root, &format!("{oid}^1"))?;
            integrate::safe_checkout(root, &base)?;
            bytes(
                root,
                &[
                    "checkout",
                    "--no-overwrite-ignore",
                    "-b",
                    branch_name,
                    &base,
                    "--",
                ],
            )?;
        }
        let mut args = vec!["stash", "apply"];
        if restore_index {
            args.push("--index");
        }
        args.push(oid);
        bytes(root, &args).context("Check conflicts. The stash was not dropped")?;
        j.log("stash applied")?;
        if op != "stash-pop" {
            return Ok("Applied; stash retained".into());
        }
    }
    // Git cannot atomically compare-and-delete a reflog position. Keep the chain
    // reachable and check both before and after the single destructive operation.
    let chain = list(root)?;
    j.save("stash-list", chain.as_bytes())?;
    for (i, s) in old.iter().enumerate() {
        j.rescue(root, s, &format!("stash-{i}"))?;
    }
    ensure!(
        entries(root)? == old && list(root)? == chain,
        "Stash order changed. Nothing dropped"
    );
    bytes(root, &["stash", "drop", &format!("stash@{{{pos}}}")])?;
    let mut expected = old;
    expected.remove(pos);
    ensure!(
        entries(root)? == expected,
        "Stash list changed during drop. Inspect saved chain"
    );
    Ok(format!("Dropped {oid}; recovery {}", j.id()))
}

pub(super) fn selected_preview(root: &Path, a: &[String]) -> Result<String> {
    discard_all::stash_paths(root, &a[1..])?;
    Ok(format!(
        "Stash selected changes · {}\nIncludes staged and working changes for these paths only.\n{}",
        a[0],
        a[3..]
            .iter()
            .map(|p| format!("{p:?}"))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

// Git's path-limited stash can record unrelated staged content in the
// second parent. Build all three snapshots in private indexes instead.
fn selected(root: &Path, a: &[String], j: &mut Journal) -> Result<String> {
    use changes::Index;
    no_sequence(root)?;
    let message = &a[0];
    ensure!(
        !message.chars().any(char::is_control),
        "Use a one-line description"
    );
    let base = head(root)?.context("Create the first commit before stashing")?;
    let (staged, disk, loose) = discard_all::stash_paths(root, &a[1..])?;
    let index = Index::from_head(root)?;
    if !staged.is_empty() {
        let current = Index::copy_from_worktree(root, journal::read_index(root)?.as_deref())?;
        let source = format!("--source={}", current.tree(root)?);
        index.batch(
            root,
            &["restore", "--staged", &source],
            staged.iter().map(String::as_str),
        )?;
    }
    let indexed = text(
        root,
        &[
            "commit-tree",
            &index.tree(root)?,
            "-p",
            &base,
            "-m",
            "index on selected paths",
        ],
    )?;
    let work = Index::from_head(root)?;
    work.batch(root, &["add", "-A", "-f"], disk.iter().map(String::as_str))?;
    let tree = work.tree(root)?;
    let mut parents = vec!["commit-tree", &tree, "-p", &base, "-p", &indexed];
    let untracked;
    if !loose.is_empty() {
        let extras = Index::from(None)?;
        extras.batch(root, &["add", "-f"], loose.iter().map(String::as_str))?;
        untracked = text(
            root,
            &[
                "commit-tree",
                &extras.tree(root)?,
                "-m",
                "untracked files on selected paths",
            ],
        )?;
        parents.extend(["-p", &untracked]);
    }
    parents.extend(["-m", message]);
    let oid = text(root, &parents)?;
    // Verify the exact same paths, bytes, HEAD and index before publishing.
    discard_all::stash_paths(root, &a[1..])?;
    bytes(root, &["stash", "store", "-m", message, &oid])?;
    j.log(&format!("stored stash {oid}"))?;
    ensure!(
        entries(root)?.first() == Some(&oid),
        "Stash list changed. Working files kept"
    );
    let report = discard_all::execute(root, &a[1..], j)
        .context("Stash saved. Check working files and recovery before retrying")?;
    Ok(format!(
        "Saved stash {oid}\n{message}\n\n{}",
        report.lines().skip(2).collect::<Vec<_>>().join("\n")
    ))
}
