//! Cross-feature regressions. Real Git, synthetic data and a user profile scoped
//! to an isolated child process. No global chdir, user config or network.
use forkrock::{ops, repository::Repo};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn isolated(name: &str, check: impl FnOnce(&Path)) {
    if env::var("FORKROCK_REGRESSION").as_deref() == Ok(name) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo A");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "--template=", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("core.autocrlf", "false"),
        ] {
            git(&root, &["config", k, v]);
        }
        write(&root, ".gitignore", ".env\nprivate/\n");
        write(&root, "file", "base\n");
        write(&root, "peer", "base\n");
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "init"]);
        check(&root);
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let mut child = Command::new(env::current_exe().unwrap());
    for (name, _) in env::vars_os() {
        if name.to_string_lossy().to_uppercase().starts_with("GIT_") {
            child.env_remove(name);
        }
    }
    let out = child
        .current_dir(temp.path())
        .args(["--exact", name, "--nocapture"])
        .env("FORKROCK_REGRESSION", name)
        .env("FORKROCK_STATE_DIR", temp.path().join("profile"))
        .env("HOME", temp.path())
        .env("USERPROFILE", temp.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{name}: {}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git(r: &Path, a: &[&str]) -> String {
    let output = Command::new("git").current_dir(r).args(a).output().unwrap();
    assert!(
        output.status.success(),
        "{a:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end_matches('\n')
        .to_owned()
}

fn write(r: &Path, p: &str, s: &str) {
    fs::write(r.join(p), s).unwrap();
}
fn read(r: &Path, p: &str) -> Vec<u8> {
    fs::read(r.join(p)).unwrap()
}
fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}
fn op(r: &Path, a: &[&str]) -> String {
    ops::execute(r, &args(a)).unwrap_or_else(|e| panic!("{a:?}: {e:#}"))
}
fn preview(r: &Path, a: &[&str]) -> String {
    ops::preview(r, &args(a)).unwrap_or_else(|e| panic!("{a:?}: {e:#}"))
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    oid: String,
    branch: Vec<u8>,
    index: Vec<u8>,
    disk: Vec<Option<Vec<u8>>>,
}

fn snapshot(r: &Path) -> Snapshot {
    let admin = PathBuf::from(git(r, &["rev-parse", "--absolute-git-dir"]));
    Snapshot {
        oid: git(r, &["rev-parse", "HEAD"]),
        branch: read(&admin, "HEAD"),
        index: read(&admin, "index"),
        disk: ["file", "peer", ".env", "private/key", "new"]
            .map(|p| fs::read(r.join(p)).ok())
            .into(),
    }
}

fn protected(r: &Path, a: &[&str]) {
    let before = snapshot(r);
    let result = ops::execute(r, &args(a));
    assert_eq!(snapshot(r), before, "{a:?} changed a protected layer");
    assert!(result.is_err(), "Unexpected success: {a:?}");
}

#[test]
fn ignored_data_during_integration() {
    isolated("ignored_data_during_integration", |r| {
        git(r, &["checkout", "-qb", "secret"]);
        write(r, ".env", "tracked\n");
        git(r, &["add", "-f", ".env"]);
        git(r, &["commit", "-qm", "track"]);
        let add = git(r, &["rev-parse", "HEAD"]);
        git(r, &["rm", ".env"]);
        git(r, &["commit", "-qm", "stop tracking"]);
        let remove = git(r, &["rev-parse", "HEAD"]);
        git(r, &["checkout", "-q", "main"]);
        write(r, ".env", "unrelated local data\n");
        for a in [
            ["cherry-pick", add.as_str()],
            ["revert", remove.as_str()],
            ["detach", add.as_str()],
            ["merge", add.as_str()],
            ["rebase", add.as_str()],
        ] {
            protected(r, &a);
        }
        assert_eq!(read(r, ".env"), b"unrelated local data\n");
    });
}

#[test]
fn ignored_data_during_stash_restore() {
    isolated("ignored_data_during_stash_restore", |r| {
        write(r, ".env", "staged\n");
        git(r, &["add", "-f", ".env"]);
        git(r, &["stash", "push", "-q"]);
        let oid = git(r, &["rev-parse", "refs/stash"]);
        write(r, ".env", "local ignored value\n");
        for a in [
            vec!["stash-apply", oid.as_str()],
            vec!["stash-pop", &oid],
            vec!["stash-branch", "rescue", &oid],
        ] {
            protected(r, &a);
            assert_eq!(git(r, &["rev-parse", "refs/stash"]), oid);
        }
    });
}

#[test]
fn switch_preserves_three_layers() {
    isolated("switch_preserves_three_layers", |r| {
        git(r, &["checkout", "-qb", "other"]);
        write(r, "peer", "branch version\n");
        git(r, &["commit", "-qam", "advance peer"]);
        git(r, &["checkout", "-qb", "collision"]);
        write(r, "file", "collision\n");
        git(r, &["commit", "-qam", "diverge"]);
        git(r, &["checkout", "-q", "main"]);
        write(r, "file", "only in index\n");
        git(r, &["add", "file"]);
        write(r, "file", "base\n");
        write(r, ".env", "ignored");
        write(r, "new", "untracked");
        assert_eq!(git(r, &["diff", "HEAD", "--", "file"]), "");
        let before = snapshot(r);
        assert!(preview(r, &["commit", "sample"]).contains("+only in index"));
        assert_eq!(snapshot(r), before);
        op(r, &["switch", "other"]);
        assert_eq!(git(r, &["symbolic-ref", "HEAD"]), "refs/heads/other");
        assert_eq!(git(r, &["show", "HEAD:file"]), "base");
        assert_eq!(git(r, &["show", ":file"]), "only in index");
        assert_eq!(read(r, "file"), b"base\n");
        assert_eq!(read(r, "peer"), b"branch version\n");
        assert_eq!(read(r, ".env"), b"ignored");
        assert_eq!(read(r, "new"), b"untracked");
        protected(r, &["switch", "collision"]);
        let original = preview(r, &["commit", "sample"]);
        write(r, "peer", "external staging");
        git(r, &["add", "peer"]);
        assert_ne!(preview(r, &["commit", "sample"]), original);
    });
}

#[test]
fn mixed_transfer_conflict_and_lock() {
    isolated("mixed_transfer_conflict_and_lock", |r| {
        let b = r.parent().unwrap().join("repo B");
        let dst = b.to_str().unwrap();
        git(r, &["worktree", "add", "-q", "-b", "other", dst]);
        write(r, "file", "source\n");
        git(r, &["add", "file"]);
        write(r, ".env", "private A");
        write(&b, ".env", "private B");
        write(&b, "file", "overlap\n");
        git(&b, &["add", "file"]);
        write(&b, "file", "unstaged overlap\n");
        let transfer = ["move", dst, "file", "staged", "0", "keep"];
        let before = snapshot(&b);
        assert!(ops::preview(r, &args(&transfer)).is_err());
        protected(r, &transfer);
        assert_eq!(snapshot(&b), before);
        git(
            &b,
            &[
                "restore",
                "--source=HEAD",
                "--staged",
                "--worktree",
                "--",
                "file",
            ],
        );
        write(&b, "peer", "index B\n");
        git(&b, &["add", "peer"]);
        write(&b, "peer", "disk B\n");
        let before = snapshot(&b);
        let lock = PathBuf::from(git(&b, &["rev-parse", "--absolute-git-dir"])).join("index.lock");
        fs::write(&lock, b"other process").unwrap();
        protected(r, &transfer);
        assert_eq!(snapshot(&b), before);
        assert_eq!(fs::read(&lock).unwrap(), b"other process");
        fs::remove_file(lock).unwrap();
        write(r, ".git/index.lock", "external source lock");
        protected(r, &transfer);
        assert_eq!(read(r, ".git/index.lock"), b"external source lock");
        assert_eq!(git(&b, &["show", ":peer"]), "index B");
        assert_eq!(read(&b, "peer"), b"disk B\n");
        assert_eq!(read(&b, ".env"), b"private B");
        let recovery = op(r, &["recovery"]);
        assert!(recovery.contains("stopped"));
        if snapshot(&b) != before {
            assert_eq!(git(&b, &["show", ":file"]), "source");
            assert_eq!(read(&b, "file"), b"source\n");
            let id = recovery.split_whitespace().next().unwrap();
            let log = op(r, &["recovery", id]);
            assert!(log.contains("B_verified") && !log.contains("A_verified"));
            op(r, &["extract", id, "../snapshot"]);
            assert!(r.join("../snapshot/journal.txt").is_file());
        }
    });
}

#[test]
fn detached_worktree_repair_and_rescue() {
    isolated("detached_worktree_repair_and_rescue", |r| {
        let b = r.parent().unwrap().join("repo B");
        let d = r.parent().unwrap().join("moved B");
        let path = b.to_str().unwrap();
        let moved = d.to_str().unwrap();
        git(r, &["worktree", "add", "--detach", path, "HEAD"]);
        op(r, &["wt-lock", path, "manual lock"]);
        let repo = Repo::discover(r).unwrap();
        let peer = Repo::discover(&b).unwrap();
        let w = repo
            .worktrees()
            .unwrap()
            .into_iter()
            .find(|tree| tree.path == peer.root)
            .unwrap();
        assert_eq!(w.branch, "detached");
        assert_eq!(w.lock.as_deref(), Some("locked manual lock"));
        op(r, &["wt-unlock", path]);
        write(r, "file", "staged in A");
        git(r, &["add", "file"]);
        let before = snapshot(r);
        assert_eq!(git(&b, &["show", ":file"]), "base");
        write(&b, "peer", "unique detached version\n");
        git(&b, &["commit", "-qam", "unique"]);
        let oid = git(&b, &["rev-parse", "HEAD"]);
        let saved = snapshot(&b);
        fs::rename(&b, &d).unwrap();
        assert!(peer.verify().is_err());
        assert!(repo.worktrees().unwrap().iter().any(|w| w.stale));
        protected(r, &["wt-remove", path]);
        op(r, &["wt-repair", moved]);
        assert_eq!(snapshot(&d), saved);
        protected(r, &["wt-remove", moved]);
        assert_eq!(snapshot(&d), saved);
        op(r, &["rescue", "keep-detached", &oid]);
        assert_eq!(git(r, &["rev-parse", "refs/heads/keep-detached"]), oid);
        fs::create_dir(d.join("private")).unwrap();
        write(&d, "private/key", "keep this");
        protected(r, &["wt-remove", moved]);
        assert_eq!(read(&d, "private/key"), b"keep this");
        fs::remove_file(d.join("private/key")).unwrap();
        fs::remove_dir(d.join("private")).unwrap();
        op(r, &["wt-remove", moved]);
        assert!(!d.exists());
        assert_eq!(snapshot(r), before);
    });
}

#[test]
fn stash_selected_by_oid_after_reordering() {
    isolated("stash_selected_by_oid_after_reordering", |r| {
        let b = r.parent().unwrap().join("repo B");
        git(
            r,
            &["worktree", "add", "-q", "-b", "other", b.to_str().unwrap()],
        );
        write(r, "file", "stash A\n");
        git(r, &["stash", "push", "-q", "-m", "A"]);
        let target = git(r, &["rev-parse", "refs/stash"]);
        assert!(op(r, &["stash-list"]).contains(&target));
        write(&b, "peer", "stash B\n");
        git(&b, &["stash", "push", "-q", "-m", "B"]);
        let latest = git(&b, &["rev-parse", "refs/stash"]);
        assert_ne!(target, latest);
        let before = snapshot(&b);
        op(r, &["stash-pop", &target]);
        assert_eq!(read(r, "file"), b"stash A\n");
        assert_eq!(read(r, "peer"), b"base\n");
        assert_eq!(git(r, &["stash", "list", "--format=%H"]), latest);
        assert_eq!(snapshot(&b), before);
    });
}

#[test]
fn conflict_preview_detects_manual_edits() {
    isolated("conflict_preview_detects_manual_edits", |r| {
        git(r, &["checkout", "-qb", "side"]);
        write(r, "file", "theirs\n");
        git(r, &["commit", "-qam", "theirs"]);
        git(r, &["checkout", "-q", "main"]);
        write(r, "file", "ours\n");
        git(r, &["commit", "-qam", "ours"]);
        let main = git(r, &["rev-parse", "HEAD"]);
        let error = ops::execute(r, &args(&["rebase", "side"])).unwrap_err();
        assert!(format!("{error:#}").contains("Unresolved conflicts"));
        let stages = git(r, &["ls-files", "-u"]);
        assert_eq!(stages.lines().count(), 3);
        let first = preview(r, &["resolve", "file", "ours"]);
        assert!(first.contains("--- working tree"));
        write(r, "file", "resolved\nexternal line outside conflict\n");
        let second = preview(r, &["resolve", "file", "ours"]);
        assert_ne!(first, second);
        assert!(second.contains("external line outside conflict"));
        assert_eq!(git(r, &["ls-files", "-u"]), stages);
        op(r, &["resolve", "file", "manual"]);
        write(r, "new", "independent addition\n");
        git(r, &["add", "new"]);
        let before = snapshot(r);
        let report = preview(r, &["continue", "rebase"]);
        assert!(report.contains("new"), "{report}");
        assert_eq!(snapshot(r), before);
        // The noninteractive client declines to edit the message. Keep the
        // resolved index intact so an external Git session can finish it.
        let entries = git(r, &["ls-files", "--stage"]);
        assert!(ops::execute(r, &args(&["continue", "rebase"])).is_err());
        assert_eq!(git(r, &["ls-files", "--stage"]), entries);
        assert_eq!(git(r, &["rev-parse", "HEAD"]), before.oid);
        assert_eq!(snapshot(r).disk, before.disk);
        git(r, &["rebase", "--continue"]);
        assert_eq!(git(r, &["symbolic-ref", "HEAD"]), "refs/heads/main");
        assert_ne!(git(r, &["rev-parse", "HEAD"]), main);
        assert_eq!(
            git(r, &["rev-parse", "HEAD^"]),
            git(r, &["rev-parse", "side"])
        );
        assert_eq!(
            git(r, &["show", "HEAD:file"]),
            "resolved\nexternal line outside conflict"
        );
        assert_eq!(git(r, &["show", "HEAD:new"]), "independent addition");
        assert_eq!(git(r, &["ls-files", "-u"]), "");
    });
}

#[test]
fn partial_context_and_custom_prefixes() {
    isolated("partial_context_and_custom_prefixes", |r| {
        let name = "some [id].txt";
        let base = (0..23).map(|i| format!("line {i}\n")).collect::<String>() + "tail";
        let first = base.replace("line 4\n", "first\n");
        let disk = first.replace("tail", "TAIL");
        write(r, name, &base);
        write(r, "some i.txt", "neighbor");
        git(r, &["add", "."]);
        git(r, &["commit", "-qm", "add paths"]);
        git(r, &["config", "diff.mnemonicPrefix", "true"]);
        git(r, &["config", "diff.srcPrefix", "old/"]);
        git(r, &["config", "diff.dstPrefix", "new/"]);
        let index_name = format!(":{name}");
        for context in ["0", "1", "3", "8"] {
            git(r, &["config", "diff.context", context]);
            write(r, name, &disk);
            write(r, "some i.txt", "neighbor on disk");
            op(r, &["stage-hunk", name, "0"]);
            assert_eq!(git(r, &["show", &index_name]), first);
            assert_eq!(read(r, name), disk.as_bytes());
            op(r, &["unstage-hunk", name, "0"]);
            assert_eq!(git(r, &["show", &index_name]), base);
            op(r, &["discard-hunk", name, "1"]);
            assert_eq!(read(r, name), first.as_bytes());
            assert_eq!(git(r, &["show", ":some i.txt"]), "neighbor");
            assert_eq!(read(r, "some i.txt"), b"neighbor on disk");
        }
    });
}

#[test]
fn hard_reset_evidence_and_no_overwrite() {
    isolated("hard_reset_evidence_and_no_overwrite", |r| {
        write(r, "file", "next head\n");
        git(r, &["commit", "-qam", "advance"]);
        write(r, "file", "index only\n");
        git(r, &["add", "file"]);
        write(r, "file", "disk only\n");
        write(r, ".env", "ignored\n");
        write(r, "new", "untracked\n");
        let before = snapshot(r);
        let outcome = op(r, &["reset", "hard", "HEAD^"]);
        assert_eq!(read(r, "file"), b"base\n");
        assert_eq!(read(r, ".env"), b"ignored\n");
        assert_eq!(read(r, "new"), b"untracked\n");
        let id = outcome.split_whitespace().last().unwrap();
        let log = op(r, &["recovery", id]);
        assert!(log.contains(&before.oid));
        let out = r.parent().unwrap().join("evidence");
        let dest = out.to_str().unwrap();
        op(r, &["extract", id, dest]);
        let bodies = fs::read_dir(&out)
            .unwrap()
            .map(|entry| fs::read(entry.unwrap().path()).unwrap())
            .collect::<Vec<_>>();
        assert!(bodies.contains(&before.index));
        assert!(bodies.iter().any(|b| b == b"index only\n"));
        assert!(bodies.iter().any(|b| b == b"disk only\n"));
        write(&out, "journal.txt", "manual note");
        assert!(ops::execute(r, &args(&["extract", id, dest])).is_err());
        assert_eq!(read(&out, "journal.txt"), b"manual note");
    });
}

fn history(r: &Path, a: &[&str]) -> String {
    forkrock::history::execute(r, &args(a), &std::sync::atomic::AtomicBool::new(false))
        .unwrap_or_else(|e| panic!("{a:?}: {e:#}"))
}

#[test]
fn ignored_intermediate_rebase_and_replay() {
    isolated("ignored_intermediate_rebase_and_replay", |r| {
        git(r, &["checkout", "-qb", "side"]);
        write(r, "file", "first independent edit\n");
        git(r, &["commit", "-qam", "advance"]);
        let harmless = git(r, &["rev-parse", "HEAD"]);
        write(r, ".env", "briefly tracked\n");
        git(r, &["add", "-f", ".env"]);
        git(r, &["commit", "-qm", "add env"]);
        let incoming = git(r, &["rev-parse", "HEAD"]);
        git(r, &["rm", ".env"]);
        git(r, &["commit", "-qm", "drop env"]);
        git(r, &["checkout", "-q", "main"]);
        write(r, "peer", "another change\n");
        git(r, &["commit", "-qam", "main advanced"]);
        write(r, ".env", "local ignored");
        protected(r, &["cherry-pick", &harmless, &incoming]);
        git(r, &["checkout", "--no-overwrite-ignore", "side"]);
        protected(r, &["rebase", "main"]);
        assert_eq!(read(r, ".env"), b"local ignored");
    });
}

#[test]
fn merge_forecast_does_not_change_indexes() {
    isolated("merge_forecast_does_not_change_indexes", |r| {
        let b = r.parent().unwrap().join("repo B");
        let path = b.to_str().unwrap();
        git(r, &["worktree", "add", "-q", "-b", "other", path]);
        for dir in [r, &b] {
            write(dir, "new", "same\n");
            git(dir, &["add", "new"]);
            git(
                dir,
                &["commit", "-qm", if dir == r { "first" } else { "second" }],
            );
        }
        let inspect = |expected: &str| {
            let snapshots = (snapshot(r), snapshot(&b));
            let report = op(r, &["compare", path, "new"]);
            assert!(report.contains(expected), "{report}");
            assert_eq!(snapshots, (snapshot(r), snapshot(&b)));
        };
        inspect("committed changes: clean");
        write(&b, "new", "different\n");
        git(&b, &["commit", "-qam", "amended", "--amend"]);
        inspect("committed changes: conflicts");
    });
}

#[test]
fn side_comparison_and_patch_equivalence() {
    isolated("side_comparison_and_patch_equivalence", |r| {
        let base = git(r, &["rev-parse", "HEAD"]);
        git(r, &["checkout", "-qb", "feature"]);
        write(r, "file", "fix\n");
        git(r, &["commit", "-qam", "fix"]);
        let source = git(r, &["rev-parse", "HEAD"]);
        git(r, &["checkout", "-q", "main"]);
        write(r, "peer", "unrelated\n");
        git(r, &["commit", "-qam", "other"]);
        let pair = history(r, &["compare", "main", "feature"]);
        let from_base = history(r, &["compare-base", "main", "feature"]);
        assert!(pair.contains("a/peer") && pair.contains("b/file"));
        assert!(
            from_base.contains(&base)
                && !from_base.contains("a/peer")
                && from_base.contains("b/file")
        );
        op(r, &["cherry-pick", &source]);
        assert_ne!(git(r, &["rev-parse", "HEAD"]), source);
        assert!(history(r, &["equivalent", &source, "main"]).contains("по git cherry"));
        assert!(!history(r, &["contains", &source]).contains("refs/heads/main"));
        assert_eq!(read(r, "file"), b"fix\n");
    });
}

#[test]
fn fast_forward_and_squash_have_distinct_ancestry() {
    isolated("fast_forward_and_squash_have_distinct_ancestry", |r| {
        let base = git(r, &["rev-parse", "HEAD"]);
        git(r, &["branch", "squashed"]);
        git(r, &["checkout", "-qb", "feature"]);
        write(r, "file", "changed\n");
        git(r, &["commit", "-qam", "change"]);
        let feature = git(r, &["rev-parse", "HEAD"]);
        git(r, &["checkout", "-q", "main"]);
        op(r, &["ff", "feature"]);
        assert_eq!(git(r, &["rev-parse", "HEAD"]), feature);
        assert_eq!(git(r, &["rev-list", "--count", "HEAD"]), "2");
        op(r, &["switch", "squashed"]);
        op(r, &["squash", "feature"]);
        assert_eq!(git(r, &["rev-parse", "HEAD"]), base);
        op(r, &["commit", "combined"]);
        assert_ne!(git(r, &["rev-parse", "HEAD"]), feature);
        assert_eq!(
            git(r, &["rev-parse", "HEAD^{tree}"]),
            git(r, &["rev-parse", "feature^{tree}"])
        );
        assert_eq!(git(r, &["show", "-s", "--format=%P", "HEAD"]), base);
        assert!(!history(r, &["contains", &feature]).contains("refs/heads/squashed"));
    });
}

#[test]
fn reintroduced_path_and_blame_whitespace() {
    isolated("reintroduced_path_and_blame_whitespace", |r| {
        let first = git(r, &["rev-parse", "HEAD"]);
        write(r, "file", "  base\n");
        git(r, &["commit", "-qam", "format"]);
        let format = git(r, &["rev-parse", "HEAD"]);
        git(r, &["rm", "file"]);
        git(r, &["commit", "-qm", "remove"]);
        let deletion = git(r, &["rev-parse", "HEAD"]);
        write(r, "file", "reintroduced\n");
        git(r, &["add", "file"]);
        git(r, &["commit", "-qm", "new episode"]);
        let before = snapshot(r);
        let versions = history(r, &["versions", "file", "HEAD", "--patch"]);
        assert_eq!(versions.matches("начало эпизода").count(), 2, "{versions}");
        assert!(versions.contains("конец эпизода"));
        let previous = format!("{deletion}^");
        assert_eq!(history(r, &["file", "file", &previous]), "  base\n");
        let original = history(r, &["blame", "file", &format]);
        let spaces = history(r, &["blame", "file", &format, "-w"]);
        assert!(original.contains(&format[..10]), "{original}");
        assert!(
            spaces.contains(&first[..10]) && spaces.contains("-w"),
            "{spaces}"
        );
        assert_eq!(before, snapshot(r));
    });
}

fn shallow_tip(r: &Path) -> PathBuf {
    write(r, "file", "later\n");
    git(r, &["commit", "-qam", "visible tip"]);
    let dst = r.parent().unwrap().join("shallow");
    git(
        r,
        &[
            "clone",
            "-q",
            "--no-local",
            "--depth=1",
            "--",
            ".",
            dst.to_str().unwrap(),
        ],
    );
    git(&dst, &["remote", "remove", "origin"]);
    dst
}

#[test]
fn shallow_tip_rejects_undo_amend_and_replay() {
    isolated("shallow_tip_rejects_undo_amend_and_replay", |r| {
        let dst = shallow_tip(r);
        let before = snapshot(&dst);
        for cmd in [
            ["undo", "soft"],
            ["undo", "mixed"],
            ["amend", "new message"],
            ["cherry-pick", "HEAD"],
            ["revert", "HEAD"],
        ] {
            let argv = args(&cmd);
            for result in [ops::preview(&dst, &argv), ops::execute(&dst, &argv)] {
                let message = format!("{:#}", result.unwrap_err());
                assert!(message.contains("shallow"), "{cmd:?}: {message}");
            }
            assert_eq!(snapshot(&dst), before);
        }
    });
}

#[test]
fn mixed_undo_of_root_requires_the_index_lock_before_deleting_the_branch() {
    isolated(
        "mixed_undo_of_root_requires_the_index_lock_before_deleting_the_branch",
        |r| {
            write(r, "file", "staged\n");
            git(r, &["add", "file"]);
            write(r, "file", "working\n");
            let lock = r.join(".git/index.lock");
            fs::write(&lock, "another writer").unwrap();
            protected(r, &["undo", "mixed"]);
            assert_eq!(fs::read(&lock).unwrap(), b"another writer");
            fs::remove_file(lock).unwrap();
            op(r, &["undo", "mixed"]);
            assert_eq!(git(r, &["symbolic-ref", "HEAD"]), "refs/heads/main");
            assert!(git(r, &["branch", "--list"]).is_empty());
            assert!(git(r, &["ls-files"]).is_empty());
            assert_eq!(read(r, "file"), b"working\n");
        },
    );
}

#[test]
fn shallow_search_discloses_missing_history() {
    isolated("shallow_search_discloses_missing_history", |r| {
        let dst = shallow_tip(r);
        let before = snapshot(&dst);
        let command = |query: &str| {
            forkrock::history::execute(
                &dst,
                &args(&["search", query]),
                &std::sync::atomic::AtomicBool::new(false),
            )
        };
        let result = command("title:init").unwrap_err();
        assert!(result.to_string().contains("shallow"), "{result}");
        assert!(command("title:visible").unwrap().contains("shallow"));
        assert_eq!(snapshot(&dst), before);
    });
}

#[test]
fn filtered_graph_keeps_real_parent() {
    isolated("filtered_graph_keeps_real_parent", |r| {
        let first = git(r, &["rev-parse", "HEAD"]);
        write(r, "peer", "notes\n");
        git(r, &["commit", "-qam", "hidden parent"]);
        let parent = git(r, &["rev-parse", "HEAD"]);
        write(r, "file", "revision\n");
        git(r, &["commit", "-qam", "tip"]);
        let rows = forkrock::history::log(
            r,
            "literal:file",
            true,
            10,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].detail.contains(&format!("← {}", &parent[..10])));
        assert_eq!(rows[1].oid, first);
        assert!(rows[1].graph.contains('⋮'));
        let actual = history(r, &["show", &rows[0].oid]);
        assert_eq!(actual.lines().nth(1), Some(parent.as_str()));
    });
}

#[test]
fn external_worktrees_without_focus() {
    use forkrock::workspace::{Monitor, Update, Workspace};
    use std::time::{Duration, Instant};
    isolated("external_worktrees_without_focus", |r| {
        let ws = Workspace::open(Repo::discover(r).unwrap()).unwrap();
        let monitor = Monitor::start(&ws);
        let b = r.parent().unwrap().join("repo B");
        let path = b.to_str().unwrap();
        let wait_for = |present: bool| {
            let start = Instant::now();
            let mut scanned = false;
            loop {
                for update in monitor.updates() {
                    match update {
                        Update::Active(Ok((status, trees))) => {
                            assert_eq!(status.oid, ws.status.oid);
                            scanned = trees.iter().any(|tree| tree.branch == "other");
                            if !present && !scanned {
                                return;
                            }
                        }
                        // On Windows a child currently reading B can prevent
                        // removing that directory. Wait for its completion too.
                        Update::Other(_, summary)
                            if present && scanned && summary.state.is_ok() =>
                        {
                            return;
                        }
                        _ => {}
                    }
                }
                assert!(
                    start.elapsed() < Duration::from_secs(12),
                    "No update with sibling={present}"
                );
                std::thread::sleep(Duration::from_millis(25));
            }
        };
        let before = snapshot(r);
        git(r, &["worktree", "add", "-q", "-b", "other", path]);
        wait_for(true);
        git(r, &["worktree", "remove", path]);
        wait_for(false);
        assert_eq!(snapshot(r), before);
        drop(monitor);
    });
}

#[test]
fn replaced_checkout_invalidates_selection() {
    isolated("replaced_checkout_invalidates_selection", |r| {
        let ws = forkrock::workspace::Workspace::open(Repo::discover(r).unwrap()).unwrap();
        write(r, "file", "original working changes\n");
        let original = snapshot(r);
        let moved = r.parent().unwrap().join("original");
        fs::rename(r, &moved).unwrap();
        assert!(ws.validate().is_err());
        git(
            &moved,
            &["clone", "-q", "--no-local", "--", ".", r.to_str().unwrap()],
        );
        let next = snapshot(r);
        assert_eq!(next.oid, original.oid);
        assert!(ws.repo.verify().is_err());
        assert!(ws.validate().is_err());
        assert_eq!(snapshot(r), next);
        assert_eq!(snapshot(&moved), original);
    });
}
