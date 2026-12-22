use forkrock::{repository::Repo, workspace::Workspace};
use std::{path::Path, process::Command};

fn run(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=A",
            "-c",
            "user.email=a@example.invalid",
            "-c",
            "commit.gpgSign=false",
        ])
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
#[test]
fn preview_does_not_change_other_worktree() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let a = tmp.path().join("A");
    let b = tmp.path().join("B");
    run(tmp.path(), &["init", "--template=", "-b", "main", "A"]);
    run(&a, &["commit", "--allow-empty", "-m", "base"]);
    run(&a, &["worktree", "add", "-b", "task", "../B"]);
    std::fs::write(b.join("extra"), "draft")?;
    let wa = Workspace::open(Repo::discover(&a)?)?;
    let tree = wa.members.iter().find(|t| t.branch == "task").unwrap();
    assert_eq!(wa.summary(tree).state.unwrap().counts(), (0, 0, 1));
    let wb = Workspace::open(wa.resolve(tree)?)?;
    assert_eq!(wb.current()?.branch, "task");
    assert_eq!(wa.current()?.branch, "main");
    wa.validate()?;
    let mut observer = forkrock::workspace::Monitor::start(&wa);
    observer.refresh();
    observer.pause();
    assert!(observer.paused());
    assert!(observer.updates().next().is_none());
    run(&a, &["worktree", "move", "../B", "../C"]);
    assert!(wb.validate().is_err());
    assert!(wa.resolve(tree).is_err());
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("C/extra"))?,
        "draft"
    );
    Ok(())
}
