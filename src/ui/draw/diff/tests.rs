use super::*;

#[test]
fn unified_gutter_numbers_survive_scroll() {
    let lines = [
        "--- a/file",
        "+++ b/file",
        "@@ -20,2 +30,3 @@",
        "-first",
        "+new",
        "+second",
        " context",
        "@@ -50 +51 @@",
        "-old",
        "+new",
    ]
    .map(str::to_owned);
    assert_eq!(
        numbers(&lines, 3..10),
        [
            Some(20),
            Some(30),
            Some(31),
            Some(32),
            None,
            Some(50),
            Some(51)
        ]
    );
    assert_eq!(numbers(&lines, 5..7), [Some(31), Some(32)]);
}
use ratatui::{Terminal, backend::TestBackend};

fn bright(line: &Line) -> String {
    line.spans
        .iter()
        .filter(|s| s.style.bg.is_some())
        .map(|s| s.content.as_ref())
        .collect()
}

fn changed(patch: &str) -> Vec<String> {
    let lines = patch.lines().map(str::to_owned).collect::<Vec<_>>();
    let marks = Highlights::lines(&lines, 0..lines.len());
    let palette = Palette::new(Theme::default());
    lines
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let line = marks.line(i, s, 0, &palette);
            assert_eq!(line.to_string(), s.replace('\t', "    "));
            bright(&line)
        })
        .collect()
}

#[test]
fn import_reflow_highlights_only_the_added_or_removed_name() {
    let compact = "import { createUser, updateUser } from 'users';";
    let before = format!(
        "@@ -1,5 +1 @@\n-import {{\n-  createUser,\n-  deleteUser,\n-  updateUser,\n-}} from 'users';\n+{compact}"
    );
    assert_eq!(changed(&before), ["", "", "", "deleteUser", "", "", ""]);
    let after = format!(
        "@@ -1 +1,5 @@\n-{compact}\n+import {{\n+  createUser,\n+  deleteUser,\n+  updateUser,\n+}} from 'users';"
    );
    assert_eq!(changed(&after), ["", "", "", "", "deleteUser", "", ""]);
}

#[test]
fn format_only_and_repeated_tokens_keep_their_source_positions() {
    let patch = "@@ -1 +1,2 @@\n-foo(bar, bar);\n+\tfoo(bar,\n+   bar, );";
    assert_eq!(changed(patch), ["", "", "", ""]);
    let patch =
        "@@ -1,2 +1,3 @@\n-f(ключ, 火, ключ);\n-g(ключ);\n+f(ключ,\n+  雪, ключ);\n+g(ключ);";
    assert_eq!(changed(patch), ["", "火", "", "", "雪", ""]);
    assert_eq!(changed("@@ -1 +1 @@\n-a += b;\n+a -= b;"), ["", "+", "-"]);
    assert_eq!(
        changed("@@ -1 +1 @@\n-f(a, b) + old\n+f(a b) + new"),
        ["", ",old", "new"]
    );
}

#[test]
fn spaces_inside_strings_are_data_while_indentation_stays_quiet() {
    for (before, after) in [
        (r#""a b""#, r#""ab""#),
        (r#""a  b""#, r#""a b""#),
        (r#""a\" b""#, r#""a\"b""#),
        ("'a b'", "'ab'"),
        ("\x60a b\x60", "\x60ab\x60"),
    ] {
        let patch = format!("@@ -1 +1 @@\n-  f({before});\n+\tf({after});");
        assert_eq!(changed(&patch), ["", " ", ""], "{patch}");
        let reverse = format!("@@ -1 +1 @@\n-\tf({after});\n+  f({before});");
        assert_eq!(changed(&reverse), ["", "", " "], "{reverse}");
    }
    let patch = "@@ -1 +1 @@\n-  f('a b', '1946a7c');\n+\tf('ab', '42b9031');";
    assert_eq!(changed(patch), ["", " 1946a7c", "42b9031"]);
    assert_eq!(changed("@@ -1 +1 @@\n-  x = 'a';\n+\tx='a';"), ["", "", ""]);
}

#[test]
fn compares_whole_replacements_even_when_only_one_line_is_visible() {
    let lines = [
        "--- a/f",
        "+++ b/f",
        "@@ -1,2 +1 @@",
        "-foo(a,",
        "-    old)",
        "\\ No newline at end of file",
        "+foo(a, new)",
        "@@ -4,0 +5 @@",
        "+extra",
        "--- a/g",
        "+++ b/g",
    ]
    .map(str::to_owned);
    let marks = Highlights::lines(&lines, 4..5);
    let p = Palette::new(Theme::ForkRockLight);
    assert_eq!(bright(&marks.line(4, &lines[4], 0, &p)), "old");
    assert_eq!(bright(&marks.line(6, &lines[6][1..], 1, &p)), "new");
    assert_eq!(marks.0.keys().copied().collect::<Vec<_>>(), [3, 4, 6]);
    let all = Highlights::lines(&lines, 0..lines.len());
    assert_eq!(all.0.len(), 3);
    assert!(Highlights::lines(&lines, 7..11).0.is_empty());
}

#[test]
fn wrapped_review_uses_original_offsets_including_wide_characters_and_tabs() {
    let text = "Commit (1)\n\n@@ -1 +1 @@\n-\t火 1946a7c\n+\t火 42b9031";
    let rows = wrap_rows(text, 11);
    let first = text.find("-\t").unwrap();
    let marks = Highlights::text(text, first..first + 1);
    let mut ids = String::new();
    for (start, range) in rows {
        let line = marks.line(
            start,
            &text[range.clone()],
            range.start - start,
            &Palette::new(Theme::ForkRockLight),
        );
        assert_eq!(line.to_string(), text[range].replace('\t', "    "));
        assert!(line.width() <= 11);
        ids.push_str(&bright(&line));
    }
    assert_eq!(ids, "1946a7c42b9031");
    let pair = Highlights::pair(&["火 1946a7c".into()], &["火 42b9031".into()]);
    assert_eq!(
        bright(&pair.line(0, "火 1946a7c", 1, &Palette::new(Theme::default()))),
        "1946a7c"
    );
}

#[test]
fn skips_large_replacements_and_does_not_cross_hunks_or_context() {
    let huge = "x".repeat(MAX_BYTES + 1);
    let text = format!("@@ -1 +1 @@\n-{huge}\n+other\n@@ -3,2 +3,2 @@\n-before\n same\n+after");
    assert!(Highlights::text(&text, 0..text.len()).0.is_empty());
    let left = "x ".repeat(MAX_TOKENS);
    let right = "y ".repeat(MAX_TOKENS);
    let lines = [
        "@@ -1 +1 @@".into(),
        format!("-{left}"),
        format!("+{right}"),
    ];
    assert!(Highlights::lines(&lines, 0..3).0.is_empty());
}

#[test]
fn split_replacement_tints_only_visible_cells_across_a_large_source_gap() {
    let n = 10_000;
    let mut lines = vec![format!("@@ -1,{n} +1,{n} @@")];
    lines.extend(std::iter::repeat_n("-old".to_owned(), n));
    lines.extend(std::iter::repeat_n("+new".to_owned(), n));
    let layout = split::Layout::new(&lines);
    let start = n / 2;
    let height = 30;
    let pairs = (start..start + height).map(|i| layout.pair(i));
    let marks = Highlights::viewport(&lines, start..start + n + height, height, pairs);
    let palette = Palette::new(Theme::default());
    assert_eq!(marks.1.len(), 2 * height);
    assert!(marks.0.is_empty());
    assert_eq!(marks.tint(start, &palette), Some(palette.removed));
    assert_eq!(marks.tint(start + height, &palette), None);
    assert_eq!(marks.tint(start + n, &palette), Some(palette.added));
}

#[test]
fn identifiers_in_both_panes_and_action_review() -> Result<()> {
    if !crate::ui::tests::isolated_ui_test(
        "ui::draw::diff::tests::identifiers_in_both_panes_and_action_review",
    )? {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "local"])?;
    let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
    let patch = "--- a/demo.js\n+++ b/demo.js\n@@ -1 +1 @@\n-const revision = '1946a7c';\n+const revision = '42b9031';";
    app.page("Patch", patch);
    let mut term = Terminal::new(TestBackend::new(120, 26))?;
    for light in [false, true] {
        app.profile.light = light;
        let p = Palette::new(Theme::legacy(light));
        for mode in ["unified", "split", "confirmation"] {
            app.place.split = mode == "split";
            app.confirm = (mode == "confirmation")
                .then(|| Confirmation::new(vec!["stage-hunk".into()], format!("Review\n{patch}")));
            term.draw(|frame| app.draw(frame))?;
            let cache = if let Some(review) = &mut app.confirm {
                &mut review.syntax
            } else {
                &mut app.preview.syntax
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            while cache.colors.is_empty() {
                assert!(Instant::now() < deadline, "syntax timeout in {mode}");
                cache.poll();
                thread::sleep(Duration::from_millis(5));
            }
            term.draw(|frame| app.draw(frame))?;
            for tint in [p.added, p.removed] {
                let cells = &term.backend().buffer().content;
                let keyword = cells
                    .iter()
                    .find(|c| c.bg == tint && c.symbol() == "c")
                    .unwrap();
                let name = cells
                    .iter()
                    .find(|c| c.bg == tint && c.symbol() == "v")
                    .unwrap();
                assert_ne!(keyword.fg, name.fg, "{mode}");
            }
            for (bg, expected) in [(p.bad, "1946a7c"), (p.good, "42b9031")] {
                let highlighted: String = term
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .filter(|c| c.bg == bg)
                    .map(|c| c.symbol())
                    .collect();
                assert_eq!(highlighted, expected, "{mode}");
            }
            assert_eq!(app.preview.lines.join("\n"), patch);
        }
    }
    Ok(())
}

#[test]
fn inline_changes_override_syntax_across_wrapped_utf8_and_tabs() {
    let text = "@@ -1 +1 @@\n-\t火 \"старый\"\n+\t火 \"новый\"";
    let start = text.find("+\t").unwrap();
    let marks = Highlights::text(text, start..start + 1);
    let p = Palette::new(Theme::default());
    let code = &text[start + 1..];
    let runs = [(0..code.len(), Color::Blue)];
    let mut changed = String::new();
    for (id, range) in wrap_rows(text, 6).into_iter().filter(|(i, _)| *i == start) {
        let line = marks.paint(id, &text[range.clone()], range.start - id, &p, &runs);
        assert_eq!(line.to_string(), text[range].replace('\t', "    "));
        changed.push_str(&bright(&line));
    }
    assert_eq!(changed, "новый");
    assert_eq!(marks.tint(start, &p), Some(p.added));
    assert_eq!(marks.tint(0, &p), None);
}

#[test]
fn continuous_word_highlights_only_bridge_horizontal_spacing() {
    let palette = Palette::new(Theme::default());
    for gap in [" ", "   ", "\t", " \t "] {
        let lines = vec![
            "@@ -1 +1 @@".to_owned(),
            format!("-  You can use{gap}45 of 49 drills"),
            format!("+  The source build supports{gap}46 of 51 drills"),
        ];
        let layout = split::Layout::new(&lines);
        for marks in [
            Highlights::lines(&lines, 0..3),
            Highlights::viewport(&lines, 0..3, 3, (0..2).map(|i| layout.pair(i))),
        ] {
            for (id, first, last) in [
                (1, "You can use", "49"),
                (2, "The source build supports", "51"),
            ] {
                let text = &lines[id];
                let end = text.find(" of ").unwrap();
                let start = 3 + first.len();
                assert_eq!(marks.0[&id].changes, [2..end - 1, end + 3..end + 5]);
                let wrapped = marks.line(id, &text[start..end], start, &palette);
                assert_eq!(bright(&wrapped), text[start..end].replace('\t', "    "));
                assert!(bright(&marks.line(id, text, 0, &palette)).ends_with(last));
            }
        }
    }
    assert_eq!(
        changed("@@ -1 +1 @@\n- old  , old\n+ новый  , новый"),
        ["", "oldold", "новыйновый"]
    );
}
