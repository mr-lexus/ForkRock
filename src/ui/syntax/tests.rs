use super::*;
use forkrock::repository::output;

fn colors(source: Source, text: &str) -> Colors {
    Input::text(Path::new("."), &source, text, false)
        .unwrap()
        .highlight(Theme::default(), &AtomicBool::new(false))
}

#[test]
fn languages_and_source_offsets() {
    for name in [
        "menu.rs",
        "site/index.html",
        "app.jsx",
        "ui.tsx",
        "deploy.ps1",
        "Cargo.toml",
        "Dockerfile",
        "demo.py",
    ] {
        assert!(language(name).is_some(), "{name}");
    }
    let code = "pub fn title() -> &'static str { \"Menu\" }";
    let regular = colors(Source::File("ui.rs".into(), 0), code);
    assert!(regular.runs(0, false).len() >= 5);
    let prefix = "abcd Автор src/ui.rs:42 │ ";
    let blame = colors(Source::Blame("ui.rs".into()), &format!("{prefix}{code}"));
    assert_eq!(blame.runs(0, false)[0].0.start, prefix.len());
    assert_eq!(blame.runs(0, false)[0].1, regular.runs(0, false)[0].1);
    let raw = colors(Source::File("example.unknown_ext".into(), 0), code);
    assert!(raw.is_empty());
}

#[test]
fn each_side_and_file_has_independent_state() {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n-/*\n+//\n fn name() {}\ndiff --git a/i.html b/i.html\n--- a/i.html\n+++ b/i.html\n@@ -0,0 +1 @@\n+<meta name=\"theme-color\">";
    let result = colors(Source::Patch, patch);
    assert_eq!(
        result.runs(6, false),
        colors(Source::File("a.rs".into(), 0), "fn name() {}").runs(0, false)
    );
    assert_ne!(result.runs(6, true), result.runs(6, false));
    assert_eq!(
        result.runs(11, false),
        colors(
            Source::File("i.html".into(), 0),
            "<meta name=\"theme-color\">"
        )
        .runs(0, false)
    );
    assert!(result.runs(9, false).is_empty());
    let bytes = Input::text(Path::new("."), &Source::Patch, patch, true)
        .unwrap()
        .highlight(Theme::default(), &AtomicBool::new(false));
    assert_eq!(
        bytes.runs(patch.find("+<meta").unwrap(), false),
        result.runs(11, false)
    );
}

#[test]
fn git_context_recovers_a_multiline_comment_outside_the_patch() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let root = repo.path();
    output(root, &["init", "--template=", "-b", "local"])?;
    let path = root.join("file.rs");
    let before = format!("/*\n{}let n = 1;\n*/\n", "text\n".repeat(12));
    std::fs::write(&path, &before)?;
    output(root, &["add", "file.rs"])?;
    std::fs::write(&path, before.replace("1;", "2;"))?;
    let diff = String::from_utf8(output(
        root,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--full-index",
        ],
    )?)?;
    assert!(!diff.contains("/*"));
    let input = Input::text(root, &Source::Patch, &diff, false).unwrap();
    let result = input.highlight(Theme::default(), &AtomicBool::new(false));
    let normal = colors(Source::File("file.rs".into(), 0), &before);
    for marker in ["-let", "+let"] {
        let index = diff
            .lines()
            .position(|line| line.starts_with(marker))
            .unwrap();
        assert_eq!(result.runs(index, false), normal.runs(13, false));
    }
    Ok(())
}

#[test]
fn long_lines_and_cancelled_jobs_do_not_block_later_code() {
    let text = format!("{}\nfn main() {{}}", "x".repeat(MAX_LINE + 1));
    let input = Input::text(
        Path::new("."),
        &Source::File("x.rs".into(), 0),
        &text,
        false,
    )
    .unwrap();
    assert!(
        input
            .highlight(Theme::default(), &AtomicBool::new(true))
            .is_empty()
    );
    let result = input.highlight(Theme::default(), &AtomicBool::new(false));
    assert!(result.runs(0, false).is_empty());
    assert!(result.runs(1, false).len() > 1);
}

#[test]
fn file_headers_and_conflict_panes_do_not_leak_into_code() {
    let code = "pub fn title() {}";
    let expected = colors(Source::File("ui.rs".into(), 0), code);
    let untracked = colors(
        Source::File("ui.rs".into(), 1),
        &format!("Untracked\n{code}"),
    );
    assert!(untracked.runs(0, false).is_empty());
    assert_eq!(untracked.runs(1, false), expected.runs(0, false));
    let columns = [
        ("Current".into(), vec!["/*".into()]),
        ("Incoming".into(), vec![code.into()]),
    ];
    let result = Input::conflict(Path::new("."), "ui.rs", &columns)
        .unwrap()
        .highlight(Theme::default(), &AtomicBool::new(false));
    assert_eq!(result.runs(1, false), expected.runs(0, false));
}

#[test]
fn cache_is_bound_to_the_preview_and_theme() {
    let mut cache = Cache::default();
    let file = Source::File("file.rs".into(), 0);
    let code = "fn main() {}";
    cache.prepare(Theme::default(), || {
        Input::text(Path::new("."), &file, code, false)
    });
    cache.prepare(Theme::default(), || {
        panic!("a redraw must reuse the pending job")
    });
    let mut next = cache.clone();
    next.prepare(Theme::ForkRockLight, || {
        Input::text(Path::new("."), &file, code, false)
    });
    drop(cache);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !next.poll() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let dark = colors(file, code);
    assert!(!next.colors.is_empty());
    assert_ne!(next.colors.runs(0, false), dark.runs(0, false));
    next.prepare(Theme::ForkRockLight, || {
        panic!("scrolling must reuse the finished job")
    });
    next.prepare(Theme::default(), || None);
    assert!(next.colors.is_empty());
}

#[test]
fn rapid_switches_between_dark_themes_only_publish_the_last_result() {
    let source = Source::File("preview.rs".into(), 0);
    let code = "pub fn preview() -> i32 { 42 }";
    let input = || Input::text(Path::new("."), &source, code, false);
    let mut cache = Cache::default();
    cache.prepare(Theme::Nord, input);
    cache.prepare(Theme::Dracula, input);
    cache.prepare(Theme::TokyoNight, input);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !cache.poll() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let cancel = AtomicBool::new(false);
    let expected = input().unwrap().highlight(Theme::TokyoNight, &cancel);
    assert!(!expected.is_empty());
    assert_eq!(cache.colors.runs(0, false), expected.runs(0, false));
    cache.prepare(Theme::Nord, input);
    assert!(cache.colors.is_empty());
}

#[test]
fn all_syntax_schemes_keep_the_original_utf8_offsets() {
    let source = Source::File("preview.rs".into(), 0);
    let code = "fn main() { println!(\"Привет 🌊\"); }";
    let input = Input::text(Path::new("."), &source, code, false).unwrap();
    for theme in Theme::ALL {
        let result = input.highlight(theme, &AtomicBool::new(false));
        let runs = result.runs(0, false);
        assert!(runs.len() > 1, "{theme:?}");
        let mut cursor = 0;
        for (range, _) in runs {
            assert_eq!(range.start, cursor);
            assert!(code.is_char_boundary(range.end));
            cursor = range.end;
        }
        assert_eq!(cursor, code.len(), "{theme:?}");
    }
}
