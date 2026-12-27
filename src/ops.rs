//! Explicit Git operations. Commands always start at the verified root.
//! Only the caller asks the user to confirm; execute() never retries a write.
use crate::git::git;
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{IsTerminal, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::{NamedTempFile, TempDir};

mod changes;
pub mod conflict;
mod discard_all;
pub mod ignore;
mod journal;
mod pick;
pub use pick::apply_pick;
mod refs;
mod selection;
mod series;
pub use discard_all::{DiscardPlan, prepare_discard_all, prepare_discard_selected};
use journal::Journal;
pub use refs::network::FetchSource;
pub(crate) use refs::network::validate as validate_remote;
pub use selection::{CommitPlan, Pick, prepare_commit};

pub fn help() -> &'static str {
    "stage|stage-ignored|unstage PATH...   stage-hunk|unstage-hunk|discard-hunk PATH INDEX
stage-lines|unstage-lines PATH HUNK FIRST LAST   discard PATH   why PATH   ignore PATH
commit|amend MESSAGE   groups JSON   groups-retry ID   undo soft|mixed   reset soft|mixed|hard REV
compare DEST PATH   copy|move DEST PATH staged|unstaged INDEX [disk|both|keep]
wt-add DEST BASE [BRANCH|--detach|--track=BRANCH]   wt-move PATH DEST   wt-lock PATH [REASON]
wt-unlock|wt-repair|wt-remove PATH   wt-prune   rescue BRANCH [REV]
branch NAME [BASE]   branch-rename OLD NEW   branch-delete NAME   track BRANCH UPSTREAM
switch BRANCH   detach REV   tag NAME [REV]   tag-annotate|tag-sign NAME REV MESSAGE   tag-delete NAME
remote-list   remote-add|remote-url NAME URL   remote-rename OLD NEW   remote-remove NAME
fetch REMOTE [prune]   push REMOTE REF [EXPECTED_OID]   push-delete REMOTE REF EXPECTED_OID
ff|merge|squash|rebase REV   rebase-i REV [autosquash]   cherry-pick|revert [-m N] REV...
continue|skip|abort merge|rebase|cherry-pick|revert   conflict|mergetool PATH
resolve PATH ours|theirs|manual|delete   stash-list   stash-push [keep-index] [untracked] [message=TEXT] [-- PATH...]
stash-apply|stash-pop OID [index]   stash-drop OID   stash-branch NAME OID
reflog [REF]   features [PATH]   recovery [ID]   extract ID DEST"
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn run(mut cmd: Command, input: Option<&[u8]>) -> Result<Output> {
    if !std::io::stdin().is_terminal() {
        cmd.env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "false");
    }
    let Some(bytes) = input else {
        return Ok(cmd.output()?);
    };
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().context("Git stdin unavailable")?;
    std::thread::scope(|s| {
        let handle = s.spawn(move || stdin.write_all(bytes));
        let out = child.wait_with_output()?;
        let sent = handle
            .join()
            .map_err(|_| anyhow::anyhow!("Git input interrupted"))?;
        if out.status.success() {
            sent?;
        }
        Ok(out)
    })
}

fn check(out: Output, action: &str) -> Result<Vec<u8>> {
    if !out.status.success() {
        // Git prints URLs, credentials, hook output and paths verbatim. Return only a known class.
        let error = String::from_utf8_lossy(&out.stderr);
        let reason = [
            "index.lock",
            "already exists",
            "not a git repository",
            "not a valid object",
            "would be overwritten",
            "not a valid branch name",
            "patch does not apply",
            "not fully merged",
            "unmerged files",
            "cannot lock ref",
            "is already used by worktree",
            "needs merge",
            "signing failed",
            "does not match index",
            "did not match any files",
            "nothing to commit",
            "stale info",
            "rejected",
            "Authentication failed",
            "Permission denied",
            "not found",
            "conflict",
            "No space left on device",
        ]
        .into_iter()
        .find(|r| error.contains(r))
        .unwrap_or("review current state, hooks and permissions");
        bail!("Git {action} ({}): {reason}", out.status);
    }
    Ok(out.stdout)
}

fn command(root: &Path, args: &[&str]) -> Command {
    let mut cmd = git(root);
    cmd.args(["--literal-pathspecs", "-c", "diff.autoRefreshIndex=false"])
        .args(args);
    cmd
}

fn bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    check(run(command(root, args), None)?, args[0])
}

fn string(data: Vec<u8>) -> Result<String> {
    Ok(String::from_utf8(data)
        .context("Non-UTF-8 Git path or output")?
        .trim_end_matches('\n')
        .to_owned())
}

fn text(root: &Path, args: &[&str]) -> Result<String> {
    string(bytes(root, args)?)
}

fn opt(root: &Path, args: &[&str]) -> Result<Option<String>> {
    let out = run(command(root, args), None)?;
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    Ok(Some(string(check(out, args[0])?)?))
}

fn paths(root: &Path, args: &[&str]) -> Result<Vec<String>> {
    bytes(root, args)?
        .split(|&b| b == 0)
        .filter(|x| !x.is_empty())
        .map(|x| {
            Ok(std::str::from_utf8(x)
                .context("Cannot safely represent path as UTF-8")?
                .to_owned())
        })
        .collect()
}

fn arg(args: &[String], i: usize) -> Result<&str> {
    args.get(i)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .context("Missing argument. See operations help")
}
fn no_option(s: &str) -> Result<&str> {
    ensure!(
        !s.is_empty() && !s.starts_with('-') && !s.chars().any(|c| c.is_control()),
        "Unsafe option or name"
    );
    Ok(s)
}
fn rev(root: &Path, s: &str) -> Result<String> {
    text(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{}^{{commit}}", no_option(s)?),
        ],
    )
}
// Git hides parents at a shallow boundary. Treating such a commit as a
// root would drop ancestry on amend, delete a branch on undo, or replay
// the whole tree instead of a single change.
fn checked_parents(root: &Path, oid: &str) -> Result<String> {
    let parents = text(root, &["show", "-s", "--format=%P", oid])?;
    if parents.is_empty() {
        let raw = bytes(root, &["--no-replace-objects", "cat-file", "commit", oid])?;
        ensure!(
            !raw.split(|&b| b == b'\n')
                .take_while(|line| !line.is_empty())
                .any(|line| line.starts_with(b"parent ")),
            "Missing parent at a shallow or rewritten history boundary. Inspect HEAD and fetch the missing history"
        );
    }
    Ok(parents)
}

fn head(root: &Path) -> Result<Option<String>> {
    opt(root, &["rev-parse", "--verify", "-q", "HEAD"])
}
fn gitpath(root: &Path, name: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(text(
        root,
        &["rev-parse", "--path-format=absolute", "--git-path", name],
    )?))
}
fn absolute(path: &Path) -> Result<&str> {
    path.to_str()
        .context("Cannot safely represent path as UTF-8")
}

fn verified_root(root: &Path) -> Result<PathBuf> {
    let actual = root.canonicalize()?;
    let git_root = if text(root, &["rev-parse", "--is-bare-repository"])? == "true" {
        text(root, &["rev-parse", "--absolute-git-dir"])?
    } else {
        text(root, &["rev-parse", "--show-toplevel"])?
    };
    ensure!(
        Path::new(&git_root).canonicalize()? == actual,
        "Worktree root changed"
    );
    Ok(PathBuf::from(git_root))
}

fn file_path(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        !name.is_empty() && !name.ends_with('/') && !name.contains('\0'),
        "Expected a file"
    );
    let mut path = root.to_path_buf();
    for c in Path::new(name).components() {
        let Component::Normal(part) = c else {
            bail!("Expected repository-relative path");
        };
        ensure!(
            !part.eq_ignore_ascii_case(".git"),
            "Git metadata cannot be edited"
        );
        #[cfg(windows)]
        ensure!(
            !part.to_string_lossy().contains(':') && !part.to_string_lossy().ends_with([' ', '.']),
            "Unsafe Windows path"
        );
        path.push(part);
        if path != root.join(name) && path.try_exists()? {
            ensure!(
                !path.symlink_metadata()?.file_type().is_symlink()
                    && path.canonicalize()?.starts_with(root.canonicalize()?),
                "Unsafe parent"
            );
        }
    }
    Ok(path)
}

fn no_sequence(root: &Path) -> Result<()> {
    for name in [
        "MERGE_HEAD",
        "REBASE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "BISECT_START",
    ] {
        ensure!(
            !gitpath(root, name)?.try_exists()?,
            "Finish active Git operation ({name}) first"
        );
    }
    ensure!(
        bytes(root, &["ls-files", "-u", "-z"])?.is_empty(),
        "Resolve conflicts first"
    );
    Ok(())
}

fn validate(op: &str, a: &[String]) -> Result<()> {
    let (min, max) = match op {
        "wt-prune" | "remote-list" | "stash-list" => (0, 0),
        "recovery" | "features" | "reflog" => (0, 1),
        "stage" | "stage-ignored" | "unstage" | "cherry-pick" | "revert" => (1, usize::MAX),
        "stash-push" => (0, usize::MAX),
        "discard-selected" => (3, usize::MAX),
        "stash-selected" | "ignore-rules" => (4, usize::MAX),
        "stop-ignore" => (4, 4),
        "branch" | "tag" | "rescue" | "fetch" | "wt-lock" | "stash-apply" | "stash-pop"
        | "rebase-i" => (1, 2),
        "wt-add" | "push" => (2, 3),
        "tag-sign" | "tag-annotate" | "push-delete" => (3, 3),
        "copy" | "move" => (4, 5),
        "stage-lines" | "unstage-lines" => (4, 4),
        "stage-hunk" | "unstage-hunk" | "discard-hunk" | "compare" | "wt-move"
        | "branch-rename" | "track" | "remote-add" | "remote-url" | "remote-rename" | "resolve"
        | "reset" | "stash-branch" | "extract" | "discard-all" => (2, 2),
        "why" | "ignore" | "discard" | "commit" | "amend" | "groups" | "groups-retry" | "undo"
        | "switch" | "detach" | "branch-delete" | "wt-remove" | "wt-repair" | "wt-unlock"
        | "tag-delete" | "remote-remove" | "ff" | "merge" | "squash" | "rebase" | "continue"
        | "skip" | "abort" | "conflict" | "mergetool" | "stash-drop" => (1, 1),
        _ => bail!("Unknown operation. See operations help"),
    };
    ensure!(
        (op != "discard-selected" || a.first().is_some_and(|s| s == "selected"))
            && (op != "discard-all" || a.first().is_some_and(|s| s != "selected"))
            && (min..=max).contains(&a.len())
            && a.iter().all(|v| !v.is_empty() && !v.contains('\0')),
        "Invalid {op} arguments. See operations help"
    );
    Ok(())
}

fn repo_version(root: &Path) -> Result<String> {
    let branch = opt(root, &["symbolic-ref", "-q", "HEAD"])?.unwrap_or_else(|| "detached".into());
    let oid = head(root)?.unwrap_or_else(|| "unborn".into());
    let index = journal::read_index(root)?
        .map(|v| hash(&v))
        .unwrap_or_else(|| "absent".into());
    Ok(format!(
        "{} · {branch} · HEAD {oid}\nindex {index}",
        root.display()
    ))
}

pub fn preview(root: &Path, args: &[String]) -> Result<String> {
    let root = verified_root(root)?;
    let op = arg(args, 0)?;
    let a = &args[1..];
    validate(op, a)?;
    let state = repo_version(&root)?;
    let detail = match op {
        "ignore-rules" | "stop-ignore" => ignore::preview(&root, op, a)?,
        "discard-all" | "discard-selected" => discard_all::preview(&root, a)?,
        "commit" | "amend" => {
            let mut opts = vec![
                "diff",
                "--cached",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--stat",
                "--patch",
            ];
            if op == "amend" && !checked_parents(&root, &rev(&root, "HEAD")?)?.is_empty() {
                opts.push("HEAD^");
            }
            let diff = String::from_utf8_lossy(&bytes(&root, &opts)?).into_owned();
            let author = text(&root, &["var", "GIT_AUTHOR_IDENT"])?;
            // Dates change between opening and confirming the preview.
            let identity = author.rsplitn(3, ' ').last().unwrap_or(&author);
            format!("Author: {identity}\n{}\n{diff}", a[0])
        }
        "stage" | "stage-ignored" | "unstage" | "stage-hunk" | "unstage-hunk" | "stage-lines"
        | "unstage-lines" | "discard" | "discard-hunk" | "ignore" => {
            changes::preview(&root, op, a)?
        }
        "copy" | "move" => changes::transfer(&root, a, op == "move", None)?,
        "groups" => series::groups(&root, arg(a, 0)?, None)?,
        "groups-retry" => series::groups(&root, &series::retry(&root, &a[0])?, None)?,
        "recovery" => journal::recovery(&root, op, a)?,
        "why" | "compare" | "features" => changes::inspect(&root, op, a)?,
        _ => refs::preview(&root, op, a)?,
    };
    ensure!(
        state == repo_version(&root)?,
        "Git state changed during preview"
    );
    if matches!(op, "discard-all" | "discard-selected") {
        return Ok(format!("{detail}\n\n{state}"));
    }
    Ok(format!("{op} · {state}\n{detail}"))
}

pub fn execute(root: &Path, args: &[String]) -> Result<String> {
    let root = verified_root(root)?;
    let op = arg(args, 0)?;
    let a = &args[1..];
    validate(op, a)?;
    if matches!(op, "recovery" | "extract") {
        return journal::recovery(&root, op, a);
    }
    if matches!(op, "why" | "compare" | "features") {
        return changes::inspect(&root, op, a);
    }
    if matches!(
        op,
        "stash-list" | "remote-list" | "conflict" | "reflog" | "wt-prune"
    ) {
        return refs::preview(&root, op, a);
    }
    let mut journal = Journal::begin(&root, op)?;
    let result = match op {
        "ignore-rules" | "stop-ignore" => ignore::execute(&root, op, a, &mut journal),
        "discard-all" | "discard-selected" => discard_all::execute(&root, a, &mut journal),
        "stage" | "stage-ignored" | "unstage" | "stage-hunk" | "unstage-hunk" | "stage-lines"
        | "unstage-lines" | "discard" | "discard-hunk" | "ignore" => {
            changes::edit(&root, op, a, &mut journal)
        }
        "copy" | "move" => changes::transfer(&root, a, op == "move", Some(&mut journal)),
        "commit" | "amend" | "groups" | "groups-retry" => {
            series::execute(&root, op, a, &mut journal)
        }
        _ => refs::execute(&root, op, a, &mut journal),
    };
    journal.finish(&root, result)
}
