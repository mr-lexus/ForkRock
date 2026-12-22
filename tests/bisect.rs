use forkrock::bisect::{execute, result_oid, result_oids};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

// Launch each scenario in a fresh test process so the app profile and all Git
// configuration stay temporary without mutating process-wide variables.
fn isolated(name: &str, test: impl FnOnce(&Path)) {
    if env::var("FORKROCK_TEST_CASE").as_deref() == Ok(name) {
        let tmp = tempfile::tempdir().unwrap();
        test(tmp.path());
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let mut child = Command::new(env::current_exe().unwrap());
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().to_uppercase().starts_with("GIT_") {
            child.env_remove(key);
        }
    }
    let status = child
        .args(["--exact", name, "--nocapture"])
        .env("FORKROCK_TEST_CASE", name)
        .env("FORKROCK_STATE_DIR", tmp.path().join("test profile"))
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(tmp.path())
        .status()
        .unwrap();
    assert!(status.success(), "Fixture {name} failed");
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

fn history(root: &Path, n: usize) -> Vec<String> {
    git(root, &["init", "--template=", "-b", "main"]);
    fs::write(root.join(".gitignore"), ".env\n").unwrap();
    let mut ids = Vec::new();
    for i in 1..=n {
        fs::write(root.join("version.txt"), format!("step {i}\n")).unwrap();
        fs::write(
            root.join("feature.txt"),
            if i > n / 2 { "bad\n" } else { "good\n" },
        )
        .unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", &format!("Step {i}")]);
        ids.push(git(root, &["rev-parse", "HEAD"]));
    }
    ids
}

fn call(root: &Path, args: &[&str]) -> anyhow::Result<String> {
    let a: Vec<_> = args.iter().map(|s| s.to_string()).collect();
    execute(root, &a, &AtomicBool::new(false))
}

fn trial(report: &str) -> PathBuf {
    PathBuf::from(
        report
            .lines()
            .find_map(|s| s.strip_prefix("Worktree: "))
            .unwrap(),
    )
}

#[test]
fn manual_search_preserves_source_and_handles_skips() {
    isolated("manual_search_preserves_source_and_handles_skips", |root| {
        let ids = history(root, 3);
        git(
            root,
            &["bisect", "start", "--no-checkout", &ids[2], &ids[0], "--"],
        );
        let previous = git(root, &["bisect", "log"]);
        fs::write(root.join("version.txt"), "staged").unwrap();
        git(root, &["add", "version.txt"]);
        fs::write(root.join("version.txt"), "disk").unwrap();
        let index = fs::read(root.join(".git/index")).unwrap();
        assert!(call(root, &["start", &ids[2], &ids[0]]).is_err());
        assert!(call(root, &["start", "HEAD", "HEAD"]).is_err());
        let start = call(root, &["start", &ids[0], "HEAD"]).unwrap();
        let w = trial(&start);
        assert!(start.contains(&format!("Candidate: {}", ids[1])));
        assert_eq!(git(&w, &["rev-parse", "HEAD"]), ids[1]);
        assert!(call(root, &["start", &ids[0], "HEAD"]).is_err());
        let result = call(root, &["good"]).unwrap();
        assert!(result.contains(&format!("First bad commit: {}", ids[2])));
        assert_eq!(git(&w, &["rev-parse", "HEAD"]), ids[1]);
        assert_eq!(result_oid(root).unwrap().as_ref(), Some(&ids[2]));
        call(root, &["reset"]).unwrap();
        assert!(w.is_dir());
        call(root, &["cleanup"]).unwrap();
        assert!(!w.exists());
        call(root, &["start", &ids[0], "HEAD"]).unwrap();
        let result = call(root, &["skip"]).unwrap();
        assert!(result.contains(&format!(
            "Possible first bad commits:\n{}\n{}",
            ids[2], ids[1]
        )));
        assert!(result_oid(root).unwrap().is_none());
        assert_eq!(result_oids(root).unwrap(), [ids[2].clone(), ids[1].clone()]);
        assert!(
            call(root, &["log"])
                .unwrap()
                .contains(&format!("skip {}", ids[1]))
        );
        call(root, &["reset"]).unwrap();
        call(root, &["cleanup"]).unwrap();
        call(root, &["start", &ids[0], "HEAD"]).unwrap();
        call(root, &["bad"]).unwrap();
        assert_eq!(result_oid(root).unwrap().as_ref(), Some(&ids[1]));
        call(root, &["reset"]).unwrap();
        call(root, &["cleanup"]).unwrap();
        call(root, &["start", &ids[1], &ids[2]]).unwrap();
        assert_eq!(result_oid(root).unwrap().as_ref(), Some(&ids[2]));
        assert_eq!(git(root, &["bisect", "log"]), previous);
        assert_eq!(git(root, &["rev-parse", "HEAD"]), ids[2]);
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
        assert_eq!(fs::read(root.join("version.txt")).unwrap(), b"disk");
    });
}

#[test]
fn automatic_search_and_stop() {
    isolated("automatic_search_and_stop", |root| {
        let ids = history(root, 17);
        let start = call(root, &["start", &ids[0], "HEAD"]).unwrap();
        let w = trial(&start);
        let mut notifications = vec![];
        let test = ["test", "git", "rev-parse", "HEAD"].map(String::from);
        let t = forkrock::bisect::execute_with_progress(
            root,
            &test,
            &AtomicBool::new(false),
            |step, oid| notifications.push((step, oid.to_owned())),
        )
        .unwrap();
        assert!(t.contains("Paused without marking"));
        let head = git(&w, &["rev-parse", "HEAD"]);
        assert_eq!(notifications, vec![(1, head.clone())]);
        assert!(t.contains(&head));
        let timed = call(
            root,
            &[
                "run",
                "--timeout",
                "1",
                "git",
                "-c",
                "alias.probe=!sleep 30",
                "probe",
            ],
        )
        .unwrap();
        assert!(timed.contains("Timed out"), "{timed}");
        assert_eq!(git(&w, &["rev-parse", "HEAD"]), head);
        for code in ["101", "126", "127", "128"] {
            let r = call(
                root,
                &[
                    "run",
                    "git",
                    "-c",
                    &format!("alias.probe=!exit {code}"),
                    "probe",
                ],
            )
            .unwrap();
            assert!(r.contains("Paused without marking"), "{r}");
            assert_eq!(git(&w, &["rev-parse", "HEAD"]), head);
        }
        let cancel = AtomicBool::new(false);
        let args: Vec<_> = ["run", "git", "-c", "alias.probe=!sleep 30", "probe"]
            .map(String::from)
            .into();
        thread::scope(|scope| {
            let job = scope.spawn(|| execute(root, &args, &cancel));
            for _ in 0..100 {
                if call(root, &["status"]).unwrap().contains("Bisect: Testing") {
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            assert!(call(root, &["bad"]).is_err());
            cancel.store(true, Ordering::Release);
            assert!(job.join().unwrap().unwrap().contains("Cancelled"));
        });
        assert_eq!(git(&w, &["rev-parse", "HEAD"]), head);
        let result = call(
            root,
            &[
                "run",
                "git",
                "diff",
                "--exit-code",
                &ids[0],
                "--",
                "feature.txt",
            ],
        )
        .unwrap();
        assert!(
            result.contains(&format!("First bad commit: {}", ids[8])),
            "{result}"
        );
        assert_eq!(result_oid(root).unwrap().as_ref(), Some(&ids[8]));
        call(root, &["reset"]).unwrap();
        call(root, &["cleanup"]).unwrap();
        call(root, &["start", &ids[0], &ids[2]]).unwrap();
        let result = call(
            root,
            &["run", "git", "-c", "alias.probe=!exit 125", "probe"],
        )
        .unwrap();
        assert!(result.contains("Possible first bad commits:"), "{result}");
    });
}

#[test]
fn preserve_local_work_and_refuse_substitution() {
    isolated("preserve_local_work_and_refuse_substitution", |root| {
        let ids = history(root, 5);
        let w = trial(&call(root, &["start", &ids[0], "HEAD"]).unwrap());
        fs::write(w.join("version.txt"), "temporary local work").unwrap();
        assert!(call(root, &["good"]).is_err());
        assert!(call(root, &["run", "git", "status"]).is_err());
        fs::write(w.join(".env"), "dummy").unwrap();
        call(root, &["reset"]).unwrap();
        assert!(call(root, &["cleanup"]).is_err());
        assert_eq!(
            fs::read(w.join("version.txt")).unwrap(),
            b"temporary local work"
        );
        git(&w, &["restore", "--worktree", "--", "version.txt"]);
        assert!(call(root, &["cleanup"]).is_err());
        assert_eq!(fs::read(w.join(".env")).unwrap(), b"dummy");
        let w = trial(&call(root, &["start", &ids[0], "HEAD"]).unwrap());
        let moved = w.with_file_name("preserved");
        fs::rename(&w, &moved).unwrap();
        fs::create_dir(&w).unwrap();
        fs::write(w.join("unknown"), "external").unwrap();
        assert!(call(root, &["good"]).is_err());
        assert!(call(root, &["reset"]).is_err());
        assert!(call(root, &["cleanup"]).is_err());
        assert_eq!(fs::read(w.join("unknown")).unwrap(), b"external");
        let new = trial(&call(root, &["recover"]).unwrap());
        assert_ne!(new, w);
        assert!(moved.exists() && w.exists());
    });
}

#[test]
fn refuse_late_result_after_test_switches_head() {
    isolated("refuse_late_result_after_test_switches_head", |root| {
        let ids = history(root, 3);
        let w = trial(&call(root, &["start", "HEAD~2", "HEAD"]).unwrap());
        let before = git(&w, &["bisect", "log"]);
        let err = call(root, &["run", "git", "checkout", "--detach", &ids[0]]).unwrap_err();
        assert!(err.to_string().contains("HEAD changed"), "{err}");
        assert_eq!(git(&w, &["rev-parse", "HEAD"]), ids[0]);
        assert_eq!(git(&w, &["bisect", "log"]), before);
        assert!(call(root, &["resume"]).is_err());
        let fresh = trial(&call(root, &["recover"]).unwrap());
        assert_ne!(fresh, w);
        assert_eq!(git(&fresh, &["rev-parse", "HEAD"]), ids[1]);
        assert!(w.exists());
        assert!(result_oids(root).unwrap().is_empty());
    });
}

#[test]
fn preserve_changes_hidden_by_git_attributes() {
    isolated("preserve_changes_hidden_by_git_attributes", |root| {
        history(root, 1);
        git(root, &["config", "core.autocrlf", "false"]);
        git(
            root,
            &["config", "filter.mask.clean", "sed s/private/visible/g"],
        );
        fs::write(
            root.join(".gitattributes"),
            "id ident\nmasked filter=mask\n",
        )
        .unwrap();
        fs::write(root.join("id"), "$Id$\n").unwrap();
        fs::write(root.join("masked"), "visible\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "Attributes"]);
        for i in 1..=4 {
            fs::write(root.join("version.txt"), format!("v{i}\n")).unwrap();
            git(root, &["commit", "-qam", "Version"]);
        }
        let w = trial(&call(root, &["start", "HEAD~4", "HEAD"]).unwrap());
        let id = w.join("id");
        let original = fs::read(&id).unwrap();
        let edit = format!("$Id: {} $\n", "x".repeat(original.len() - 8));
        assert_eq!(edit.len(), original.len());
        fs::write(&id, &edit).unwrap();
        assert!(git(&w, &["status", "--porcelain=v2", "--ignored"]).is_empty());
        let err = call(root, &["good"]).unwrap_err();
        assert!(err.to_string().contains("Checkout bytes"), "{err}");
        assert_eq!(fs::read_to_string(&id).unwrap(), edit);
        fs::write(&id, &original).unwrap();
        call(root, &["good"]).unwrap();
        let masked = w.join("masked");
        fs::write(&masked, "private\n").unwrap();
        assert!(git(&w, &["status", "--porcelain=v2", "--ignored"]).is_empty());
        assert!(call(root, &["run", "git", "status"]).is_err());
        call(root, &["reset"]).unwrap();
        assert!(call(root, &["cleanup"]).is_err());
        assert_eq!(fs::read(&masked).unwrap(), b"private\n");
        fs::write(&masked, "visible\n").unwrap();
        fs::write(&id, &edit).unwrap();
        assert!(call(root, &["cleanup"]).is_err());
        assert_eq!(fs::read_to_string(&id).unwrap(), edit);
        fs::write(&id, &original).unwrap();
        call(root, &["cleanup"]).unwrap();
        assert!(!w.exists());
    });
}

#[test]
fn resume_checkout_after_ignored_collision() {
    isolated("resume_checkout_after_ignored_collision", |root| {
        let ids = history(root, 3);
        fs::write(root.join(".env"), "tracked").unwrap();
        git(root, &["add", "-f", ".env"]);
        git(root, &["commit", "-qm", "tracked for one commit"]);
        let fourth = git(root, &["rev-parse", "HEAD"]);
        git(root, &["rm", ".env"]);
        git(root, &["commit", "-qm", "remove path"]);
        let w = trial(&call(root, &["start", &ids[0], "HEAD"]).unwrap());
        assert_eq!(git(&w, &["rev-parse", "HEAD"]), ids[2]);
        fs::write(w.join(".env"), "ignored").unwrap();
        assert!(call(root, &["good"]).is_err());
        assert_eq!(fs::read(w.join(".env")).unwrap(), b"ignored");
        fs::rename(w.join(".env"), w.join("saved.env")).unwrap();
        call(root, &["resume"]).unwrap();
        let before = git(&w, &["rev-parse", "HEAD"]);
        assert_eq!(before, fourth);
        git(&w, &["bisect", "reset", "HEAD"]);
        assert!(call(root, &["resume"]).is_err());
        let next = trial(&call(root, &["recover"]).unwrap());
        assert_ne!(next, w);
        assert_eq!(git(&next, &["rev-parse", "HEAD"]), before);
        assert!(
            call(root, &["log"])
                .unwrap()
                .contains(&format!("good {}", ids[2]))
        );
    });
}

#[test]
fn cli_separate_invocations_and_program_resolution() {
    isolated("cli_separate_invocations_and_program_resolution", |root| {
        let ids = history(root, 3);
        let cli = |args: &[&str]| {
            let out = Command::new(env!("CARGO_BIN_EXE_forkrock"))
                .arg("--repo")
                .arg(root)
                .args(["--trust", "bisect"])
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        };
        let w = trial(&cli(&["start", &ids[0], "HEAD"]));
        assert!(cli(&["status"]).contains(&ids[1]));
        let filename = if cfg!(windows) {
            "fr_local_only.exe"
        } else {
            "fr_local_only"
        };
        fs::copy(env::current_exe().unwrap(), w.join(filename)).unwrap();
        let error = call(root, &["run", "fr_local_only"]).unwrap_err();
        assert!(
            error.to_string().contains("Cannot find test program"),
            "{error}"
        );
        assert!(cli(&["log"]).contains(&ids[1]));
        assert!(cli(&["bad"]).contains(&format!("First bad commit: {}", ids[1])));
        cli(&["reset"]);
        assert!(call(root, &["cleanup"]).is_err());
        assert!(w.join(filename).is_file());
    });
}
