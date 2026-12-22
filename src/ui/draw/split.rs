//! Side-by-side display only. Git operations continue to use original patch rows.
use super::*;
use std::collections::VecDeque;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default)]
struct Side {
    source: usize,
    number: usize,
}

#[derive(Clone, Copy, Debug)]
enum Pair {
    Header(usize),
    Code([Option<Side>; 2]),
}

impl Pair {
    fn indices(self) -> [Option<usize>; 2] {
        match self {
            Self::Header(i) => [Some(i); 2],
            Self::Code(cells) => cells.map(|cell| cell.map(|c| c.source)),
        }
    }
    fn contains(self, i: usize) -> bool {
        self.indices().contains(&Some(i))
    }
    fn first(self) -> usize {
        let [left, right] = self.indices();
        left.or(right).expect("a patch row has at least one source")
    }
}

fn hunk(header: &str) -> Option<[(usize, usize); 2]> {
    fn range(field: &str, sign: char) -> Option<(usize, usize)> {
        let field = field.strip_prefix(sign)?;
        let (start, count) = field.split_once(',').unwrap_or((field, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    }
    let mut fields = header.strip_prefix("@@ ")?.split_ascii_whitespace();
    let old = range(fields.next()?, '-')?;
    let new = range(fields.next()?, '+')?;
    (fields.next()? == "@@").then_some([old, new])
}

/// Stream over the original patch. Collect only the current screen of rows,
/// including a run of removals and insertions that straddles the scroll offset.
fn window(lines: &[String], top: usize, cursor: usize, height: usize) -> VecDeque<Pair> {
    let mut visible = VecDeque::with_capacity(height);
    if lines.is_empty() || height == 0 {
        return visible;
    }
    let cursor = cursor.min(lines.len() - 1);
    let top = top.min(lines.len() - 1);
    let (mut started, mut found) = (false, false);
    let mut push = |row: Pair| {
        started |= row.contains(top) || row.contains(cursor);
        if !started {
            return false;
        }
        if visible.len() == height {
            visible.pop_front();
        }
        visible.push_back(row);
        found |= row.contains(cursor);
        found && visible.len() == height
    };
    let mut i = 0;
    let mut sides = [(0usize, 0usize); 2];
    while i < lines.len() {
        let line = &lines[i];
        if let Some(bounds) = hunk(line) {
            sides = bounds;
        } else if line.starts_with(' ') && sides.iter().all(|(_, len)| *len > 0) {
            let pair = Pair::Code(sides.map(|(number, _)| Some(Side { source: i, number })));
            if push(pair) {
                break;
            }
            for (pos, len) in &mut sides {
                *pos = pos.saturating_add(1);
                *len -= 1;
            }
            i += 1;
            continue;
        } else if (line.starts_with('-') && sides[0].1 > 0)
            || (line.starts_with('+') && sides[1].1 > 0)
        {
            let mut chunks = [(i, 0); 2];
            for (side, marker) in ['-', '+'].into_iter().enumerate() {
                let start = i;
                while i < lines.len() && i - start < sides[side].1 && lines[i].starts_with(marker) {
                    i += 1;
                }
                chunks[side] = (start, i - start);
            }
            for n in 0..chunks[0].1.max(chunks[1].1) {
                let cells = std::array::from_fn(|side| {
                    let (start, len) = chunks[side];
                    (n < len).then(|| Side {
                        source: start + n,
                        number: sides[side].0.saturating_add(n),
                    })
                });
                if push(Pair::Code(cells)) {
                    return visible;
                }
            }
            for (bounds, (_, count)) in sides.iter_mut().zip(chunks) {
                bounds.0 = bounds.0.saturating_add(count);
                bounds.1 -= count;
            }
            continue;
        } else if !line.starts_with('\\') {
            // A malformed hunk or file boundary must not absorb file headers.
            sides = [(0, 0); 2];
        }
        if push(Pair::Header(i)) {
            break;
        }
        i += 1;
    }
    visible
}

/// Word LCS is limited to the visible, short replacement lines. Long or
/// entirely unpaired lines keep the normal added/removed line color.
fn highlight<'a>(left: &'a str, right: &'a str, p: &Palette) -> [Line<'a>; 2] {
    const LIMIT: usize = 96;
    static TOKEN: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\w+|\s+|[^\w\s]+").expect("token pattern"));
    let plain = || [Line::raw(left), Line::raw(right)];
    if left.len() > 2048 || right.len() > 2048 {
        return plain();
    }
    let [a, b] = [left, right].map(|s| {
        TOKEN
            .find_iter(s)
            .take(LIMIT + 1)
            .map(|t| t.as_str())
            .collect::<Vec<_>>()
    });
    if a.len().max(b.len()) > LIMIT {
        return plain();
    }
    let mut lengths = vec![vec![0u8; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lengths[i][j] = if a[i] == b[j] {
                1 + lengths[i + 1][j + 1]
            } else {
                lengths[i + 1][j].max(lengths[i][j + 1])
            };
        }
    }
    let mut result = [Vec::new(), Vec::new()];
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            result[0].push(Span::raw(a[i]));
            result[1].push(Span::raw(b[j]));
            i += 1;
            j += 1;
        } else if j == b.len() || (i < a.len() && lengths[i + 1][j] >= lengths[i][j + 1]) {
            result[0].push(Span::styled(a[i], bold(p.bg).bg(p.bad)));
            i += 1;
        } else {
            result[1].push(Span::styled(b[j], bold(p.bg).bg(p.good)));
            j += 1;
        }
    }
    result.map(Line::from)
}

fn background(place: &Place, i: usize, p: &Palette) -> Color {
    if place
        .anchor
        .is_some_and(|start| (start.min(place.cursor)..=start.max(place.cursor)).contains(&i))
    {
        p.select
    } else if place.focus && place.cursor == i {
        p.panel
    } else {
        p.bg
    }
}

pub(super) fn render(
    frame: &mut Frame,
    p: &Palette,
    lines: &[String],
    place: &mut Place,
    areas: &mut Areas,
) {
    let area = areas.detail;
    let gutter = area.x + area.width / 2;
    areas.gutter = Some(gutter);
    let rows = window(lines, place.top, place.cursor, usize::from(area.height));
    place.top = rows.front().map(|r| r.first()).unwrap_or_default();
    for (offset, pair) in rows.into_iter().enumerate() {
        let y = area.y + offset as u16;
        areas.detail_rows.push(pair.indices());
        let cells = match pair {
            Pair::Header(i) => {
                let fg = if lines[i].starts_with("@@") {
                    p.accent
                } else {
                    p.muted
                };
                frame.render_widget(
                    Paragraph::new(lines[i].as_str())
                        .style(style(fg).bg(background(place, i, p)))
                        .scroll((0, place.horizontal)),
                    row(area, offset as u16),
                );
                continue;
            }
            Pair::Code(cells) => cells,
        };
        frame.render_widget(
            Paragraph::new("│").style(style(p.muted)),
            Rect::new(gutter, y, 1, 1),
        );
        let texts = cells.map(|c| {
            c.map(|v| lines[v.source][1..].replace('\t', "    "))
                .unwrap_or_default()
        });
        let context = pair.indices()[0] == pair.indices()[1];
        let formatted = if !context && cells.iter().all(Option::is_some) {
            highlight(&texts[0], &texts[1], p)
        } else {
            [Line::raw(texts[0].as_str()), Line::raw(texts[1].as_str())]
        };
        for (side, (cell, line)) in cells.into_iter().zip(formatted).enumerate() {
            let Some(cell) = cell else { continue };
            let (x, width) = if side == 0 {
                (area.x, gutter - area.x)
            } else {
                (gutter + 1, area.right() - gutter - 1)
            };
            let fg = if context {
                p.fg
            } else if side == 0 {
                p.bad
            } else {
                p.good
            };
            let bg = background(place, cell.source, p);
            let active = place.focus && place.cursor == cell.source;
            let number = format!("{:>4}{} ", cell.number, &lines[cell.source][..1]);
            let margin = number.len() as u16;
            frame.render_widget(
                Paragraph::new(number).style(if active {
                    bold(p.bg).bg(p.accent)
                } else {
                    style(if context { p.muted } else { fg }).bg(bg)
                }),
                Rect::new(x, y, margin, 1),
            );
            frame.render_widget(
                Paragraph::new(line)
                    .style(style(fg).bg(bg))
                    .scroll((0, place.horizontal)),
                Rect::new(x + margin, y, width.saturating_sub(margin), 1),
            );
        }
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
        let rows = window(&patch(), 0, 0, 50);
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
            let rows = window(&patch(), 6, cursor, 3);
            assert!(rows.iter().any(|r| r.contains(cursor)));
            assert!(rows.len() <= 3);
        }
    }
    #[test]
    fn exact_side_and_marker_after_scroll() {
        let mut term = Terminal::new(TestBackend::new(95, 15)).unwrap();
        let mut areas = Areas {
            detail: Rect::new(3, 1, 91, 12),
            ..Areas::default()
        };
        let mut place = Place {
            focus: true,
            cursor: 6,
            horizontal: 6,
            ..Place::default()
        };
        let palette = Palette::new(false);
        term.draw(|frame| render(frame, &palette, &patch(), &mut place, &mut areas))
            .unwrap();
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
        let [left, _] = highlight(&text, "new", &Palette::new(true));
        assert_eq!(left.spans.len(), 1);
    }
}
