//! Side-by-side display only. Git operations continue to use original patch rows.
use super::diff::hunk;
#[cfg(test)]
use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Side {
    pub source: usize,
    pub number: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Pair {
    Header(usize),
    Code([Option<Side>; 2]),
}

impl Pair {
    pub(super) fn indices(self) -> [Option<usize>; 2] {
        match self {
            Self::Header(i) => [Some(i); 2],
            Self::Code(cells) => cells.map(|cell| cell.map(|c| c.source)),
        }
    }
    pub(super) fn first(self) -> usize {
        let [left, right] = self.indices();
        left.or(right).expect("a patch row has at least one source")
    }
}

// Index contiguous runs once per preview. A replacement occupies max(old, new)
// screen rows but still has old + new independent source lines for Git actions.
#[derive(Debug)]
enum RunKind {
    Header,
    Context([usize; 2]),
    Edit {
        numbers: [usize; 2],
        counts: [usize; 2],
    },
}

#[derive(Debug)]
struct Run {
    source: usize,
    row: usize,
    kind: RunKind,
}

#[derive(Default, Debug)]
pub(in crate::ui) struct Layout {
    runs: Vec<Run>,
    pub height: usize,
}

impl Layout {
    pub(super) fn new(lines: &[String]) -> Self {
        let mut layout = Self::default();
        let mut sides = [(0usize, 0usize); 2];
        let mut i = 0;
        while i < lines.len() {
            let source = i;
            let row = layout.height;
            let line = &lines[i];
            let numbers = sides.map(|s| s.0);
            let mut counts = [0; 2];
            let kind = if line.starts_with(' ') && sides.iter().all(|s| s.1 > 0) {
                let limit = sides[0].1.min(sides[1].1);
                while i < lines.len() && i - source < limit && lines[i].starts_with(' ') {
                    i += 1;
                }
                counts = [i - source; 2];
                RunKind::Context(numbers)
            } else if (line.starts_with('-') && sides[0].1 > 0)
                || (line.starts_with('+') && sides[1].1 > 0)
            {
                for (side, marker) in ['-', '+'].into_iter().enumerate() {
                    let start = i;
                    while i < lines.len()
                        && i - start < sides[side].1
                        && lines[i].starts_with(marker)
                    {
                        i += 1;
                    }
                    counts[side] = i - start;
                }
                RunKind::Edit { numbers, counts }
            } else {
                if let Some(bounds) = hunk(line) {
                    sides = bounds;
                } else if !line.starts_with('\\') {
                    sides = [(0, 0); 2];
                }
                i += 1;
                layout.height += 1;
                if !matches!(layout.runs.last().map(|r| &r.kind), Some(RunKind::Header)) {
                    layout.runs.push(Run {
                        source,
                        row,
                        kind: RunKind::Header,
                    });
                }
                continue;
            };
            for ((pos, len), count) in sides.iter_mut().zip(counts) {
                *pos = pos.saturating_add(count);
                *len -= count;
            }
            layout.height += counts[0].max(counts[1]);
            layout.runs.push(Run { source, row, kind });
        }
        layout
    }

    pub(super) fn row_for(&self, source: usize) -> usize {
        let Some(i) = self
            .runs
            .partition_point(|r| r.source <= source)
            .checked_sub(1)
        else {
            return 0;
        };
        let run = &self.runs[i];
        let mut delta = source - run.source;
        if let RunKind::Edit { counts, .. } = run.kind
            && delta >= counts[0]
        {
            delta -= counts[0];
        }
        (run.row + delta).min(self.height - 1)
    }

    pub(super) fn pair(&self, row: usize) -> Pair {
        let run = &self.runs[self.runs.partition_point(|r| r.row <= row) - 1];
        let n = row - run.row;
        let source = run.source + n;
        match run.kind {
            RunKind::Header => Pair::Header(source),
            RunKind::Context(numbers) => Pair::Code(numbers.map(|start| {
                Some(Side {
                    source,
                    number: start.saturating_add(n),
                })
            })),
            RunKind::Edit { numbers, counts } => Pair::Code(std::array::from_fn(|side| {
                (n < counts[side]).then(|| Side {
                    source: source + if side == 0 { 0 } else { counts[0] },
                    number: numbers[side].saturating_add(n),
                })
            })),
        }
    }

    #[cfg(test)]
    fn window(&self, top: usize, cursor: usize, height: usize) -> (usize, Vec<Pair>) {
        let start = viewport(self.row_for(top), self.row_for(cursor), self.height, height);
        let rows = (start..(start + height).min(self.height))
            .map(|row| self.pair(row))
            .collect();
        (start, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    fn patch() -> Vec<String> {
        [
            "--- a/file",
            "+++ b/file",
            "@@ -10,3 +22,4 @@",
            " common",
            "-value old 火",
            "-removed",
            "+value new 火",
            "+second",
            "+extra",
            "\\ No newline at end of file",
            "@@ -50,0 +80 @@",
            "+tail",
        ]
        .map(str::to_string)
        .to_vec()
    }
    #[test]
    fn aligns_changes_without_altering_patch_indices() {
        let layout = Layout::new(&patch());
        let (_, rows) = layout.window(0, 0, 50);
        assert_eq!(rows[1].indices(), [Some(1); 2]);
        assert_eq!(rows[3].indices(), [Some(3); 2]);
        assert_eq!(rows[4].indices(), [Some(4), Some(6)]);
        assert_eq!(rows[5].indices(), [Some(5), Some(7)]);
        assert_eq!(rows[6].indices(), [None, Some(8)]);
        assert_eq!(rows[7].indices(), [Some(9); 2]);
        assert_eq!(rows[9].indices(), [None, Some(11)]);
        let Pair::Code([Some(left), Some(right)]) = rows[4] else {
            panic!("expected a pair")
        };
        assert_eq!((left.number, right.number), (11, 23));
        for cursor in 0..patch().len() {
            let (_, rows) = layout.window(6, cursor, 3);
            assert!(rows.iter().any(|r| r.indices().contains(&Some(cursor))));
            assert!(rows.len() <= 3);
        }
    }
    #[test]
    fn scroll_uses_visible_rows_and_keeps_the_selected_side() {
        let layout = Layout::new(&patch());
        assert_eq!(layout.height, 10);
        for i in 0..patch().len() {
            assert!(layout.pair(layout.row_for(i)).indices().contains(&Some(i)));
        }
        let mut place = Place {
            cursor: 8,
            ..Default::default()
        };
        let mut view = PatchView::default();
        view.prepare(
            super::super::patch::Format {
                width: 90,
                columns: true,
                ..Default::default()
            },
            &patch(),
            &mut place,
            3,
        );
        view.scroll(&mut place, 2, 4);
        assert_eq!((place.top, place.cursor), (2, 6));
        view.scroll(&mut place, 5, 7);
        assert_eq!((place.top, place.cursor), (5, 7));
        let (top, rows) = layout.window(place.top, place.cursor, 3);
        assert_eq!(top, 5);
        assert_eq!(rows[0].indices(), [Some(5), Some(7)]);
        assert_eq!(layout.window(11, 11, 5).0, 5);
        assert_eq!(layout.window(11, 11, 14).0, 0);
    }

    #[test]
    fn exact_side_and_marker_after_scroll() {
        let mut term = Terminal::new(TestBackend::new(95, 15)).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "local"]).unwrap();
        let mut app =
            App::open(Workspace::open(Repo::discover(tmp.path()).unwrap()).unwrap()).unwrap();
        app.areas.detail = Rect::new(3, 1, 91, 12);
        app.areas.show_numbers = true;
        app.place.focus = true;
        app.place.cursor = 6;
        app.place.horizontal = 6;
        app.preview.lines = patch();
        let palette = Palette::new(Theme::default());
        term.draw(|frame| app.draw_text(frame, &palette, true, true, true, None))
            .unwrap();
        let areas = &app.areas;
        assert_eq!(areas.detail_line(10, 5), Some(4));
        assert_eq!(areas.detail_line(48, 5), None);
        assert_eq!(areas.detail_line(60, 5), Some(6));
        assert_eq!(areas.detail_line(10, 7), None);
        assert_eq!(areas.detail_line(60, 7), Some(8));
        assert_eq!(areas.detail_line(90, 14), None);
        let b = term.backend().buffer();
        assert_eq!(b[(9, 5)].symbol(), "o");
        assert_eq!(b[(9, 5)].bg, palette.bad);
        assert_eq!(b[(55, 5)].symbol(), "n");
        assert_eq!(b[(55, 5)].bg, palette.good);
        assert_eq!(b[(59, 5)].symbol(), "火");
    }
    #[test]
    fn skips_quadratic_work_for_long_lines() {
        let text = " x".repeat(1500);
        let patch = ["@@ -1 +1 @@".into(), format!("-{text}"), "+new".into()];
        let marks = diff::Highlights::lines(&patch, 0..3);
        let left = marks.line(1, &text, 1, &Palette::new(Theme::ForkRockLight));
        assert_eq!(left.spans.len(), 1);
    }
}
