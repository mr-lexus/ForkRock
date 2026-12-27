//! Ref and worktree changes. A full reference selects the object; a validated
//! short branch name is used only when Git expects a local branch.
use super::*;

pub(super) mod integrate;
pub(super) mod network;
mod stash;

pub(super) fn branch(root: &Path, name: &str) -> Result<String> {
    no_option(name)?;
    let full = format!("refs/heads/{name}");
    ensure!(name != "HEAD" && !name.starts_with('@'), "Invalid branch");
    bytes(root, &["check-ref-format", &full])?;
    Ok(full)
}
fn local(root: &Path, name: &str) -> Result<String> {
    rev(root, &branch(root, name)?)
}
fn tag(root: &Path, name: &str) -> Result<String> {
    let full = format!("refs/tags/{}", no_option(name)?);
    bytes(root, &["check-ref-format", &full])?;
    Ok(full)
}
fn registered(root: &Path, path: &str) -> Result<PathBuf> {
    let dir = verified_root(&root.join(path))?;
    let key = |p: &Path| {
        text(
            p,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
    };
    ensure!(
        key(root)? == key(&dir)? && dir != root,
        "Select a different worktree of this repository"
    );
    Ok(dir)
}
fn destination(root: &Path, path: &str) -> Result<PathBuf> {
    let dst = root.join(path);
    let name = dst
        .file_name()
        .context("Specify a new worktree directory")?;
    let parent = dst.parent().context("Missing parent")?;
    ensure!(
        !dst.try_exists()? && dst.symlink_metadata().is_err() && parent.is_dir(),
        "Destination must be new with an existing parent"
    );
    ensure!(
        !parent
            .canonicalize()?
            .starts_with(gitpath(root, ".")?.canonicalize()?),
        "Destination inside Git metadata"
    );
    Ok(parent.join(name))
}

fn worktree(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
    let path = arg(a, 0)?;
    if op == "wt-add" {
        ensure!(
            (2..=3).contains(&a.len()),
            "Expected destination, base and optional branch"
        );
        let dst = destination(root, path)?;
        let base = arg(a, 1)?;
        let dest = absolute(&dst)?;
        let mut args = vec!["worktree", "add"];
        let oid;
        let mut expected = None;
        match a.get(2).map(String::as_str) {
            Some("--detach") => {
                oid = rev(root, base)?;
                args.extend(["--detach", "--", dest, &oid]);
            }
            Some(requested) => {
                let track = requested.strip_prefix("--track=");
                let name = track.unwrap_or(requested);
                expected = Some(branch(root, name)?);
                oid = rev(root, base)?;
                if track.is_some() {
                    ensure!(
                        base.starts_with("refs/remotes/"),
                        "Use a full remote-tracking ref"
                    );
                    bytes(root, &["check-ref-format", base])?;
                    args.extend(["--track", "-b", name, "--", dest, base]);
                } else {
                    args.extend(["--no-track", "-b", name, "--", dest, &oid]);
                }
            }
            None => {
                oid = local(root, base)?;
                expected = Some(branch(root, base)?);
                args.extend(["--", dest, base]);
            }
        }
        j.log(&format!("add {dest:?} {oid} {expected:?}"))?;
        bytes(root, &args).context("Inspect worktree list and branch refs before retrying")?;
        registered(root, dest)?;
        ensure!(
            head(&dst)?.as_ref() == Some(&oid)
                && opt(&dst, &["symbolic-ref", "-q", "HEAD"])? == expected,
            "Worktree added with unexpected revision or branch"
        );
        return Ok(format!("{} {oid}", dst.display()));
    }
    if op == "wt-repair" {
        let p = root.join(path);
        ensure!(
            p.join(".git").symlink_metadata()?.is_file(),
            "Expected a moved linked worktree"
        );
        let link = fs::read_to_string(p.join(".git"))?;
        let target = link
            .trim()
            .strip_prefix("gitdir: ")
            .context("Invalid worktree link")?;
        let common = PathBuf::from(text(
            root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?);
        ensure!(
            p.join(target)
                .canonicalize()?
                .starts_with(common.join("worktrees").canonicalize()?),
            "Unknown worktree, refuse repair"
        );
        bytes(root, &["worktree", "repair", "--", absolute(&p)?])?;
        registered(root, path)?;
        return Ok("Worktree repaired".into());
    }
    let dir = registered(root, path)?;
    let target = absolute(&dir)?;
    let prior = head(&dir)?;
    match op {
        "wt-lock" => {
            let mut args = vec!["worktree", "lock"];
            if let Some(reason) = a.get(1) {
                args.extend(["--reason", reason]);
            }
            args.extend(["--", target]);
            bytes(root, &args)?;
        }
        "wt-unlock" => {
            bytes(root, &["worktree", "unlock", "--", target])?;
        }
        "wt-move" => {
            let dst = destination(root, arg(a, 1)?)?;
            let old = journal::read_index(&dir)?;
            bytes(root, &["worktree", "move", "--", target, absolute(&dst)?])?;
            registered(root, absolute(&dst)?)?;
            ensure!(
                head(&dst)? == prior && journal::read_index(&dst)? == old,
                "Moved worktree state changed"
            );
        }
        "wt-remove" => {
            no_sequence(&dir)?;
            let tip = prior.context("Unborn worktree")?;
            ensure!(
                text(
                    &dir,
                    &[
                        "rev-list",
                        "--max-count=1",
                        &tip,
                        "--not",
                        "--branches",
                        "--tags",
                        "--remotes"
                    ]
                )?
                .is_empty(),
                "Detached commit would be lost. Create a rescue branch first"
            );
            ensure!(
                bytes(
                    &dir,
                    &[
                        "status",
                        "--porcelain=v2",
                        "--ignored",
                        "--untracked-files=all",
                        "--ignore-submodules=none",
                        "-z"
                    ]
                )?
                .is_empty(),
                "Changes, untracked or ignored files present"
            );
            ensure!(
                bytes(&dir, &["ls-files", "--others", "-z"])?.is_empty()
                    && paths(&dir, &["ls-files", "-v", "-z"])?
                        .iter()
                        .all(|p| p.starts_with("H ")),
                "Sparse or unusual index"
            );
            ensure!(head(&dir)?.as_ref() == Some(&tip), "HEAD changed");
            bytes(root, &["worktree", "remove", "--", target])?;
            ensure!(!dir.try_exists()?, "Directory still exists after removal");
        }
        _ => bail!("Unknown worktree operation"),
    }
    text(root, &["worktree", "list"])
}

pub(super) fn preview(root: &Path, op: &str, a: &[String]) -> Result<String> {
    if op == "undo" {
        integrate::undo_parent(root, &rev(root, "HEAD")?)?;
    }
    match op {
        "wt-prune" => text(root, &["worktree", "prune", "--dry-run", "--verbose"]),
        "stash-list" => stash::list(root),
        "reflog" => text(
            root,
            &[
                "reflog",
                "show",
                "--no-color",
                "--max-count=100",
                no_option(a.first().map_or("HEAD", String::as_str))?,
            ],
        ),
        "remote-list" | "fetch" | "push" | "push-delete" => network::preview(root, op, a),
        "conflict" => integrate::sides(root, arg(a, 0)?),
        "resolve" | "mergetool" => Ok(format!(
            "{op} {a:?}\n{}",
            integrate::sides(root, arg(a, 0)?)?
        )),
        "cherry-pick" | "revert" => Ok(integrate::replay(root, op, a)?.join(" ")),
        "wt-remove" | "wt-move" | "wt-lock" | "wt-unlock" => {
            let p = registered(root, arg(a, 0)?)?;
            Ok(format!(
                "{} {:?}\n{}",
                p.display(),
                head(&p)?,
                text(&p, &["status", "--short", "--branch", "--ignored"])?
            ))
        }
        "wt-add" | "wt-repair" => Ok(format!("{a:?}\n{}", text(root, &["worktree", "list"])?)),
        "stash-selected" => stash::selected_preview(root, a),
        "stash-drop" | "stash-pop" | "stash-apply" | "stash-branch" | "stash-push" => Ok(format!(
            "{a:?}\n{}\n{}",
            stash::list(root)?,
            text(root, &["status", "--short", "--branch"])?
        )),
        "remote-url" | "remote-add" | "remote-remove" | "remote-rename" => {
            network::preview(root, op, a)
        }
        "reset" | "merge" | "ff" | "squash" | "rebase" | "rebase-i" => {
            let oid = rev(root, arg(a, usize::from(op == "reset"))?)?;
            Ok(format!(
                "{a:?} → {oid}\n{}\n{}",
                text(
                    root,
                    &["diff", "--no-ext-diff", "--no-textconv", "--stat", &oid]
                )?,
                text(root, &["status", "--short", "--branch"])?
            ))
        }
        "branch-delete" | "branch-rename" | "switch" | "track" => {
            Ok(format!("{a:?} · {}", local(root, &a[0])?))
        }
        "tag-delete" => Ok(format!(
            "{a:?} · {}",
            text(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    &tag(root, &a[0])?
                ]
            )?
        )),
        "detach" => Ok(format!("{a:?} · {}", rev(root, &a[0])?)),
        "undo" | "continue" | "skip" | "abort" => Ok(format!(
            "{a:?}\n{}\n{}",
            text(root, &["status", "--short", "--branch"])?,
            text(
                root,
                &[
                    "diff",
                    "--cached",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--stat"
                ]
            )?
        )),
        _ => Ok(format!("{a:?}")),
    }
}

pub(super) fn execute(root: &Path, op: &str, a: &[String], j: &mut Journal) -> Result<String> {
    match op {
        s if s.starts_with("wt-") => return worktree(root, op, a, j),
        s if s.starts_with("stash-") => return stash::execute(root, op, a, j),
        s if s.starts_with("remote-") || matches!(s, "push" | "fetch" | "push-delete") => {
            return network::execute(root, op, a, j);
        }
        "merge" | "ff" | "squash" | "rebase" | "rebase-i" | "cherry-pick" | "revert" | "abort"
        | "continue" | "skip" | "reset" | "undo" | "mergetool" | "resolve" => {
            let result = integrate::execute(root, op, a, j, None);
            // Merge can report conflicts only on stdout. Consult the index
            // instead of forwarding arbitrary Git or hook output.
            if result.is_err()
                && matches!(
                    op,
                    "merge" | "squash" | "rebase" | "cherry-pick" | "revert" | "continue"
                )
                && bytes(root, &["ls-files", "-u", "-z"]).is_ok_and(|entries| !entries.is_empty())
            {
                return result
                    .context("Unresolved conflicts. Open Resolve (F4) or inspect git status");
            }
            return result;
        }
        _ => {}
    }
    let name = arg(a, 0)?;
    let second = || arg(a, 1);
    let base = || rev(root, a.get(1).map_or("HEAD", String::as_str));
    match op {
        "branch" | "rescue" => {
            let oid = base()?;
            branch(root, name)?;
            bytes(root, &["branch", "--no-track", "--", name, &oid])?;
            ensure!(local(root, name)? == oid, "Branch changed");
        }
        "branch-rename" | "branch-delete" | "track" => {
            let old = local(root, name)?;
            match op {
                "branch-rename" => {
                    branch(root, second()?)?;
                    bytes(root, &["branch", "-m", "--", name, second()?])?;
                    ensure!(local(root, second()?)? == old, "Branch updated externally");
                }
                "branch-delete" => {
                    let h = rev(root, "HEAD")?;
                    ensure!(
                        run(
                            command(root, &["merge-base", "--is-ancestor", &old, &h]),
                            None
                        )?
                        .status
                        .success(),
                        "Branch has unmerged changes"
                    );
                    j.rescue(root, &old, "branch")?;
                    bytes(root, &["branch", "-d", "--", name])?;
                }
                _ => {
                    let upstream = second()?;
                    rev(root, upstream)?;
                    bytes(
                        root,
                        &[
                            "branch",
                            &format!("--set-upstream-to={upstream}"),
                            "--",
                            name,
                        ],
                    )?;
                }
            }
        }
        "switch" | "detach" => {
            no_sequence(root)?;
            let expected = if op == "switch" {
                Some(branch(root, name)?)
            } else {
                None
            };
            let oid = if expected.is_some() {
                local(root, name)?
            } else {
                rev(root, name)?
            };
            j.dirty(root)?;
            let mut args = vec!["checkout", "--no-guess", "--no-overwrite-ignore"];
            if expected.is_some() {
                args.push(name);
            } else {
                args.extend(["--detach", &oid]);
            }
            args.push("--");
            bytes(root, &args)?;
            ensure!(
                head(root)?.as_ref() == Some(&oid)
                    && opt(root, &["symbolic-ref", "-q", "HEAD"])? == expected,
                "Unexpected checkout result"
            );
        }
        "tag" | "tag-sign" | "tag-annotate" => {
            let full = tag(root, name)?;
            let oid = base()?;
            let mut args = vec!["tag"];
            if op != "tag" {
                args.extend([if op == "tag-sign" { "-s" } else { "-a" }, "-m", arg(a, 2)?]);
            }
            args.extend(["--", name, &oid]);
            bytes(root, &args)?;
            ensure!(rev(root, &full)? == oid, "Tag target changed");
            if op == "tag-sign" {
                bytes(root, &["verify-tag", "--", &full])?;
            }
        }
        "tag-delete" => {
            let full = tag(root, name)?;
            let old = text(root, &["rev-parse", "--verify", "--end-of-options", &full])?;
            j.rescue(root, &old, "tag")?;
            bytes(root, &["update-ref", "-d", &full, &old])?;
        }
        _ => bail!("Unknown operation. See operations help"),
    }
    Ok(format!("{op} completed; HEAD={:?}", head(root)?))
}
