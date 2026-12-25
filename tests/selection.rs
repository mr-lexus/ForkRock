use forkrock::ops::{Pick, execute, prepare_commit, preview};
use std::{env, fs, path::Path, process::Command};

fn isolated(name: &str, body: impl FnOnce(&Path)) {
    if env::var("FORKROCK_SELECTION_CASE").as_deref() == Ok(name) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo A");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "--template=", "-b", "main"]);
        git(&root, &["config", "user.name", "Test"]);
        git(&root, &["config", "user.email", "test@example.invalid"]);
        git(&root, &["config", "core.autocrlf", "false"]);
        body(&root);
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(env::current_exe().unwrap());
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().to_uppercase().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    let result = cmd
        .args(["--exact", name, "--nocapture"])
        .current_dir(dir.path())
        .env("FORKROCK_SELECTION_CASE", name)
        .env("FORKROCK_STATE_DIR", dir.path().join("profile"))
        .env("HOME", dir.path())
        .env("USERPROFILE", dir.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}: {}\n{}",
        name,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}
fn git(root: &Path, a: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(root)
        .args(a)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{a:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

fn pick(path: &str, staged: bool) -> Pick {
    Pick {
        path: path.into(),
        staged,
        hunk: None,
        lines: None,
    }
}

fn init(r: &Path) {
    for name in ["file", "side"] {
        fs::write(r.join(name), "first\nsecond\nthird\nfourth\nlast\n").unwrap();
    }
    git(r, &["add", "."]);
    git(r, &["commit", "-qm", "init"]);
}

#[test]
fn first_commit_selects_only_explicit_new_paths() {
    isolated("first_commit_selects_only_explicit_new_paths", |r| {
        fs::write(r.join("[ab]"), "first\n").unwrap();
        fs::write(r.join("a"), "secret\n").unwrap();
        let plan = prepare_commit(r, Some(&[pick("[ab]", false)])).unwrap();
        assert_eq!(plan.files, ["[ab]"]);
        assert_eq!(plan.author, "Test <test@example.invalid>");
        assert_eq!(plan.branch, "main");
        assert!(plan.patch.contains("+first"));
        assert!(!plan.patch.contains("secret"));
        assert!(plan.remaining.is_empty());
        assert!(!r.join(".git/index").exists());
        plan.commit(r, "Initial commit").unwrap();
        assert_eq!(git(r, &["ls-tree", "--name-only", "HEAD"]), "[ab]");
        assert_eq!(git(r, &["status", "--short"]), "?? a");
        assert!(prepare_commit(r, None).is_err());
    })
}

#[test]
fn wide_selection_is_batched_and_never_uses_globs() {
    isolated("wide_selection_is_batched_and_never_uses_globs", |r| {
        let paths = (0..640)
            .map(|n| format!("long tracked path [{n:03}] with spaces for pathspec batching.txt"))
            .collect::<Vec<_>>();
        for path in &paths {
            fs::write(r.join(path), "old\n").unwrap();
        }
        git(r, &["add", "."]);
        git(r, &["commit", "-qm", "base"]);
        for path in &paths {
            fs::write(r.join(path), "new\n").unwrap();
        }
        let picks = paths
            .iter()
            .skip(1)
            .map(|p| pick(p, false))
            .collect::<Vec<_>>();
        let plan = prepare_commit(r, Some(&picks)).unwrap();
        assert_eq!(plan.files, paths[1..]);
        plan.commit(r, "Batch").unwrap();
        assert_eq!(git(r, &["diff", "--name-only"]), paths[0]);
        for path in &paths {
            fs::write(r.join(path), "staged value\n").unwrap();
        }
        let mut args = vec!["stage".to_owned()];
        args.extend_from_slice(&paths[1..]);
        assert!(preview(r, &args).unwrap().contains(&paths[639]));
        execute(r, &args).unwrap();
        assert_eq!(git(r, &["diff", "--name-only"]), paths[0]);
        args[0] = "unstage".into();
        assert!(preview(r, &args).unwrap().contains(&paths[639]));
        execute(r, &args).unwrap();
        assert_eq!(git(r, &["diff", "--cached", "--name-only"]), "");
        assert_eq!(git(r, &["diff", "--name-only"]), paths.join("\n"));
    })
}

#[test]
fn selected_staged_hunk_leaves_the_other_one_staged() {
    isolated("selected_staged_hunk_leaves_the_other_one_staged", |r| {
        let base = (1..=16).map(|i| format!("line {i}\n")).collect::<String>();
        fs::write(r.join("f"), &base).unwrap();
        git(r, &["add", "f"]);
        git(r, &["commit", "-qm", "init"]);
        git(r, &["tag", "main"]);
        let later = base.replace("line 15", "last");
        let staged = later.replace("line 2\n", "first\n");
        fs::write(r.join("f"), &staged).unwrap();
        git(r, &["add", "f"]);
        let disk = format!("{staged}disk\n");
        fs::write(r.join("f"), &disk).unwrap();
        let part = Pick {
            hunk: Some(1),
            ..pick("f", true)
        };
        let plan = prepare_commit(r, Some(&[part])).unwrap();
        assert_eq!(plan.remaining, ["f"]);
        assert_eq!(plan.branch, "main");
        plan.commit(r, "Selected hunk").unwrap();
        assert_eq!(git(r, &["show", "HEAD:f"]), later.trim_end());
        assert_eq!(git(r, &["show", ":f"]), staged.trim_end());
        assert_eq!(fs::read_to_string(r.join("f")).unwrap(), disk);
    })
}

#[test]
fn staged_and_working_changes_are_independent() {
    isolated("staged_and_working_changes_are_independent", |r| {
        init(r);
        fs::write(r.join("side"), "external\n").unwrap();
        git(r, &["add", "side"]);
        fs::write(r.join("file"), "FIRST\nsecond\nTHIRD\nfourth\nLAST\n").unwrap();
        let before = fs::read(r.join(".git/index")).unwrap();
        let picks = [(0, 1), (6, 7)].map(|range| Pick {
            hunk: Some(0),
            lines: Some(range),
            ..pick("file", false)
        });
        let plan = prepare_commit(r, Some(&picks)).unwrap();
        assert_eq!(plan.remaining, ["side"]);
        assert_eq!(fs::read(r.join(".git/index")).unwrap(), before);
        assert!(plan.patch.contains("+LAST") && !plan.patch.contains("+THIRD"));
        plan.commit(r, "Two edits").unwrap();
        assert_eq!(
            git(r, &["show", "HEAD:file"]),
            "FIRST\nsecond\nthird\nfourth\nLAST"
        );
        assert_eq!(git(r, &["show", ":side"]), "external");
        assert_eq!(git(r, &["diff", "--cached", "--name-only"]), "side");
        assert_eq!(git(r, &["diff", "--name-only"]), "file");
        fs::write(r.join("side"), "newer on disk\n").unwrap();
        let all = prepare_commit(r, None).unwrap();
        assert_eq!(all.files, ["side"]);
        assert!(all.patch.contains("+external") && !all.patch.contains("newer on disk"));
        assert!(all.summary.contains("-external\n+newer on disk"));
        assert!(all.remaining.is_empty());
        all.commit(r, "Staged").unwrap();
        assert_eq!(git(r, &["show", "HEAD:side"]), "external");
        assert_eq!(
            fs::read_to_string(r.join("side")).unwrap(),
            "newer on disk\n"
        );
        assert_eq!(git(r, &["diff", "--cached", "--name-only"]), "");
        assert_eq!(git(r, &["diff", "--name-only"]), "file\nside");
    })
}

#[test]
fn adjacent_replacements_keep_their_positions_and_unselected_staging() {
    isolated(
        "adjacent_replacements_keep_their_positions_and_unselected_staging",
        |r| {
            init(r);
            fs::write(r.join("side"), "external\n").unwrap();
            git(r, &["add", "side"]);
            let disk = "FIRST\nSECOND\nTHIRD\nfourth\nlast\n";
            fs::write(r.join("file"), disk).unwrap();
            let line = |i| Pick {
                hunk: Some(0),
                lines: Some((i, i)),
                ..pick("file", false)
            };
            let index = fs::read(r.join(".git/index")).unwrap();
            let plan = prepare_commit(r, Some(&[line(0), line(3), line(2), line(5)])).unwrap();
            assert_eq!(plan.remaining, ["side"]);
            assert_eq!(fs::read(r.join(".git/index")).unwrap(), index);
            plan.commit(r, "First and third").unwrap();
            let selected = "FIRST\nsecond\nTHIRD\nfourth\nlast";
            assert_eq!(git(r, &["show", "HEAD:file"]), selected);
            assert_eq!(git(r, &["show", ":file"]), selected);
            assert_eq!(git(r, &["show", ":side"]), "external");
            assert_eq!(fs::read_to_string(r.join("file")).unwrap(), disk);
        },
    )
}

#[test]
fn independent_patch_sides_preserve_the_other_lines() {
    isolated("independent_patch_sides_preserve_the_other_lines", |r| {
        fs::write(r.join("file"), b"a\nb\nc").unwrap();
        git(r, &["add", "file"]);
        git(r, &["commit", "-qm", "base"]);
        let disk = b"A\nB\nC";
        fs::write(r.join("file"), disk).unwrap();
        // The missing-newline marker after -c occupies row 3.
        let picks = [0, 5, 2, 6].map(|i| Pick {
            hunk: Some(0),
            lines: Some((i, i)),
            ..pick("file", false)
        });
        // Appending +C without removing the unterminated c would join them.
        let error = prepare_commit(r, Some(&picks[3..])).unwrap_err();
        assert!(error.to_string().contains("final newline"));
        let plan = prepare_commit(r, Some(&picks)).unwrap();
        plan.commit(r, "Delete a, add B and replace c").unwrap();
        let head = forkrock::repository::output(r, &["show", "HEAD:file"]).unwrap();
        assert_eq!(head, b"b\nB\nC");
        assert_eq!(fs::read(r.join("file")).unwrap(), disk);
    })
}

#[test]
fn mixed_edits_preserve_unselected_staging_in_same_file() {
    isolated(
        "mixed_edits_preserve_unselected_staging_in_same_file",
        |r| {
            init(r);
            fs::write(r.join("file"), "A\nsecond\nthird\nfourth\nlast\n").unwrap();
            git(r, &["add", "file"]);
            let work = "A\nsecond\nthird\nfourth\nZ\n";
            fs::write(r.join("file"), work).unwrap();
            let plan = prepare_commit(r, Some(&[pick("file", false)])).unwrap();
            assert_eq!(plan.remaining, ["file"]);
            assert!(plan.patch.contains("+Z") && !plan.patch.contains("+A"));
            plan.commit(r, "Z only").unwrap();
            assert_eq!(
                git(r, &["show", "HEAD:file"]),
                "first\nsecond\nthird\nfourth\nZ"
            );
            assert_eq!(git(r, &["show", ":file"]), work.trim_end());
            assert_eq!(fs::read_to_string(r.join("file")).unwrap(), work);

            fs::write(r.join("file"), "B\nsecond\nthird\nfourth\nZ\n").unwrap();
            assert!(prepare_commit(r, Some(&[pick("file", false)])).is_err());
            assert_eq!(git(r, &["show", ":file"]), work.trim_end());
            let plan = prepare_commit(r, Some(&[pick("file", true), pick("file", false)])).unwrap();
            assert!(plan.summary.contains("-A\n+B"));
            assert!(plan.patch.contains("-first\n+B"));
            plan.commit(r, "Both layers").unwrap();
            assert_eq!(git(r, &["status", "--short"]), "");
            assert_eq!(
                git(r, &["show", "HEAD:file"]),
                "B\nsecond\nthird\nfourth\nZ"
            );
        },
    )
}

#[test]
fn stale_input_and_foreign_locks_never_write() {
    isolated("stale_input_and_foreign_locks_never_write", |r| {
        init(r);
        let prepare = || prepare_commit(r, Some(&[pick("file", false)])).unwrap();
        fs::write(r.join("file"), "after\n").unwrap();
        let plan = prepare();
        fs::write(r.join("file"), "other\n").unwrap();
        let err = plan.commit(r, "Stale disk").unwrap_err();
        assert!(format!("{err:#}").contains("-after\n+other"), "{err:#}");
        let plan = prepare();
        fs::write(r.join("side"), "staged\n").unwrap();
        git(r, &["add", "side"]);
        assert!(plan.commit(r, "Stale index").is_err());
        let plan = prepare();
        git(r, &["switch", "-c", "other"]);
        assert!(plan.commit(r, "Stale branch").is_err());
        let plan = prepare();
        fs::write(r.join(".git/index.lock"), "foreign").unwrap();
        assert!(plan.commit(r, "Locked").is_err());
        assert_eq!(
            fs::read_to_string(r.join(".git/index.lock")).unwrap(),
            "foreign"
        );
        assert_eq!(git(r, &["show", ":side"]), "staged");
        assert_eq!(git(r, &["log", "-1", "--format=%s"]), "init");
    })
}

#[test]
fn staged_rename_and_disk_deletion_preserve_literal_paths() {
    isolated(
        "staged_rename_and_disk_deletion_preserve_literal_paths",
        |r| {
            init(r);
            git(r, &["mv", "file", "new path"]);
            fs::remove_file(r.join("side")).unwrap();
            let plan =
                prepare_commit(r, Some(&[pick("new path", true), pick("side", false)])).unwrap();
            assert_eq!(plan.files, ["file", "new path", "side"]);
            plan.commit(r, "Rename and remove").unwrap();
            assert_eq!(git(r, &["ls-tree", "--name-only", "HEAD"]), "new path");
            assert_eq!(git(r, &["status", "--short"]), "");
        },
    )
}

#[test]
fn changed_tree_from_hook_reports_oid_and_actual_patch() {
    isolated("changed_tree_from_hook_reports_oid_and_actual_patch", |r| {
        init(r);
        fs::create_dir_all(r.join(".git/hooks")).unwrap();
        let hook = r.join(".git/hooks/pre-commit");
        fs::write(&hook, "#!/bin/sh\nprintf 'hook\\n' > side\ngit add side\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(r.join("file"), "approved\n").unwrap();
        let before = fs::read(r.join(".git/index")).unwrap();
        let plan = prepare_commit(r, Some(&[pick("file", false)])).unwrap();
        let error = plan.commit(r, "Hook test").unwrap_err();
        let detail = format!("{error:#}");
        assert!(
            detail.contains(&git(r, &["rev-parse", "HEAD"])) && detail.contains("+hook"),
            "{detail}"
        );
        assert_eq!(fs::read(r.join(".git/index")).unwrap(), before);
        assert_eq!(git(r, &["rev-list", "--count", "HEAD"]), "2");
    })
}
