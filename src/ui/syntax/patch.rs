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
            for &(key, row) in &file[first..] {
                if self.stopped() {
                    return;
                }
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
                        && !self.line(parser, &row[1..], Some(key), 0)
                    {
                        parsers[side] = languages[side].map(|s| HighlightLines::new(s, self.theme));
                    }
                }
            }
        }
    }
}
