use super::*;
use ratatui::widgets::BorderType;

impl App {
    pub(super) fn draw_confirmation(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let Some(confirm) = &mut self.confirm else {
            return;
        };
        self.areas.scrollbars.clear();
        self.areas.shortcuts.clear();
        self.areas.buttons.clear();

        let copy = confirm.copies_text();
        let (title, accept) = if copy {
            (" Copy to clipboard ".into(), "Y Copy")
        } else if confirm.opens_project() {
            let label = if confirm.confirm_selected {
                "Enter/Y Open"
            } else {
                "Y Open"
            };
            (" Open project ".into(), label)
        } else {
            (
                format!(" Review action · {} ", plain(&confirm.args[0])),
                "Y Confirm",
            )
        };
        let message = &confirm.message;
        let resolve = confirm.args[0] == "resolve";
        let patch = !resolve && !copy && message.contains("\n@@ -");
        let width = message
            .lines()
            .map(UnicodeWidthStr::width)
            .max()
            .unwrap_or(0)
            .saturating_add(6)
            .clamp(60, 116)
            .min(usize::from(area.width - 4)) as u16;
        let inset = if width < 60 { 2 } else { 3 };
        let rows = wrap_rows(message, usize::from(width - 2 * inset));
        let pad = u16::from(area.height >= 14);
        let max_height = area.height - 2 - 2 * pad;
        let height = (rows.len() + usize::from(4 + pad)).min(usize::from(max_height)) as u16;
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let body = Rect::new(
            popup.x + inset,
            popup.y + 1 + pad,
            width - 2 * inset,
            height - 4 - pad,
        );
        self.areas.prompt = body;
        let count = usize::from(body.height);
        confirm.scroll = confirm.scroll.min(rows.len().saturating_sub(count));

        // Fade in the border without moving the content or the click targets.
        let level = confirm.pulse.map_or(0, |(_, level)| level);
        let accent = blend(p.accent, p.panel, level * 4);
        frame.buffer_mut().set_style(
            area,
            style(blend(p.muted, p.bg, 10))
                .bg(p.bg)
                .remove_modifier(Modifier::BOLD),
        );
        let mut block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(style(accent))
            .title(Span::styled(title, bold(accent)))
            .style(style(p.fg).bg(p.panel));
        let hint = "← → / Tab  Enter select";
        if width < 60 || rows.len() > count {
            let footer = match (width < 60, rows.len() > count) {
                (true, true) => " ← → / Tab  Enter  ↑↓ Scroll ",
                (true, false) => " ← → / Tab  Enter select ",
                _ => " ↑↓ Scroll ",
            };
            block = block.title_bottom(Line::styled(footer, style(p.muted)).centered());
        }
        frame.render_widget(Clear, popup);
        frame.render_widget(block, popup);

        self.areas.scrollbar(
            frame,
            p,
            ScrollPane::Confirmation,
            body,
            confirm.scroll,
            rows.len(),
        );
        let visible = &rows[confirm.scroll..confirm.scroll + count];
        confirm.syntax.prepare(p.theme, || {
            let source = if resolve {
                syntax::Source::File(confirm.args.get(1)?.clone(), 3)
            } else if patch {
                syntax::Source::Patch
            } else {
                return None;
            };
            syntax::Input::text(&self.ws.repo.root, &source, message, patch)
        });
        let colors = &confirm.syntax.colors;
        if patch {
            diff::Highlights::render_wrapped(frame, body, p, message, visible, colors, false);
        } else {
            let marks = diff::Highlights::default();
            let mut line = if colors.is_empty() {
                0
            } else {
                message[..visible[0].0].lines().count()
            };
            for (i, (start, range)) in visible.iter().enumerate() {
                if i > 0 && visible[i - 1].0 != *start {
                    line += 1;
                }
                // Plain lines do not include a patch marker.
                let text = marks.paint(
                    line,
                    &message[range.clone()],
                    range.start - start + 1,
                    p,
                    colors.runs(line, false),
                );
                let paint = if copy && *start == 0 {
                    style(p.muted)
                } else {
                    style(p.fg)
                };
                frame.render_widget(Paragraph::new(text).style(paint), row(body, i as u16));
            }
        }

        let y = popup.bottom() - 2;
        if width >= 60 {
            frame.render_widget(
                Paragraph::new(hint).style(style(p.muted)),
                Rect::new(body.x, y, body.width - 30, 1),
            );
        }
        let selected = confirm.confirm_selected;
        for (x, label, active, action) in [
            (body.right() - 30, "Esc Cancel", !selected, Action::Cancel),
            (body.right() - 14, accept, selected, Action::Confirm),
        ] {
            let paint = if active {
                bold(p.bg).bg(p.accent)
            } else {
                bold(p.fg).bg(p.select)
            };
            let marker = if active { "›" } else { " " };
            self.button(
                frame,
                Rect::new(x, y, 14, 1),
                &format!("{marker} {label}"),
                paint,
                action,
            );
        }
    }
}
