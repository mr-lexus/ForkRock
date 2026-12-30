//! Recover unchanged gaps from the old Git blob. Applying the patch to the
//! two parser states also works for an unstaged new side with no stored blob.
use super::*;
use crate::ui::{context::original, draw::diff::hunk};

const MAX_BLOBS: usize = 16;

fn path(header: &str) -> &str {
    header.split('\t').next().unwrap_or("").trim_matches('"')
}

impl Painter<'_> {
    pub(super) fn patch(&mut self, input: &Input) {
        let mut byte = 0;
        let rows: Vec<_> = input
            .text
            .split('\n')
            .take(MAX_LINES)
            .enumerate()
            .map(|(i, s)| {
                let key = if input.byte_keys { byte } else { i };
                byte += s.len() + 1;
                (key, s)
            })
            .collect();
        let mut bytes = 4 * MAX_BYTES;
        let mut blobs = MAX_BLOBS;
        let mut context_lines = MAX_LINES;
        for file in rows.chunk_by(|_, (_, line)| !line.starts_with("diff --git ")) {
            if self.stopped() {
                break;
            }
            let Some(first) = file.iter().position(|(_, s)| s.starts_with("@@ -")) else {
                continue;
            };
            let headers = &file[..first];
            let mut paths = ["", ""];
            let mut oid = None;
            for &(_, line) in headers {
                if let Some(p) = line.strip_prefix("--- ") {
                    paths[0] = path(p);
                }
                if let Some(p) = line.strip_prefix("+++ ") {
                    paths[1] = path(p);
                }
                if let Some(index) = line.strip_prefix("index ") {
                    oid = index.split_once("..").map(|(old, _)| old);
                }
            }
            if let Source::Compare(left, right) = &input.source {
                paths = [left, right];
            }
            let languages = paths.map(language);
            if languages.iter().all(Option::is_none) {
                continue;
            }
            let mut parsers = languages.map(|s| s.map(|s| HighlightLines::new(s, self.theme)));
            let mut base = None;
            let mut consumed = [0usize; 2];
            let mut remaining = [0; 2];
            // A final gap belongs to this file even when it ends exactly at
            // the next file header, or at the end of the preview.
            for i in first..=file.len() {
                if self.stopped() {
                    return;
                }
                let key = file.get(i).map_or(file[0].0 + i, |&(key, _)| key);
                let row = file.get(i).map(|&(_, row)| row);
                if let Some(&(id, ref gap, [top, bottom])) = input.gaps.get(&key) {
                    // Reuse the validated, immutable blob already held by the view.
                    // Walk hidden code for parser state, but store only visible runs.
                    let through = if bottom > 0 || row.and_then(hunk).is_some() {
                        gap.len()
                    } else {
                        top
                    };
                    // When a blob exceeds the syntax budget, spend the
                    // remaining work on the two ends that were opened.
                    let head = if through <= context_lines {
                        through
                    } else {
                        top.min(context_lines)
                    };
                    let tail = through - bottom.min(context_lines - head).min(through - head);
                    for j in (0..head).chain(tail..through) {
                        if self.stopped() {
                            return;
                        }
                        if j == tail && tail > head {
                            parsers =
                                languages.map(|s| s.map(|s| HighlightLines::new(s, self.theme)));
                        }
                        let code = gap.line(j);
                        if context_lines == 0 || code.len() > bytes {
                            parsers =
                                languages.map(|s| s.map(|s| HighlightLines::new(s, self.theme)));
                            break;
                        }
                        context_lines -= 1;
                        bytes -= code.len();
                        let visible = j < top || j >= gap.len() - bottom;
                        let color_key = visible.then_some(Key::Context(id, j));
                        for side in 0..2 {
                            if let Some(parser) = &mut parsers[side]
                                && !self.line(parser, code, color_key, 0)
                            {
                                parsers[side] =
                                    languages[side].map(|s| HighlightLines::new(s, self.theme));
                            }
                        }
                    }
                    if through > head && tail == through {
                        parsers = languages.map(|s| s.map(|s| HighlightLines::new(s, self.theme)));
                    }
                    consumed = gap.numbers.map(|n| n - 1 + gap.len());
                }
                let Some(row) = row else { break };
                if let Some(bounds) = hunk(row) {
                    let before =
                        bounds.map(|(start, count)| start.saturating_sub(usize::from(count > 0)));
                    remaining = bounds.map(|(_, n)| n);
                    let skipped = before[0].saturating_sub(consumed[0]);
                    if skipped > 0
                        && base.is_none()
                        && blobs > 0
                        && let Some(id) = oid.take()
                    {
                        blobs -= 1;
                        base = original(&input.root, id, MAX_BYTES, &mut bytes).map(|s| {
                            s.lines()
                                .take(MAX_LINES)
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        });
                    }
                    if before != consumed {
                        // Only the lines between hunks are shared. Changed lines
                        // must never advance the opposite parser.
                        let gap = base
                            .as_ref()
                            .and_then(|lines| lines.get(consumed[0]..before[0]))
                            .filter(|_| before[1].checked_sub(consumed[1]) == Some(skipped));
                        if let Some(lines) = gap {
                            for line in lines {
                                if self.stopped() {
                                    return;
                                }
                                if parsers
                                    .iter_mut()
                                    .flatten()
                                    .any(|parser| !self.line(parser, line, None, 0))
                                {
                                    parsers = languages
                                        .map(|s| s.map(|s| HighlightLines::new(s, self.theme)));
                                }
                            }
                        } else {
                            parsers =
                                languages.map(|s| s.map(|s| HighlightLines::new(s, self.theme)));
                        }
                    }
                    consumed = before;
                    continue;
                }
                let sides = match row.as_bytes().first() {
                    Some(b'-') if remaining[0] > 0 => [true, false],
                    Some(b'+') if remaining[1] > 0 => [false, true],
                    Some(b' ') if !remaining.contains(&0) => [true, true],
                    Some(b'\\') => continue,
                    _ => {
                        remaining = [0; 2];
                        continue;
                    }
                };
                for side in 0..2 {
                    if !sides[side] {
                        continue;
                    }
                    remaining[side] -= 1;
                    consumed[side] = consumed[side].saturating_add(1);
                    if let Some(parser) = &mut parsers[side]
                        && !self.line(parser, &row[1..], Some(Key::Row(key)), 0)
                    {
                        parsers[side] = languages[side].map(|s| HighlightLines::new(s, self.theme));
                    }
                }
            }
        }
    }
}
