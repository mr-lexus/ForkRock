use forkrock::history::{Entry, execute, log, parse};
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use tempfile::{TempDir, tempdir};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = forkrock::git::git(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join("no-user-config"))
        .env("GIT_AUTHOR_DATE", "2025-03-05T05:30:00+0530")
        .env("GIT_COMMITTER_DATE", "2025-03-06T00:00:00Z")
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn setup() -> TempDir {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init", "-b", "main"]);
    for (name, value) in [
        ("user.email", "user@example.test"),
        ("user.name", "Alex"),
        ("core.autocrlf", "false"),
        ("commit.gpgSign", "false"),
        ("core.hooksPath", ".git/no-hooks"),
    ] {
        git(dir, &["config", name, value]);
    }
    temp
}

fn commit(dir: &Path, message: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", message]);
    git(dir, &["rev-parse", "HEAD"])
}

fn search(dir: &Path, q: &str) -> Vec<Entry> {
    log(dir, q, true, 100, &AtomicBool::new(false)).unwrap_or_else(|e| panic!("{q}: {e:#}"))
}

fn run(dir: &Path, args: &[&str]) -> String {
    execute(
        dir,
        &args.iter().copied().map(String::from).collect::<Vec<_>>(),
        &AtomicBool::new(false),
    )
    .unwrap_or_else(|e| panic!("{args:?}: {e:#}"))
}

#[test]
fn branch_comparison_distinguishes_base_and_publication() {
    use forkrock::history::{compare_branches, tip_log};
    let temp = setup();
    let dir = temp.path();
    let cancel = AtomicBool::new(false);
    fs::write(dir.join("a"), "base").unwrap();
    let base = commit(dir, "base");
    git(dir, &["switch", "-c", "develop"]);
    for i in 1..=3 {
        fs::write(dir.join("a"), format!("remote {i}")).unwrap();
        commit(dir, &format!("incoming {i}"));
    }
    git(dir, &["switch", "main"]);
    fs::write(dir.join("a"), "first").unwrap();
    let first = commit(dir, "published");
    git(dir, &["remote", "add", "origin", "."]);
    git(dir, &["update-ref", "refs/remotes/origin/shared", &first]);
    git(dir, &["branch", "--set-upstream-to=origin/shared"]);
    fs::write(dir.join("a"), "second").unwrap();
    let last = commit(dir, "not pushed");
    let c = compare_branches(dir, "refs/heads/develop", &cancel).unwrap();
    assert_eq!((c.left, c.right, c.published), (2, 3, Some(1)));
    assert_eq!(c.bases, [base]);
    let list = tip_log(dir, &c.head, Some(&c.other), 1, true, &cancel).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].oid, last);
    assert_eq!(
        tip_log(dir, &c.other, Some(&c.head), 1000, false, &cancel)
            .unwrap()
            .len(),
        3
    );
    let before = fs::read(dir.join(".git/index")).unwrap();
    assert!(
        c.forecast(dir, &cancel)
            .unwrap()
            .contains("Conflicts predicted")
    );
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), before);
    assert_eq!(fs::read(dir.join("a")).unwrap(), b"second");
    assert_eq!(git(dir, &["rev-parse", "HEAD"]), last);
    git(dir, &["update-ref", "-d", "refs/remotes/origin/shared"]);
    assert_eq!(
        compare_branches(dir, "refs/heads/develop", &cancel)
            .unwrap()
            .published,
        None
    );
    git(dir, &["branch", "-f", "develop", "main"]);
    assert!(c.validate(dir, &cancel).is_err());
    let equal = compare_branches(dir, "refs/heads/develop", &cancel).unwrap();
    assert_eq!((equal.left, equal.right), (0, 0));
    assert!(compare_branches(dir, "refs/heads/main", &cancel).is_err());
}

#[test]
fn branch_comparison_handles_unrelated_and_shallow_histories() {
    let temp = setup();
    let dir = temp.path();
    let cancel = AtomicBool::new(false);
    fs::write(dir.join("a"), "one").unwrap();
    let root = commit(dir, "root");
    git(dir, &["switch", "--orphan", "isolated"]);
    fs::write(dir.join("b"), "two").unwrap();
    let second = commit(dir, "other root");
    let c = forkrock::history::compare_branches(dir, "refs/heads/main", &cancel).unwrap();
    assert!(c.bases.is_empty());
    assert_eq!((c.left, c.right, c.published), (1, 1, None));
    assert!(c.forecast(dir, &cancel).is_err());
    fs::write(dir.join(".git/shallow"), format!("{root}\n{second}\n")).unwrap();
    let c = forkrock::history::compare_branches(dir, "refs/heads/main", &cancel).unwrap();
    assert!(c.shallow && c.summary.contains("available history only"));
}

#[test]
fn syntax_and_cancellation() {
    for q in [
        "title:",
        "missing:xyz",
        "is:no",
        "since:2021-02-29",
        "diff:/[/",
        "title:\"foo",
        "(abc",
        "foo OR",
        "order:oldest order:newest",
        "foo:bar OR ()",
        "OR foo",
    ] {
        assert!(parse(q).is_err(), "unexpected parse: {q}");
    }
    assert!(
        parse(r#"((title:"a \"b\"" OR diff:/a\/b\\\s/) -author:bot) path:src/**/*.rs"#).is_ok()
    );
    let temp = setup();
    assert!(search(temp.path(), "").is_empty());
    assert!(log(temp.path(), "", false, 10, &AtomicBool::new(true)).is_err());
    assert!(
        execute(
            temp.path(),
            &["file".into(), "../outside".into()],
            &AtomicBool::new(false)
        )
        .is_err()
    );
}

#[test]
fn metadata_scopes_dates_and_graph() {
    let t = setup();
    let dir = t.path();
    fs::write(dir.join("a"), "A\n").unwrap();
    let a = commit(
        dir,
        "Fix\nplanner\n\nPP-418\n\nCo-authored-by: Pat <pat@example.test>",
    );
    git(dir, &["tag", "-a", "v1", "-m", "Test"]);
    git(dir, &["branch", "first"]);
    fs::write(dir.join("a"), "B\n").unwrap();
    let b = commit(dir, "PP-418\n\nfix");
    let r = log(
        dir,
        "description:\"PP-418\"",
        true,
        1,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(r[0].oid, a);
    assert!(r[0].graph.contains('⋮'));
    for q in [
        "title:\"fix planner\"",
        "trailer:Pat",
        "tag:v1",
        "branch:first",
        "author:me committer:Alex -body:fix",
        "rev:v1 text:A",
        "(title:fix OR title:xxx) -is:merge",
        "path:a title:fix",
    ] {
        let r = search(dir, q);
        assert_eq!(r.len(), 1, "{q}");
        assert_eq!(r[0].oid, a);
    }
    for q in ["range:v1..main", "body:fix", "title:PP-418"] {
        assert_eq!(search(dir, q)[0].oid, b);
    }
    assert_eq!(
        search(dir, "author-until:2025-03-06 since:2025-03-06").len(),
        2
    );
    assert!(search(dir, "until:2025-03-06").is_empty());
    assert!(search(dir, "until:2025-03-06T05:30:00+05:30").is_empty());
    assert!(search(dir, "case:sensitive title:fix").is_empty());
    assert_eq!(search(dir, &format!("sha:{}", &a[..10]))[0].oid, a);
    assert!(run(dir, &["contains", &a]).contains("refs/tags/v1"));
    assert!(run(dir, &["compare", "v1", "HEAD"]).contains("+B"));
    assert!(run(dir, &["show", &a]).contains("PP-418"));
    assert!(run(dir, &["origin", "main", "first"]).contains("reflog"));
    assert!(run(dir, &["series", "v1..main", "v1..main"]).contains("PP-418"));
}

#[test]
fn patch_matches_same_file_and_side() {
    let t = setup();
    let dir = t.path();
    fs::create_dir(dir.join("src")).unwrap();
    let target = dir.join("src/[id].tsx");
    fs::write(&target, "limit = 10\n").unwrap();
    commit(dir, "init");
    fs::write(dir.join("src/style.css"), "letterSpacing\n").unwrap();
    fs::write(&target, "limit = 20\n").unwrap();
    commit(dir, "change value");
    assert!(search(dir, r#"path:src/**/*.tsx diff:"letterSpacing""#).is_empty());
    assert_eq!(search(dir, r"diff:/limit\s*=\s*[0-9]+/").len(), 2);
    assert_eq!(search(dir, "count:limit").len(), 1);
    fs::write(&target, "limit = 20\nletterSpacing\n").unwrap();
    let changed = commit(dir, "fix style");
    fs::remove_file(&target).unwrap();
    let del = commit(dir, "delete style");
    let r = search(dir, r#"path:src/**/*.tsx removed:"letterSpacing""#);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].oid, del);
    assert_eq!(r[0].source.as_ref(), Some(&changed));
    assert_eq!(r[0].line, Some(2));
    assert_eq!(search(dir, "literal:src/[id].tsx status:D")[0].oid, del);
    assert_eq!(
        search(dir, "path:src/**/*.tsx added:letterSpacing")[0].oid,
        changed
    );
    assert_eq!(search(dir, "path:src/**/*.tsx diff:letterSpacing").len(), 2);
    assert!(search(dir, "diff:src/style.css").is_empty());
    assert_eq!(search(dir, "-path:src/style.css").len(), 3);
    assert_eq!(search(dir, "branch:main -path:src/style.css").len(), 3);
}

#[test]
fn worktree_layers_are_separate() {
    let t = setup();
    let dir = t.path();
    fs::write(dir.join("a"), "old\n").unwrap();
    commit(dir, "base");
    let sibling = tempdir().unwrap();
    let b = sibling.path().join("detached");
    git(
        dir,
        &["worktree", "add", "--detach", b.to_str().unwrap(), "HEAD"],
    );
    fs::write(dir.join("a"), "createPlan()\n").unwrap();
    git(dir, &["add", "a"]);
    fs::write(b.join("a"), "createPlan()\n").unwrap();
    fs::write(b.join("extra"), "unsaved\n").unwrap();
    let r = search(dir, "wt:* state:unstaged diff:\"createPlan\"");
    assert_eq!(r.len(), 1);
    assert!(r[0].worktree.as_ref().unwrap().ends_with("detached"));
    assert_eq!(r[0].source.as_deref(), Some(":disk"));
    assert_eq!(search(dir, "wt:* state:staged added:createPlan").len(), 1);
    assert_eq!(search(dir, "wt:* state:untracked added:unsaved").len(), 1);
    assert!(run(dir, &["blame", "a", ":index"]).contains("Индекс"));
    assert!(run(dir, &["blame", "a", ":disk"]).contains("Диск"));
    assert!(run(dir, &["compare", "HEAD", ":disk", "a", "a"]).contains("createPlan"));
    assert_eq!(run(dir, &["file", "a", ":index"]), "createPlan()\n");
}

#[test]
fn historical_path_blame_and_history_preserve_worktree() {
    let t = setup();
    let dir = t.path();
    fs::write(dir.join("old.txt"), "hello\nworld\n").unwrap();
    let a = commit(dir, "start");
    fs::rename(dir.join("old.txt"), dir.join("mid.txt")).unwrap();
    commit(dir, "rename one");
    fs::rename(dir.join("mid.txt"), dir.join("b 2.txt")).unwrap();
    commit(dir, "rename two");
    fs::write(dir.join("b 2.txt"), "hello\nedited\n").unwrap();
    commit(dir, "second line");
    let index = fs::read(dir.join(".git/index")).unwrap();
    let versions = run(dir, &["versions", "b 2.txt", "HEAD", "--patch"]);
    assert!(
        versions.contains("old.txt") && versions.contains("mid.txt"),
        "{versions}"
    );
    assert!(run(dir, &["blame", "b 2.txt", "HEAD"]).contains("old.txt:1"));
    let lines = run(dir, &["lines", "b 2.txt", "1", "1", "HEAD"]);
    assert!(!lines.contains("second line"));
    assert!(run(dir, &["compare", &a, "HEAD", "old.txt", "b 2.txt"]).contains("+edited"));
    assert_eq!(run(dir, &["file", "old.txt", &a]), "hello\nworld\n");
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(dir.join("b 2.txt")).unwrap(), b"hello\nedited\n");
}

#[test]
fn merge_keeps_parents_and_first_parent_blame() {
    let t = setup();
    let dir = t.path();
    fs::write(dir.join("a"), "a\n").unwrap();
    commit(dir, "base");
    git(dir, &["switch", "-c", "feature"]);
    fs::write(dir.join("a"), "integrated\n").unwrap();
    let side = commit(dir, "feature");
    git(dir, &["switch", "main"]);
    fs::write(dir.join("b"), "b\n").unwrap();
    let main = commit(dir, "main");
    git(dir, &["merge", "--no-edit", "feature"]);
    let merge = git(dir, &["rev-parse", "HEAD"]);
    let list = search(dir, "is:merge");
    assert_eq!(list.len(), 1);
    assert!(
        list[0]
            .detail
            .contains(&format!("{}, {}", &main[..10], &side[..10]))
    );
    assert!(run(dir, &["blame", "a", "HEAD"]).contains(&side[..10]));
    assert!(run(dir, &["blame", "a", "HEAD", "--first-parent"]).contains(&merge[..10]));
    assert!(run(dir, &["versions", "a"]).contains("feature"));
    assert!(run(dir, &["compare-base", "feature", "main"]).contains("b"));
    assert!(run(dir, &["equivalent", &side, "main"]).contains("OID"));
}

#[test]
fn octopus_patch_search_checks_all_parents_in_order() {
    let t = setup();
    let dir = t.path();
    fs::write(dir.join("marker"), "origin\n").unwrap();
    let base = commit(dir, "base");
    let same_tree = git(dir, &["rev-parse", "HEAD^{tree}"]);
    let sibling = git(
        dir,
        &["commit-tree", &same_tree, "-p", &base, "-m", "unchanged"],
    );
    fs::write(dir.join("marker"), "from-third-parent\n").unwrap();
    let third = commit(dir, "third");
    let merge = git(
        dir,
        &[
            "commit-tree",
            &same_tree,
            "-p",
            &base,
            "-p",
            &sibling,
            "-p",
            &third,
            "-m",
            "three parents",
        ],
    );
    let found = search(
        dir,
        &format!("rev:{merge} is:merge removed:from-third-parent"),
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].oid, merge);
    assert_eq!(found[0].source.as_deref(), Some(third.as_str()));
    assert!(
        search(
            dir,
            &format!("rev:{merge} is:merge added:from-third-parent")
        )
        .is_empty()
    );
}
