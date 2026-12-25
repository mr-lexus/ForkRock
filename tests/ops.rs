use forkrock::ops::{execute, preview};
use std::{env, fs, path::Path, process::Command};

fn isolated(name: &str, body: impl FnOnce(&Path)) {
    if env::var("FORKROCK_OPS_CASE").as_deref() == Ok(name) {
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
        .env("FORKROCK_OPS_CASE", name)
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
fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}
fn op(root: &Path, a: &[&str]) -> String {
    execute(root, &args(a)).unwrap_or_else(|e| panic!("{a:?}: {e:#}"))
}
fn denied(root: &Path, a: &[&str]) {
    assert!(execute(root, &args(a)).is_err(), "{a:?}");
}
fn write(root: &Path, name: &str, s: &str) {
    fs::write(root.join(name), s).unwrap();
}
fn initial(root: &Path) {
    for f in ["one", "two", "side"] {
        write(root, f, "old\n");
    }
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
}

#[test]
fn discard_all_backups_preserve_index_disk_and_neighbour() {
    isolated(
        "discard_all_backups_preserve_index_disk_and_neighbour",
        |r| {
            initial(r);
            git(r, &["worktree", "add", "--detach", "../peer", "HEAD"]);
            write(r, "../peer/one", "peer\n");
            fs::create_dir_all(r.join(".git/info")).unwrap();
            write(r, ".git/info/exclude", "ignored\n");
            write(r, "ignored", "private\n");
            write(r, "one", "staged\n");
            write(r, "new [1]", "added\n");
            git(r, &["add", "one", "new [1]"]);
            git(r, &["mv", "side", "moved"]);
            write(r, "one", "on disk\n");
            fs::remove_file(r.join("two")).unwrap();
            write(r, "extra", "untracked\n");
            let index = fs::read(r.join(".git/index")).unwrap();
            let a = forkrock::ops::prepare_discard_all(r, false).unwrap().args;
            let prompt = preview(r, &a).unwrap();
            assert!(prompt.contains("Restore HEAD  \"one\""));
            assert!(prompt.contains("Remove added  \"new [1]\""));
            assert!(!prompt.contains("extra") && !prompt.contains("ignored"));
            let report = execute(r, &a).unwrap();
            for path in ["one", "two", "side"] {
                assert_eq!(fs::read(r.join(path)).unwrap(), b"old\n");
            }
            assert!(!r.join("moved").exists() && !r.join("new [1]").exists());
            assert_eq!(git(r, &["status", "--short"]), "?? extra");
            assert_eq!(fs::read(r.join("extra")).unwrap(), b"untracked\n");
            let id = report
                .lines()
                .find_map(|s| s.strip_prefix("Recovery copy "))
                .unwrap();
            op(r, &["extract", id, "../restore"]);
            let saved = r.join("../restore");
            assert_eq!(fs::read(saved.join("0000-index")).unwrap(), index);
            let files = fs::read_dir(&saved)
                .unwrap()
                .map(|entry| fs::read(entry.unwrap().path()).unwrap())
                .collect::<Vec<_>>();
            assert!(files.iter().any(|b| b == b"staged\n"));
            assert!(files.iter().any(|b| b == b"on disk\n"));
            assert!(
                files
                    .iter()
                    .all(|b| b != b"untracked\n" && b != b"private\n")
            );

            write(r, "two", "working\n");
            let a = forkrock::ops::prepare_discard_all(r, true).unwrap().args;
            assert!(
                preview(r, &a)
                    .unwrap()
                    .contains("Remove untracked  \"extra\"")
            );
            let report = execute(r, &a).unwrap();
            assert_eq!(git(r, &["status", "--short"]), "");
            assert!(!r.join("extra").exists());
            assert_eq!(fs::read(r.join("ignored")).unwrap(), b"private\n");
            assert_eq!(fs::read(r.join("../peer/one")).unwrap(), b"peer\n");
            let id = report
                .lines()
                .find_map(|s| s.strip_prefix("Recovery copy "))
                .unwrap();
            op(r, &["extract", id, "../restore-extra"]);
            let extra = fs::read_dir(r.join("../restore-extra"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| fs::read(path).unwrap() == b"untracked\n")
                .unwrap();
            fs::copy(extra, r.join("extra")).unwrap();
            assert_eq!(fs::read(r.join("extra")).unwrap(), b"untracked\n");
        },
    );
}

#[test]
fn discard_all_stale_and_backup_errors_stop_before_writing() {
    isolated(
        "discard_all_stale_and_backup_errors_stop_before_writing",
        |r| {
            initial(r);
            write(r, "one", "v1\n");
            let a = forkrock::ops::prepare_discard_all(r, true).unwrap().args;
            write(r, "one", "v2\n");
            assert!(preview(r, &a).is_err());
            assert!(execute(r, &a).is_err());
            assert_eq!(fs::read(r.join("one")).unwrap(), b"v2\n");
            let a = forkrock::ops::prepare_discard_all(r, true).unwrap().args;
            write(r, "extra", "added after review\n");
            assert!(execute(r, &a).is_err());
            let a = forkrock::ops::prepare_discard_all(r, true).unwrap().args;
            git(r, &["add", "one"]);
            assert!(execute(r, &a).is_err());
            let a = forkrock::ops::prepare_discard_all(r, true).unwrap().args;
            let index = fs::read(r.join(".git/index")).unwrap();
            write(r, ".git/index.lock", "another process");
            assert!(execute(r, &a).is_err());
            assert_eq!(
                fs::read(r.join(".git/index.lock")).unwrap(),
                b"another process"
            );
            fs::remove_file(r.join(".git/index.lock")).unwrap();
            let store = forkrock::state_dir().unwrap().join("operations");
            fs::rename(&store, store.with_file_name("previous")).unwrap();
            fs::write(store, "cannot create backup here").unwrap();
            assert!(execute(r, &a).is_err());
            assert_eq!(fs::read(r.join(".git/index")).unwrap(), index);
            assert_eq!(fs::read(r.join("one")).unwrap(), b"v2\n");
            assert_eq!(fs::read(r.join("extra")).unwrap(), b"added after review\n");
        },
    );
}

#[test]
fn discard_all_unborn_and_untracked_collisions() {
    isolated("discard_all_unborn_and_untracked_collisions", |r| {
        write(r, "extra", "new\n");
        assert!(forkrock::ops::prepare_discard_all(r, false).is_err());
        execute(
            r,
            &forkrock::ops::prepare_discard_all(r, true).unwrap().args,
        )
        .unwrap();
        assert!(!r.join("extra").exists() && !r.join(".git/index").exists());
        write(r, "first", "file\n");
        git(r, &["add", "first"]);
        execute(
            r,
            &forkrock::ops::prepare_discard_all(r, false).unwrap().args,
        )
        .unwrap();
        assert!(!r.join("first").exists());
        assert_eq!(git(r, &["ls-files"]), "");
        initial(r);
        git(r, &["rm", "--cached", "one"]);
        write(r, "one", "untracked\n");
        assert!(forkrock::ops::prepare_discard_all(r, false).is_err());
        fs::create_dir_all(r.join(".git/info")).unwrap();
        write(r, ".git/info/exclude", "one\n");
        assert!(forkrock::ops::prepare_discard_all(r, true).is_err());
        assert_eq!(fs::read(r.join("one")).unwrap(), b"untracked\n");
        write(r, ".git/info/exclude", "");
        let plan = forkrock::ops::prepare_discard_all(r, true).unwrap();
        assert!(plan.files[0].contains("Replace untracked with HEAD"));
        execute(r, &plan.args).unwrap();
        assert_eq!(fs::read(r.join("one")).unwrap(), b"old\n");
    });
}

#[test]
fn literal_paths_first_commit_and_lock() {
    isolated("literal_paths_first_commit_and_lock", |r| {
        write(r, "[id].tsx", "selected\n");
        write(r, "i.tsx", "not selected\n");
        op(r, &["stage", "[id].tsx"]);
        assert_eq!(git(r, &["ls-files"]), "[id].tsx");
        op(r, &["unstage", "[id].tsx"]);
        assert_eq!(git(r, &["ls-files"]), "");
        op(r, &["stage", "[id].tsx"]);
        op(r, &["commit", "First\n\nbody"]);
        assert_eq!(git(r, &["show", "HEAD:[id].tsx"]), "selected");
        write(r, ".git/index.lock", "external");
        denied(r, &["stage", "i.tsx"]);
        assert_eq!(
            fs::read_to_string(r.join(".git/index.lock")).unwrap(),
            "external"
        );
        denied(r, &["stage", "../other"]);
        assert_eq!(git(r, &["ls-files"]), "[id].tsx");
    });
}

#[test]
fn hunk_and_line_staging_crlf_no_final_lf() {
    isolated("hunk_and_line_staging_crlf_no_final_lf", |r| {
        let old = "one\r\ntwo\r\nthree\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9\r\n10\r\nlast";
        write(r, ".gitattributes", "f text eol=crlf\n");
        write(r, "f", old);
        git(r, &["add", "."]);
        git(r, &["commit", "-qm", "init"]);
        git(r, &["config", "diff.mnemonicPrefix", "true"]);
        git(r, &["config", "diff.context", "0"]);
        let newer = old.replace("two", "TWO").replace("last", "LAST");
        write(r, "f", &newer);
        op(r, &["stage-hunk", "f", "1"]);
        assert_eq!(
            git(r, &["show", ":f"]),
            old.replace("last", "LAST").replace('\r', "")
        );
        op(r, &["unstage-hunk", "f", "0"]);
        op(r, &["stage-lines", "f", "0", "1", "2"]);
        assert_eq!(
            git(r, &["show", ":f"]),
            old.replace("two", "TWO").replace('\r', "")
        );
        op(r, &["unstage-lines", "f", "0", "1", "2"]);
        assert_eq!(git(r, &["show", ":f"]), old.replace('\r', ""));
        op(r, &["discard-hunk", "f", "1"]);
        assert_eq!(
            fs::read_to_string(r.join("f")).unwrap(),
            old.replace("two", "TWO")
        );
    });
}

#[test]
fn groups_keep_external_staging() {
    isolated("groups_keep_external_staging", |r| {
        initial(r);
        write(r, "side", "external\n");
        write(r, "one", "first\n");
        write(r, "two", "second\n");
        git(r, &["add", "one", "side"]);
        let json = r#"[{"message":"X","changes":[{"path":"one","staged":true}]},{"message":"Y","changes":[{"path":"two","staged":false}]}]"#;
        let cmd = args(&["groups", json]);
        let before = fs::read(r.join(".git/index")).unwrap();
        assert!(preview(r, &cmd).unwrap().contains("side"));
        assert_eq!(fs::read(r.join(".git/index")).unwrap(), before);
        execute(r, &cmd).unwrap();
        assert_eq!(git(r, &["show", "HEAD:two"]), "second");
        assert_eq!(git(r, &["show", "HEAD^:one"]), "first");
        assert_eq!(git(r, &["show", "HEAD:side"]), "old");
        assert_eq!(git(r, &["show", ":side"]), "external");
        assert_eq!(git(r, &["diff", "--cached", "--name-only"]), "side");
        assert_eq!(git(r, &["diff", "--name-only"]), "");
    });
}

#[test]
fn hook_change_stops_group_series() {
    isolated("hook_change_stops_group_series", |r| {
        initial(r);
        write(r, "one", "first\n");
        write(r, "two", "second\n");
        fs::create_dir_all(r.join(".git/hooks")).unwrap();
        write(
            r,
            ".git/hooks/pre-commit",
            "#!/bin/sh\nprintf 'hook\\n' > side\ngit add side\n",
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                r.join(".git/hooks/pre-commit"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        let json = r#"[{"message":"X","changes":[{"path":"one","staged":false}]},{"message":"Y","changes":[{"path":"two","staged":false}]}]"#;
        denied(r, &["groups", json]);
        assert_eq!(git(r, &["log", "-1", "--format=%s"]), "X");
        assert_eq!(git(r, &["show", "HEAD:side"]), "hook");
        assert_eq!(git(r, &["show", ":side"]), "old");
        assert_eq!(git(r, &["show", "HEAD:two"]), "old");
        let list = op(r, &["recovery"]);
        assert!(list.contains("stopped"));
        let id = list.split_whitespace().next().unwrap();
        op(r, &["extract", id, "../evidence"]);
        assert!(r.join("../evidence/journal.txt").is_file());
    });
}

#[test]
fn worktrees_transfer_and_ignored_guard() {
    isolated("worktrees_transfer_and_ignored_guard", |r| {
        let content = (0..60).map(|i| format!("line {i}\n")).collect::<String>();
        write(r, "f", &content);
        write(r, ".gitignore", ".env\n");
        git(r, &["add", "."]);
        git(r, &["commit", "-qm", "init"]);
        let b = r.parent().unwrap().join("repo B");
        let dest = b.to_str().unwrap();
        op(r, &["wt-add", dest, "HEAD", "other"]);
        let a = content.replace("line 11\n", "A\n");
        let ab = a.replace("line 21\n", "B\n");
        let c = content.replace("line 31\n", "C\n");
        let cd = c.replace("line 41\n", "D\n");
        write(r, "f", &a);
        git(r, &["add", "f"]);
        write(r, "f", &ab);
        write(&b, "f", &c);
        git(&b, &["add", "f"]);
        write(&b, "f", &cd);
        op(r, &["copy", dest, "f", "unstaged", "0"]);
        assert_eq!(fs::read_to_string(r.join("f")).unwrap(), ab);
        assert_eq!(
            fs::read_to_string(b.join("f")).unwrap(),
            cd.replace("line 21\n", "B\n")
        );
        assert_eq!(git(&b, &["show", ":f"]), c.trim_end());
        op(r, &["move", dest, "f", "staged", "0", "keep"]);
        assert_eq!(
            fs::read_to_string(r.join("f")).unwrap(),
            content.replace("line 21\n", "B\n")
        );
        assert_eq!(git(r, &["show", ":f"]), content.trim_end());
        assert_eq!(
            git(&b, &["show", ":f"]),
            c.replace("line 11\n", "A\n").trim_end()
        );
        git(&b, &["reset", "--hard", "HEAD"]);
        write(&b, ".env", "test-only");
        denied(r, &["wt-remove", dest]);
        assert_eq!(fs::read_to_string(b.join(".env")).unwrap(), "test-only");
        fs::remove_file(b.join(".env")).unwrap();
        op(r, &["wt-remove", dest]);
        assert!(!b.exists());
    });
}

#[test]
fn resolve_blocks_and_detect_stale_context() {
    use forkrock::{
        ops::conflict::{Choice, Conflict, Take},
        repository::Repo,
    };
    isolated("resolve_blocks_and_detect_stale_context", |r| {
        let p = "two words.txt";
        git(r, &["config", "merge.conflictStyle", "diff3"]);
        let commit = |line: &str| {
            write(
                r,
                p,
                &format!("first {line}\n1\n2\n3\n4\n5\n6\n7\n8\nsecond {line}\nend"),
            );
            git(r, &["add", "--", p]);
            git(r, &["commit", "-qm", line]);
        };
        commit("base");
        git(r, &["checkout", "-qb", "side"]);
        commit("right");
        git(r, &["checkout", "-q", "main"]);
        commit("left");
        denied(r, &["merge", "side"]);
        let repo = Repo::discover(r).unwrap();
        let mut file = Conflict::open(&repo, p).unwrap();
        assert_eq!(file.blocks().len(), 2);
        assert!(file.select(Choice::Manual).is_err());
        file.choose(0, Some(Take::Both)).unwrap();
        assert!(!file.ready());
        assert!(file.apply().is_err());
        file.choose(1, Some(Take::Right)).unwrap();
        let merged = "first left\nfirst right\n1\n2\n3\n4\n5\n6\n7\n8\nsecond right\nend";
        assert_eq!(file.preview(), merged);
        let old = fs::read(r.join(p)).unwrap();
        fs::write(r.join(".git/index.lock"), "peer").unwrap();
        assert!(file.apply().is_err());
        assert_eq!(fs::read(r.join(p)).unwrap(), old);
        fs::remove_file(r.join(".git/index.lock")).unwrap();
        write(r, p, "external edit");
        assert!(file.apply().is_err());
        assert_eq!(fs::read_to_string(r.join(p)).unwrap(), "external edit");
        fs::write(r.join(p), old).unwrap();
        write(r, "added", "protect");
        git(r, &["add", "added"]);
        assert!(file.apply().is_err());
        let mut file = Conflict::open(&repo, p).unwrap();
        file.choose(0, Some(Take::Both)).unwrap();
        file.choose(1, Some(Take::Right)).unwrap();
        let report = file.apply().unwrap();
        assert!(report.contains("recovery"));
        assert_eq!(git(r, &["ls-files", "-u"]), "");
        assert_eq!(git(r, &["show", ":added"]), "protect");
        assert_eq!(fs::read_to_string(r.join(p)).unwrap(), merged);
        assert_eq!(git(r, &["show", &format!(":{p}")]), merged);
        assert!(file.apply().is_err());
    });
}

#[test]
fn resolve_binary_and_modify_delete_without_touching_other_paths() {
    use forkrock::{
        ops::conflict::{Choice, Conflict},
        repository::Repo,
    };
    isolated(
        "resolve_binary_and_modify_delete_without_touching_other_paths",
        |r| {
            initial(r);
            git(r, &["checkout", "-qb", "side"]);
            git(r, &["rm", "one"]);
            write(r, "two", "\0bbb");
            git(r, &["commit", "-qam", "side"]);
            git(r, &["checkout", "-q", "main"]);
            write(r, "one", "keep\n");
            write(r, "two", "\0aaa");
            git(r, &["commit", "-qam", "ours"]);
            denied(r, &["merge", "side"]);
            let repo = Repo::discover(r).unwrap();
            let mut a = Conflict::open(&repo, "one").unwrap();
            assert!(a.select(Choice::Right).is_err());
            a.select(Choice::Delete).unwrap();
            a.apply().unwrap();
            assert!(!r.join("one").exists());
            let mut b = Conflict::open(&repo, "two").unwrap();
            assert!(b.blocks().is_empty());
            b.select(Choice::Right).unwrap();
            assert!(b.preview().contains("binary"));
            write(r, "two", "\0ccc");
            assert!(b.apply().is_err());
            assert_eq!(fs::read(r.join("two")).unwrap(), b"\0ccc");
            let mut b = Conflict::open(&repo, "two").unwrap();
            b.select(Choice::Right).unwrap();
            b.apply().unwrap();
            assert_eq!(fs::read(r.join("two")).unwrap(), b"\0bbb");
            assert_eq!(git(r, &["ls-files", "-u"]), "");
        },
    );
}

#[test]
fn resolve_rename_conflicts_path_by_path() {
    use forkrock::{
        ops::conflict::{Choice, Conflict},
        repository::Repo,
    };
    isolated("resolve_rename_conflicts_path_by_path", |r| {
        write(r, "old", "content\n");
        git(r, &["add", "old"]);
        git(r, &["commit", "-qm", "init"]);
        git(r, &["checkout", "-qb", "side"]);
        git(r, &["mv", "old", "renamed by side"]);
        git(r, &["commit", "-qm", "side"]);
        git(r, &["checkout", "-q", "main"]);
        git(r, &["mv", "old", "renamed by main"]);
        git(r, &["commit", "-qm", "ours"]);
        denied(r, &["merge", "side"]);
        let repo = Repo::discover(r).unwrap();
        for p in ["old", "renamed by main"] {
            let mut item = Conflict::open(&repo, p).unwrap();
            item.select(Choice::Delete).unwrap();
            item.apply().unwrap();
        }
        write(r, "renamed by side", "editor result\n");
        let mut item = Conflict::open(&repo, "renamed by side").unwrap();
        item.select(Choice::Manual).unwrap();
        item.apply().unwrap();
        assert_eq!(git(r, &["ls-files", "-u"]), "");
        assert_eq!(git(r, &["ls-files"]), "renamed by side");
        assert_eq!(git(r, &["show", ":renamed by side"]), "editor result");
    });
}

#[test]
fn refs_conflicts_and_stash() {
    isolated("refs_conflicts_and_stash", |r| {
        initial(r);
        op(r, &["branch", "topic"]);
        op(r, &["tag", "topic"]);
        op(r, &["switch", "topic"]);
        write(r, "one", "topic\n");
        git(r, &["commit", "-qam", "topic"]);
        op(r, &["switch", "main"]);
        write(r, "one", "main\n");
        git(r, &["commit", "-qam", "main"]);
        denied(r, &["merge", "refs/heads/topic"]);
        assert!(op(r, &["conflict", "one"]).contains("theirs"));
        op(r, &["resolve", "one", "theirs"]);
        assert_eq!(git(r, &["show", ":one"]), "topic");
        let merging = git(r, &["rev-parse", "MERGE_HEAD"]);
        denied(r, &["stash-push", "untracked"]);
        assert_eq!(git(r, &["rev-parse", "MERGE_HEAD"]), merging);
        assert_eq!(git(r, &["show", ":one"]), "topic");
        assert_eq!(git(r, &["stash", "list"]), "");
        denied(
            r,
            &[
                "groups",
                r#"[{"message":"bad","changes":[{"path":"one","staged":true}]}]"#,
            ],
        );
        op(r, &["commit", "Merge topic"]);
        write(r, "side", "dirty\n");
        op(r, &["stash-push"]);
        let oid = git(r, &["rev-parse", "refs/stash"]);
        op(r, &["stash-pop", &oid]);
        assert_eq!(fs::read_to_string(r.join("side")).unwrap(), "dirty\n");
        assert_eq!(git(r, &["stash", "list"]), "");
    });
}

#[test]
fn background_fetch_only_refreshes_reviewed_tracking_refs() {
    isolated(
        "background_fetch_only_refreshes_reviewed_tracking_refs",
        |r| {
            use forkrock::ops::FetchSource;
            use std::sync::atomic::AtomicBool;
            initial(r);
            let server = r.parent().unwrap().join("server with spaces.git");
            let remote = server.to_str().unwrap();
            git(r, &["init", "--bare", "--template=", "-b", "main", remote]);
            git(r, &["remote", "add", "origin", remote]);
            git(r, &["push", "-u", "origin", "main"]);
            let oid = git(r, &["rev-parse", "HEAD"]);
            git(r, &["config", "fetch.prune", "true"]);
            git(r, &["update-ref", "refs/remotes/origin/old", &oid]);
            git(&server, &["branch", "feature/name"]);
            git(&server, &["tag", "remote-only"]);
            write(r, ".git/FETCH_HEAD", "retain me\n");
            write(r, "one", "staged\n");
            git(r, &["add", "one"]);
            write(r, "one", "working copy\n");
            let index = fs::read(r.join(".git/index")).unwrap();
            let source = FetchSource::read(r, "origin").unwrap();
            assert!(source.refresh(r, &AtomicBool::new(true)).is_err());
            assert_eq!(
                git(r, &["branch", "-r", "--list", "origin/feature/name"]),
                ""
            );
            for _ in 0..2 {
                let missing = source.refresh(r, &AtomicBool::new(false)).unwrap();
                assert_eq!(missing.into_iter().collect::<Vec<_>>(), ["origin/old"]);
            }
            assert_eq!(git(r, &["rev-parse", "origin/feature/name"]), oid);
            assert_eq!(git(r, &["rev-parse", "origin/old"]), oid);
            assert_eq!(git(r, &["rev-parse", "HEAD"]), oid);
            assert_eq!(git(r, &["tag"]), "");
            assert_eq!(fs::read(r.join(".git/index")).unwrap(), index);
            assert_eq!(fs::read(r.join(".git/FETCH_HEAD")).unwrap(), b"retain me\n");
            assert_eq!(fs::read(r.join("one")).unwrap(), b"working copy\n");
            git(r, &["remote", "set-url", "origin", "other"]);
            let err = source.refresh(r, &AtomicBool::new(false)).unwrap_err();
            assert!(err.to_string().contains("destination changed"));
        },
    )
}

#[test]
fn explicit_push_lease_and_fetch() {
    isolated("explicit_push_lease_and_fetch", |r| {
        initial(r);
        let remote = r.parent().unwrap().join("server.git");
        let url = remote.to_str().unwrap();
        git(r, &["init", "--bare", "--template=", url]);
        op(r, &["remote-add", "origin", url]);
        git(r, &["config", "push.followTags", "true"]);
        git(r, &["tag", "-a", "private", "-m", "local"]);
        op(r, &["push", "origin", "refs/heads/main"]);
        let old = git(r, &["rev-parse", "HEAD"]);
        write(r, "one", "new\n");
        git(r, &["commit", "-qam", "advance"]);
        op(r, &["push", "origin", "refs/heads/main"]);
        let advanced = git(r, &["rev-parse", "HEAD"]);
        git(r, &["reset", "--hard", &old]);
        op(r, &["fetch", "origin"]);
        denied(r, &["push", "origin", "refs/heads/main", &old]);
        assert_eq!(git(&remote, &["rev-parse", "refs/heads/main"]), advanced);
        assert_eq!(git(&remote, &["tag"]), "");
    });
}

#[test]
fn retry_only_uncommitted_groups() {
    isolated("retry_only_uncommitted_groups", |r| {
        initial(r);
        write(r, "one", "first\n");
        write(r, "two", "second\n");
        write(r, "side", "external\n");
        git(r, &["add", "side"]);
        fs::create_dir_all(r.join(".git/hooks")).unwrap();
        write(
            r,
            ".git/hooks/commit-msg",
            "#!/bin/sh\nif grep -q '^Y' \"$1\"; then exit 1; fi\n",
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                r.join(".git/hooks/commit-msg"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        let json = r#"[{"message":"X","changes":[{"path":"one","staged":false}]},{"message":"Y","changes":[{"path":"two","staged":false}]}]"#;
        denied(r, &["groups", json]);
        assert_eq!(git(r, &["log", "-1", "--format=%s"]), "X");
        let list = op(r, &["recovery"]);
        let id = list.split_whitespace().next().unwrap();
        fs::remove_file(r.join(".git/hooks/commit-msg")).unwrap();
        op(r, &["groups-retry", id]);
        assert_eq!(git(r, &["log", "--format=%s"]), "Y\nX\ninit");
        assert_eq!(git(r, &["diff", "--cached", "--name-only"]), "side");
        denied(r, &["groups-retry", id]);
    });
}

#[test]
fn reset_preserves_ignored_and_undo_root() {
    isolated("reset_preserves_ignored_and_undo_root", |r| {
        initial(r);
        let root = git(r, &["rev-parse", "HEAD"]);
        write(r, ".env", "tracked\n");
        git(r, &["add", ".env"]);
        git(r, &["commit", "-qm", "tracked"]);
        let target = git(r, &["rev-parse", "HEAD"]);
        git(r, &["reset", "--hard", &root]);
        write(r, ".env", "local\n");
        op(r, &["ignore", ".env"]);
        assert!(op(r, &["why", ".env"]).contains(".gitignore"));
        denied(r, &["reset", "hard", &target]);
        assert_eq!(fs::read_to_string(r.join(".env")).unwrap(), "local\n");
        op(r, &["undo", "soft"]);
        assert_eq!(git(r, &["symbolic-ref", "HEAD"]), "refs/heads/main");
        assert_eq!(git(r, &["branch", "--list"]), "");
        assert!(git(r, &["ls-files"]).contains("side"));
    });
}

#[test]
fn abort_keeps_external_staging_in_snapshot() {
    isolated("abort_keeps_external_staging_in_snapshot", |r| {
        initial(r);
        git(r, &["checkout", "-b", "topic"]);
        write(r, "one", "topic\n");
        git(r, &["commit", "-qam", "topic"]);
        git(r, &["checkout", "main"]);
        write(r, "one", "main\n");
        git(r, &["commit", "-qam", "main"]);
        denied(r, &["rebase", "topic"]);
        write(r, "added", "precious\n");
        git(r, &["add", "added"]);
        let id = git(r, &["rev-parse", ":added"]);
        let report = op(r, &["abort", "rebase"]);
        let recovery = report.split_whitespace().last().unwrap();
        op(r, &["extract", recovery, "../saved"]);
        let blob = fs::read_dir(r.join("../saved"))
            .unwrap()
            .map(|f| f.unwrap().path())
            .find(|p| p.to_string_lossy().ends_with(&id))
            .unwrap();
        assert_eq!(fs::read_to_string(blob).unwrap(), "precious\n");
        assert_eq!(git(r, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    });
}
