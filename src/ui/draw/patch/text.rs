//! Text gestures use code byte ranges, independently of Git line selection.
use super::*;
use std::sync::LazyLock;

// Each hit belongs to one visible part of a logical line. A split hit stores
// the original patch offset of the cell, not the shared screen row.
pub(in crate::ui::draw) struct TextHit {
    pub(super) area: Rect,
    pub(super) side: usize,
    pub(super) line: Content,
    pub(super) bytes: Range<usize>,
    pub(super) scroll: u16,
}

#[derive(Clone)]
struct Piece {
    line: Content,
    bytes: Range<usize>,
}

#[derive(Clone)]
struct Start {
    row: u16,
    piece: Piece,
    numbers: bool,
}

#[derive(Clone)]
pub(super) struct Selection {
    side: usize,
    start: Start,
    dragging: bool,
    pieces: Vec<Piece>,
}

impl Content {
    fn code(self, preview: &Preview) -> &str {
        match self {
            Self::Patch(i) => {
                let raw = &preview.lines[i];
                // Untracked changes have a synthetic '+' only in the renderer.
                if preview.source.is_patch() {
                    &raw[1..]
                } else {
                    raw
                }
            }
            Self::Context(id, i) => preview.view.gaps[id].line(i),
            Self::Bar(_) => unreachable!(),
        }
    }
}

fn width(s: &str) -> usize {
    s.split('\t').map(|part| part.width() + 4).sum::<usize>() - 4
}

// Match the terminal's graphemes, including combinations such as e + accent.
// Tabs occupy four cells but must still copy as a single byte.
fn at_column(text: &str, column: usize) -> Range<usize> {
    let mut x = 0;
    let mut byte = 0;
    for part in text.split('\t') {
        for g in Span::raw(part).styled_graphemes(Style::default()) {
            x += g.symbol.width();
            if column < x {
                return byte..byte + g.symbol.len();
            }
            byte += g.symbol.len();
        }
        if byte < text.len() {
            x += 4;
            if column < x {
                return byte..byte + 1;
            }
            byte += 1;
        }
    }
    text.len()..text.len()
}

impl TextHit {
    fn point(&self, preview: &Preview, x: u16) -> Piece {
        let text = &self.line.code(preview)[self.bytes.clone()];
        let x = x.min(self.area.right().saturating_sub(1));
        let col = usize::from(x.saturating_sub(self.area.x)) + usize::from(self.scroll);
        let range = at_column(text, col);
        Piece {
            line: self.line,
            bytes: self.bytes.start + range.start..self.bytes.start + range.end,
        }
    }

    pub(super) fn highlight(
        &self,
        frame: &mut Frame,
        p: &Palette,
        selection: &Selection,
        code: &str,
    ) {
        if self.side != selection.side {
            return;
        }
        let Some(piece) = selection.pieces.iter().find(|p| p.line == self.line) else {
            return;
        };
        let start = self.bytes.start.max(piece.bytes.start);
        let end = self.bytes.end.min(piece.bytes.end);
        if end <= start {
            return;
        }
        let offset = width(&code[self.bytes.start..start]);
        let x = |n: usize| {
            self.area.x
                + n.saturating_sub(self.scroll.into())
                    .min(self.area.width.into()) as u16
        };
        let left = x(offset);
        let right = x(offset + width(&code[start..end]));
        if right > left {
            frame.buffer_mut().set_style(
                Rect::new(left, self.area.y, right - left, 1),
                style(p.bg).bg(p.accent),
            );
        }
    }
}

impl PatchView {
    pub(in crate::ui) fn has_text_selection(&self) -> bool {
        self.text.as_ref().is_some_and(|s| !s.pieces.is_empty())
    }

    pub(in crate::ui) fn clear_text(&mut self) -> bool {
        let selected = self.has_text_selection();
        self.text = None;
        selected
    }

    pub(in crate::ui::draw) fn defer_numbers(&self) -> bool {
        self.text
            .as_ref()
            .is_some_and(|s| s.dragging && !s.start.numbers)
    }
}

impl Preview {
    pub(in crate::ui) fn selected_text(&self) -> Option<String> {
        let selection = self.view.text.as_deref()?;
        (!selection.pieces.is_empty()).then(|| {
            selection
                .pieces
                .iter()
                .map(|p| &p.line.code(self)[p.bytes.clone()])
                .collect::<Vec<_>>()
                .join("\n")
        })
    }
}

impl App {
    pub(in crate::ui) fn begin_text(&mut self, pos: Position) -> bool {
        self.preview.view.clear_text();
        let Some(hit) = self.areas.text_hits.iter().find(|h| h.area.contains(pos)) else {
            return false;
        };
        if self.preview.view.rows.is_none() {
            return false;
        }
        let start = Start {
            row: pos.y,
            piece: hit.point(&self.preview, pos.x),
            numbers: self.areas.show_numbers,
        };
        self.place.focus = true;
        self.place.anchor = None;
        if let Content::Patch(i) = start.piece.line {
            self.place.cursor = i;
        }
        self.preview.view.text = Some(Box::new(Selection {
            side: hit.side,
            start,
            dragging: true,
            pieces: vec![],
        }));
        true
    }

    pub(in crate::ui) fn double_click_text(&mut self) -> bool {
        static WORD: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\w+").unwrap());
        let Some(mut selection) = self.preview.view.text.take() else {
            return false;
        };
        let mut piece = selection.start.piece.clone();
        let code = piece.line.code(&self.preview);
        if let Some(word) = WORD
            .find_iter(code)
            .find(|m| m.range().contains(&piece.bytes.start))
        {
            piece.bytes = word.range();
        }
        if !piece.bytes.is_empty() {
            selection.pieces = vec![piece];
        }
        selection.dragging = false;
        self.preview.view.text = Some(selection);
        true
    }

    pub(in crate::ui) fn drag_text(&mut self, m: event::MouseEvent) -> bool {
        let Some(selection) = self.preview.view.text.as_mut() else {
            return false;
        };
        if !selection.dragging {
            return false;
        }
        if m.kind == MouseEventKind::Up(MouseButton::Left) {
            selection.dragging = false;
            return true;
        }
        if m.kind != MouseEventKind::Drag(MouseButton::Left) {
            return false;
        }
        self.last_click = None;
        let hits = &self.areas.text_hits;
        let Some(hit) = hits
            .iter()
            .find(|h| h.side == selection.side && h.area.y == m.row)
        else {
            return true;
        };
        let start = selection.start.clone();
        let side = selection.side;
        let end = hit.point(&self.preview, m.column);
        let (first, last) = if (start.row, start.piece.bytes.start) <= (m.row, end.bytes.start) {
            (&start.piece, &end)
        } else {
            (&end, &start.piece)
        };
        let mut pieces: Vec<Piece> = Vec::new();
        let rows = start.row.min(m.row)..=start.row.max(m.row);
        for h in hits
            .iter()
            .filter(|h| h.side == side && rows.contains(&h.area.y))
        {
            if let Some(piece) = pieces.last_mut().filter(|p| p.line == h.line) {
                piece.bytes.end = h.bytes.end;
            } else {
                pieces.push(Piece {
                    line: h.line,
                    bytes: h.bytes.clone(),
                });
            }
        }
        if pieces.first().is_some_and(|p| p.line == first.line)
            && pieces.last().is_some_and(|p| p.line == last.line)
        {
            pieces.first_mut().unwrap().bytes.start = first.bytes.start;
            pieces.last_mut().unwrap().bytes.end = last.bytes.end;
            if pieces.len() == 1 && pieces[0].bytes.is_empty() {
                pieces.clear();
            }
            self.preview.view.text.as_mut().unwrap().pieces = pieces;
        }
        true
    }
}
