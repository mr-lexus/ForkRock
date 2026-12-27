//! Both the saved draft and the editor use offsets into the original Git text.
//! Neither wrapping nor the visual divider changes the message.
use super::*;
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

impl App {
    pub(in crate::ui::draw) fn commit_height(&self, list: Rect, editing: bool) -> u16 {
        let text = if editing {
            self.editor.as_ref().map(|e| e.text.as_str())
        } else {
            self.profile.draft.get(&self.draft_key).map(String::as_str)
        };
        let subject = text
            .unwrap_or_default()
            .split('\n')
            .next()
            .unwrap_or_default();
        let columns = usize::from(list.width.saturating_sub(4).max(1));
        let extra = subject.width().saturating_sub(1) / columns;
        // Keep at least two file rows and reserve one more row for the author when editing.
        let base = (list.height / 3 + 2).clamp(6, 12) + u16::from(editing);
        (base + extra.min(usize::from(list.height / 2)) as u16)
            .min(list.height / 2 + 2)
            .min(list.height - 4)
    }
}

#[derive(Default)]
pub(in crate::ui) struct Draft {
    field: Rect,
    rows: Vec<(usize, Range<usize>)>,
    divider: usize,
    cursor: Option<usize>,
    first: usize,
}

fn cells(c: char) -> usize {
    if c == '\t' { 4 } else { c.width().unwrap_or(0) }
}

fn display(text: &str) -> String {
    clean(text).replace('\t', "    ")
}

impl Draft {
    fn layout(field: Rect, text: &str, cursor: Option<usize>) -> Self {
        // Reserve a left inset and a cell for the caret, also in the preview.
        let mut rows = wrap_rows(text, usize::from(field.width.saturating_sub(2).max(1)));
        let divider = rows.partition_point(|(start, _)| *start == 0);
        let mut cursor = cursor.map(|at| rows.partition_point(|(_, r)| r.start <= at) - 1);
        // Replace a real blank second line, or add a purely visual rule for an
        // empty draft or an existing message without the usual blank line.
        if rows.get(divider).is_none_or(|(_, r)| !r.is_empty()) {
            let end = rows[divider - 1].1.end;
            rows.insert(divider, (end, end..end));
            if let Some(i) = &mut cursor
                && *i >= divider
            {
                *i += 1;
            }
        }
        let first = (cursor.unwrap_or_default() + 1).saturating_sub(usize::from(field.height));
        Self {
            field,
            rows,
            divider,
            cursor,
            first,
        }
    }

    pub(super) fn draw(
        frame: &mut Frame,
        field: Rect,
        p: &Palette,
        text: &str,
        editor: Option<&Editor>,
    ) -> Self {
        let view = Self::layout(field, text, editor.map(|e| e.cursor));
        for y in 0..field.height {
            let i = view.first + usize::from(y);
            let current = view.cursor == Some(i);
            if i == view.divider {
                let caret = if current { "▏" } else { "─" };
                let rule = "─".repeat(usize::from(field.width - 2));
                frame.render_widget(
                    Paragraph::new(format!("├─{caret}{rule}┤")).style(style(if current {
                        p.accent
                    } else {
                        p.muted
                    })),
                    Rect::new(field.x - 1, field.y + y, field.width + 2, 1),
                );
                continue;
            }
            let mut value = String::new();
            if let Some((_, range)) = view.rows.get(i) {
                let line = &text[range.clone()];
                if let Some(e) = editor.filter(|_| current) {
                    let (left, right) = line.split_at(e.cursor - range.start);
                    value = format!("{}▏{}", display(left), display(right));
                } else {
                    value = display(line);
                }
            }
            let hint = value.is_empty() || value == "▏";
            if hint && i == 0 {
                value.push_str("Summary");
            } else if hint && i == view.divider + 1 && view.rows.len() <= i + 1 {
                value.push_str(match field.width {
                    0..=12 => "Details",
                    13..=23 => "Description",
                    _ => "Description (optional)",
                });
            }
            let bg = if current || editor.is_some_and(|e| e.select_all) {
                p.select
            } else {
                p.panel
            };
            let paint = if hint {
                style(p.muted)
            } else if i < view.divider {
                bold(p.fg)
            } else {
                style(p.fg)
            };
            frame.render_widget(
                Paragraph::new(format!(" {value}")).style(paint.bg(bg)),
                row(field, y),
            );
        }
        view
    }

    pub(in crate::ui) fn active(&self) -> bool {
        self.cursor.is_some()
    }

    fn point(&self, editor: &mut Editor, index: usize, mut column: usize) {
        let (start, range) = &self.rows[index];
        let line = &editor.text[range.clone()];
        let wraps = self
            .rows
            .get(index + 1)
            .is_some_and(|(next, _)| next == start);
        editor.cursor = range.start;
        for (i, c) in line.char_indices() {
            let width = cells(c);
            if column < width || (wraps && i + c.len_utf8() == line.len()) {
                break;
            }
            column -= width;
            editor.cursor += c.len_utf8();
        }
    }

    pub(in crate::ui) fn vertical(&self, editor: &mut Editor, down: bool) {
        let Some(i) = self.cursor else { return };
        editor.select_all = false;
        let delta = if down { 1 } else { -1 };
        let mut target = i.saturating_add_signed(delta);
        if target == self.divider {
            target = target.saturating_add_signed(delta);
        }
        if target < self.rows.len() && target != i {
            let col = editor.text[self.rows[i].1.start..editor.cursor]
                .chars()
                .map(cells)
                .sum();
            self.point(editor, target, col);
        }
    }

    pub(in crate::ui) fn click(&self, editor: &mut Editor, pos: Position) {
        if !self.field.contains(pos) {
            return;
        }
        let index = self.first + usize::from(pos.y - self.field.y);
        if index == self.divider {
            return;
        }
        editor.select_all = false;
        if index >= self.rows.len() {
            // Clicking an empty description creates the standard Git separator.
            if self.rows.len() == self.divider + 1 {
                if !editor.text.ends_with('\n') {
                    editor.text.push('\n');
                }
                editor.text.push('\n');
            }
            editor.cursor = editor.text.len();
            return;
        }
        let mut col = usize::from(pos.x.saturating_sub(self.field.x + 1));
        if self.cursor == Some(index) {
            let left = &editor.text[self.rows[index].1.start..editor.cursor];
            if col > left.chars().map(cells).sum::<usize>() {
                col -= 1;
            }
        }
        self.point(editor, index, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str) -> Editor {
        Editor {
            mode: Mode::Draft,
            cursor: text.len(),
            text: text.into(),
            select_all: false,
            choice: 0,
            choice_scroll: ListScroll::default(),
        }
    }

    #[test]
    fn wrapped_rows_keep_utf8_offsets_and_display_columns() {
        let text = "火猫абXY\n\nbody";
        let mut e = editor(text);
        let field = Rect::new(1, 4, 8, 6);
        let view = Draft::layout(field, text, None);
        assert_eq!(view.divider, 2);
        view.click(&mut e, Position::new(4, 4));
        assert_eq!(e.cursor, "火".len());
        view.click(&mut e, Position::new(3, 5));
        assert_eq!(&e.text[e.cursor..], "Y\n\nbody");
        Draft::layout(field, text, Some(e.cursor)).vertical(&mut e, true);
        assert_eq!(&e.text[e.cursor..], "ody");
        Draft::layout(field, text, Some(e.cursor)).vertical(&mut e, false);
        assert_eq!(&e.text[e.cursor..], "Y\n\nbody");
        assert_eq!(e.text, text);
        let resized = Draft::layout(Rect::new(1, 4, 30, 3), text, Some(e.cursor));
        assert_eq!(resized.cursor, Some(0));
        assert_eq!(resized.divider, 1);
    }

    #[test]
    fn divider_is_visual_and_description_click_inserts_only_missing_newlines() {
        let field = Rect::new(1, 1, 28, 4);
        for text in ["title", "title\n", "title\n\n"] {
            let mut e = editor(text);
            let view = Draft::layout(field, text, Some(e.cursor));
            view.click(&mut e, Position::new(2, 2));
            assert_eq!(e.text, text);
            view.click(&mut e, Position::new(2, 3));
            e.insert("body");
            assert_eq!(e.text, "title\n\nbody");
        }
        let text = "title\nbody\n\nmore\nlast";
        let mut e = editor(text);
        let view = Draft::layout(field, text, Some(e.cursor));
        assert_eq!(view.first, 2);
        view.click(&mut e, Position::new(2, 1));
        assert_eq!(&e.text[e.cursor..], "body\n\nmore\nlast");
        assert_eq!(e.text, text);
    }
}
