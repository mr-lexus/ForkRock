use forkrock::repository::{Layer, Repo};
use std::path::Path;
use std::process::Command;
fn git(cwd: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(cwd)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
        ])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
#[test]
fn discovery_and_read_only_status() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a/project");
    let b = tmp.path().join("b/project");
    let nested = a.join("dir/deeper");
    std::fs::create_dir_all(&nested).unwrap();
    git(&a, &["init", "--template=", "-b", "main"]);
    let root = Repo::discover(&nested).unwrap();
    assert_eq!(Repo::discover(&a).unwrap(), root);
    assert!(root.status().unwrap().oid.is_empty());
    let file = a.join("[id] name.txt");
    std::fs::write(&file, b"original\n").unwrap();
    git(&a, &["add", "."]);
    git(&a, &["commit", "-m", "init"]);
    git(&a, &["worktree", "add", "--detach", b.to_str().unwrap()]);
    let other = Repo::discover(&b).unwrap();
    assert_eq!(root.common, other.common);
    assert_ne!(root.admin, other.admin);
    assert_eq!(root.worktrees().unwrap().len(), 2);
    std::fs::write(&file, b"index\n").unwrap();
    git(&a, &["add", "."]);
    std::fs::write(&file, b"original\n").unwrap();
    let index = std::fs::read(root.admin.join("index")).unwrap();
    let s = root.status().unwrap();
    assert_eq!(s.counts(), (1, 1, 0));
    assert!(other.status().unwrap().changes.is_empty());
    assert!(
        root.diff(&s.changes[0], Layer::Index)
            .unwrap()
            .contains("+index")
    );
    assert!(
        root.diff(&s.changes[0], Layer::Disk)
            .unwrap()
            .contains("-index")
    );
    assert!(root.diff(&s.changes[0], Layer::Total).unwrap().is_empty());
    assert_eq!(std::fs::read(root.admin.join("index")).unwrap(), index);
    git(&a, &["worktree", "move", b.to_str().unwrap(), "../moved"]);
    std::fs::create_dir(&b).unwrap();
    assert!(other.verify().is_err());
    git(tmp.path(), &["init", "--bare", "--template=", "bare.git"]);
    assert!(Repo::discover(&tmp.path().join("bare.git")).unwrap().bare);
}

#[test]
fn diagnose_without_git() {
    let empty = tempfile::tempdir().unwrap();
    for (flag, code) in [("--version", 0), ("--diagnose", 2)] {
        let r = Command::new(env!("CARGO_BIN_EXE_forkrock"))
            .arg(flag)
            .env("PATH", empty.path())
            .current_dir(empty.path())
            .output()
            .unwrap();
        assert_eq!(r.status.code(), Some(code));
    }
}
