//! Cross-feature regressions. Real Git, synthetic data and a user profile scoped
//! to an isolated child process. No global chdir, user config or network.
use forkrock::ops;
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
