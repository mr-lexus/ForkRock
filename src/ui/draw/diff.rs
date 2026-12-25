//! Display-only highlights. A replacement can span several lines on either
//! side, but its spans always point into the unmodified source rows.
use super::*;
use std::{borrow::Cow, collections::BTreeMap, ops::Range, sync::LazyLock};

#[cfg(test)]
mod tests;

const MAX_ROWS: usize = 128;
const MAX_BYTES: usize = 16 * 1024;
const MAX_TOKENS: usize = 512;
const MAX_CELLS: usize = 256 * 1024;

pub(super) fn hunk(header: &str) -> Option<[(usize, usize); 2]> {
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

/// The unified gutter shows the old file number on removals and the new
/// number everywhere else. Selection still uses the original patch offset.
pub(super) fn numbers(lines: &[String], visible: Range<usize>) -> Vec<Option<usize>> {
    let start = lines[..visible.start.min(lines.len())]
        .iter()
        .rposition(|s| s.starts_with("@@ "))
        .unwrap_or(visible.start);
    let mut positions = [(0usize, 0usize); 2];
    let mut result = Vec::new();
    for (i, s) in lines.iter().enumerate().take(visible.end).skip(start) {
        let number = if let Some(header) = hunk(s) {
            positions = header;
            None
        } else {
            let sign = s.as_bytes().first();
            let mut number = None;
            for (side, (next, left)) in positions.iter_mut().enumerate() {
                if *left > 0 && (sign == Some(&b' ') || sign == b"-+".get(side)) {
                    number = Some(*next);
                    *next = next.saturating_add(1);
                    *left -= 1;
                }
            }
            number
        };
        if i >= visible.start {
            result.push(number);
        }
    }
    result
}

struct Token<'a> {
    row: usize,
    start: usize,
    text: &'a str,
    word: bool,
    changed: bool,
}

// Ignore indentation for alignment. Inside a quoted string every space
// counts. Use single characters for spacing-only changes so joining two
// words does not highlight both words. Otherwise an ID stays one token.
fn tokens<'a>(rows: &[(usize, &'a str)], peer: &[(usize, &str)]) -> Option<Vec<Token<'a>>> {
    use regex::Regex;
    static QUOTES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\x60(?:\\.|[^\x60\\])*\x60"#)
            .expect("quoted string pattern")
    });
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w+|[^\w\s]").unwrap());
    static STRING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w+|[^\w]").unwrap());
    static CHARACTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(".").unwrap());
    let mut other = peer.iter().flat_map(|(_, line)| QUOTES.find_iter(line));
    let mut result = Vec::new();
    for &(row, line) in rows {
        let mut add = |range: Range<usize>, pattern: &Regex| {
            for token in pattern.find_iter(&line[range.clone()]) {
                if result.len() >= MAX_TOKENS {
                    return None;
                }
                let text = token.as_str();
                result.push(Token {
                    row,
                    start: range.start + token.start(),
                    text,
                    word: text.starts_with(|c: char| c.is_alphanumeric() || c == '_'),
                    changed: false,
                });
            }
            Some(())
        };
        let mut start = 0;
        for literal in QUOTES.find_iter(line) {
            add(start..literal.start(), &CODE)?;
            let spacing = other.next().is_some_and(|other| {
                let visible = |c: &char| !c.is_whitespace();
                let (a, b) = (literal.as_str(), other.as_str());
                a != b && a.chars().filter(visible).eq(b.chars().filter(visible))
            });
            add(literal.range(), if spacing { &CHARACTER } else { &STRING })?;
            start = literal.end();
        }
        add(start..line.len(), &CODE)?;
    }
    Some(result)
}

// Trim common ends first. Rewrapping an otherwise unchanged block needs no
// matrix. Prefer matching identifiers to matching repeated punctuation.
fn compare(mut a: &mut [Token], mut b: &mut [Token], budget: &mut usize) -> bool {
    while !a.is_empty() && !b.is_empty() && a[0].text == b[0].text {
        a = &mut a[1..];
        b = &mut b[1..];
    }
    while !a.is_empty() && !b.is_empty() && a[a.len() - 1].text == b[b.len() - 1].text {
        let (end_a, end_b) = (a.len() - 1, b.len() - 1);
        a = &mut a[..end_a];
        b = &mut b[..end_b];
    }
    if a.is_empty() && b.is_empty() {
        return true;
    }
    let stride = b.len() + 1;
    let cells = (a.len() + 1) * stride;
    if cells > *budget {
        return false;
    }
    *budget -= cells;
    let mut lengths = vec![0u16; cells];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let k = i * stride + j;
            lengths[k] = if a[i].text == b[j].text {
                lengths[k + stride + 1] + if a[i].word { 4 } else { 1 }
            } else {
                lengths[k + stride].max(lengths[k + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let k = i * stride + j;
        if i < a.len() && j < b.len() && a[i].text == b[j].text {
            i += 1;
            j += 1;
        } else if j == b.len() || (i < a.len() && lengths[k + stride] >= lengths[k + 1]) {
            a[i].changed = true;
            i += 1;
        } else {
            b[j].changed = true;
            j += 1;
        }
    }
    true
}

struct Row {
    added: bool,
    changes: Vec<Range<usize>>,
}

/// Keys are line numbers for a preview, or source line byte offsets when
/// the commit editor wraps a single string into multiple visual rows.
#[derive(Default)]
pub(super) struct Highlights(BTreeMap<usize, Row>);

impl Highlights {
    /// Two conflict panes have raw lines, without a Git header or +/-.
    /// Keep a single set of row IDs, left pane followed by right pane.
    pub(super) fn pair(old: &[String], new: &[String]) -> Self {
        let mut marks = Self::default();
        if old.len() + new.len() <= MAX_ROWS {
            let rows = old
                .iter()
                .chain(new)
                .map(String::as_str)
                .enumerate()
                .collect::<Vec<_>>();
            let (before, after) = rows.split_at(old.len());
            let mut budget = MAX_CELLS;
            marks.replacement(before, after, &mut budget);
        }
        marks
    }

    pub(super) fn lines(lines: &[String], visible: Range<usize>) -> Self {
        let top = visible.start.min(lines.len());
        if visible.is_empty()
            || !lines[top..visible.end.min(lines.len())]
                .iter()
                .any(|s| s.starts_with(['-', '+']))
        {
            return Self::default();
        }
        let start = lines[..top]
            .iter()
            .rposition(|s| s.starts_with("@@ ") || s.starts_with("diff --git "))
            .unwrap_or(top);
        Self::scan(
            lines
                .iter()
                .enumerate()
                .skip(start)
                .map(|(i, s)| (i, s.as_str())),
            visible,
        )
    }

    pub(super) fn text(text: &str, visible: Range<usize>) -> Self {
        let mut start = text[..visible.start].rfind("\n@@ ").map_or(0, |i| i + 1);
        let lines = text[start..].split('\n').map(|s| {
            let offset = start;
            start += s.len() + 1;
            (offset, s)
        });
        Self::scan(lines, visible)
    }

    fn scan<'a>(lines: impl Iterator<Item = (usize, &'a str)>, visible: Range<usize>) -> Self {
        let mut marks = Self::default();
        let mut left = [0; 2];
        let mut rows = [Vec::new(), Vec::new()];
        let mut budget = MAX_CELLS;
        let mut in_view = false;
        for (i, line) in lines {
            if i >= visible.end && (!in_view || rows[0].len() + rows[1].len() > MAX_ROWS) {
                return marks;
            }
            let marker = line.as_bytes().first();
            let side = usize::from(marker == Some(&b'+'));
            if matches!(marker, Some(b'-' | b'+')) && left[side] > 0 {
                left[side] -= 1;
                in_view |= visible.contains(&i);
                if rows[side].len() <= MAX_ROWS {
                    rows[side].push((i, &line[1..]));
                }
                continue;
            }
            if marker == Some(&b'\\') {
                // "\ No newline at end of file" does not consume a hunk row.
                continue;
            }
            if in_view {
                marks.replacement(&rows[0], &rows[1], &mut budget);
                in_view = false;
            }
            rows.iter_mut().for_each(Vec::clear);
            if i >= visible.end || budget == 0 {
                break;
            }
            if marker == Some(&b' ') && left[0] > 0 && left[1] > 0 {
                left[0] -= 1;
                left[1] -= 1;
            } else {
                left = hunk(line).map_or([0; 2], |bounds| bounds.map(|(_, n)| n));
            }
        }
        if in_view {
            marks.replacement(&rows[0], &rows[1], &mut budget);
        }
        marks
    }

    fn replacement(&mut self, old: &[(usize, &str)], new: &[(usize, &str)], budget: &mut usize) {
        if old.is_empty()
            || new.is_empty()
            || old.len() + new.len() > MAX_ROWS
            || old.iter().chain(new).map(|(_, s)| s.len()).sum::<usize>() > MAX_BYTES
        {
            return;
        }
        let (Some(mut before), Some(mut after)) = (tokens(old, new), tokens(new, old)) else {
            return;
        };
        if !compare(&mut before, &mut after, budget) {
            return;
        }
        for (added, rows, side) in [(false, old, before), (true, new, after)] {
            for &(row, _) in rows {
                self.0.insert(
                    row,
                    Row {
                        added,
                        changes: Vec::new(),
                    },
                );
            }
            for (i, t) in side.iter().enumerate() {
                if !t.changed {
                    continue;
                }
                // Soften the separator of a changed list item and a trailing
                // comma, but keep independent punctuation edits visible.
                if t.text == ","
                    && (i > 0 && side[i - 1].changed
                        || side.get(i + 1).is_some_and(|next| {
                            next.changed || matches!(next.text, "}" | ")" | "]")
                        }))
                {
                    continue;
                }
                self.0
                    .get_mut(&t.row)
                    .unwrap()
                    .changes
                    .push(t.start..t.start + t.text.len());
            }
        }
    }

    pub(super) fn confirmation<'a>(message: &'a str, p: &Palette) -> Paragraph<'a> {
        if !message.contains("\n@@ -") {
            return Paragraph::new(message);
        }
        let rows = message.split('\n').enumerate();
        let marks = Self::scan(rows.clone(), 0..usize::MAX);
        let lines = rows
            .map(|(i, s)| marks.line(i, s, 0, p))
            .collect::<Vec<_>>();
        Paragraph::new(lines)
    }

    /// 'offset' is relative to the original row including its +/- marker.
    /// Split panes omit that marker. Wrapped rows can start mid-token.
    pub(super) fn line<'a>(
        &self,
        id: usize,
        text: &'a str,
        offset: usize,
        p: &Palette,
    ) -> Line<'a> {
        let expand = |s: &'a str| {
            if s.contains('\t') {
                Cow::Owned(s.replace('\t', "    "))
            } else {
                Cow::Borrowed(s)
            }
        };
        let Some(row) = self.0.get(&id) else {
            return Line::raw(expand(text));
        };
        let color = if row.added { p.good } else { p.bad };
        let mut spans = Vec::new();
        let mut cursor = 0;
        if offset == 0 && !text.is_empty() {
            spans.push(Span::styled(&text[..1], style(color)));
            cursor = 1;
        }
        for range in &row.changes {
            let local = |i: usize| (1 + i).saturating_sub(offset).min(text.len());
            let (start, end) = (local(range.start), local(range.end));
            if start >= end {
                continue;
            }
            if cursor < start {
                spans.push(Span::styled(expand(&text[cursor..start]), style(p.muted)));
            }
            spans.push(Span::styled(
                expand(&text[start..end]),
                bold(p.bg).bg(color),
            ));
            cursor = end;
        }
        if cursor < text.len() {
            spans.push(Span::styled(expand(&text[cursor..]), style(p.muted)));
        }
        Line::from(spans)
    }
}
