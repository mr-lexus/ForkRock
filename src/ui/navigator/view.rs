use super::*;
use ratatui::{
    Frame,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn tail(s: &str, width: usize) -> usize {
    let mut remaining = width;
    for (i, c) in s.char_indices().rev() {
        let w = c.width().unwrap_or(0);
        if w > remaining {
            return i + c.len_utf8();
        }
        remaining -= w;
    }
    0
}

fn clipped(s: &str, width: u16) -> String {
    if s.width() <= usize::from(width) {
        s.to_owned()
    } else {
        format!("…{}", &s[tail(s, usize::from(width.saturating_sub(1)))..])
    }
}

fn row(area: Rect, n: u16) -> Rect {
    Rect::new(area.x, area.y + n, area.width, 1)
}

impl Areas {
    fn button(
        &mut self,
        frame: &mut Frame,
        line: &mut Rect,
        title: &str,
        style: Style,
        action: Action,
    ) {
        let w = title.width() as u16;
        if w > line.width {
            return;
        }
        let rect = Rect { width: w, ..*line };
        self.buttons.push((rect, action));
        frame.render_widget(Paragraph::new(title).style(style), rect);
        let step = (w + 1).min(line.width);
        line.x += step;
        line.width -= step;
    }
}

impl Picker {
    pub(super) fn draw(&mut self, frame: &mut Frame, p: &Palette, add: bool) {
        self.drawn = Instant::now();
        let area = frame.area();
        let fg = Style::default().fg(p.fg).bg(p.bg);
        let muted = fg.fg(p.muted);
        let accent = fg.fg(p.accent).add_modifier(Modifier::BOLD);
        let primary = accent.fg(p.bg).bg(p.accent);
        let button = fg.bg(p.select);
        frame.render_widget(Block::default().style(fg), area);
        self.areas = Areas::default();
        if area.width < 36 || area.height < 9 {
            frame.render_widget(
                Paragraph::new("Enlarge terminal · Esc back").style(muted),
                area,
            );
            return;
        }
        let mut bar = row(area, 0);
        self.areas
            .button(frame, &mut bar, " ↑ Parent ", button, Action::Parent);
        self.areas
            .button(frame, &mut bar, " ~ Home ", button, Action::Home);
        self.areas.button(
            frame,
            &mut bar,
            if self.recursive {
                " F6 Folders "
            } else {
                " F6 Find Git "
            },
            if self.recursive { primary } else { button },
            Action::Find,
        );
        if bar.width >= 16 {
            let title = if add {
                "Add repository"
            } else {
                "Open repository"
            };
            frame.render_widget(Paragraph::new(title).right_aligned().style(accent), bar);
        }

        let dir = display(&self.dir);
        frame.render_widget(
            Paragraph::new(clipped(&dir, area.width)).style(accent),
            row(area, 1),
        );
        let input = Rect::new(2, 2, area.width - 3, 1);
        self.areas.input = input;
        frame.render_widget(Paragraph::new("› ").style(accent.bg(p.panel)), row(area, 2));
        let (before, after) = self.edit.text.split_at(self.edit.cursor);
        self.areas.first_byte = tail(before, usize::from(input.width - 1));
        let hint = if self.edit.text.is_empty() {
            "Filter folders or paste a path"
        } else if after.is_empty() {
            let name = self.edit.text.rsplit(is_separator).next().unwrap_or("");
            self.current()
                .and_then(|e| e.label.strip_prefix(name))
                .unwrap_or("")
        } else {
            ""
        };
        let text_style = if self.edit.select_all {
            button
        } else {
            fg.bg(p.panel)
        };
        let line = Line::from(vec![
            Span::styled(&before[self.areas.first_byte..], text_style),
            Span::styled("▏", accent.bg(p.panel)),
            Span::styled(after, text_style),
            Span::styled(hint, muted.bg(p.panel)),
        ]);
        frame.render_widget(Paragraph::new(line), input);

        let width = if area.width >= 78 {
            (u32::from(area.width) * 3 / 5) as u16
        } else {
            area.width
        };
        let body = Rect::new(0, 3, width, area.height - 5);
        let title = if self.recursive {
            "Git repositories"
        } else {
            "Folders"
        };
        let count = self.visible.len();
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(accent)
            .title(format!(" {title} · {count} "));
        let list = block.inner(body);
        self.areas.list = list;
        self.areas.top = self
            .selected
            .saturating_sub(usize::from(list.height) / 2)
            .min(count.saturating_sub(usize::from(list.height)));
        frame.render_widget(block, body);
        if count == 0 && self.scan.is_none() && self.message.is_empty() {
            frame.render_widget(Paragraph::new(" No matches").style(muted), list);
        }
        for (i, &id) in self
            .visible
            .iter()
            .enumerate()
            .skip(self.areas.top)
            .take(list.height as usize)
        {
            let item = &self.folders[id];
            let line = row(list, (i - self.areas.top) as u16);
            let selected = i == self.selected;
            let style = if selected {
                button.add_modifier(Modifier::BOLD)
            } else {
                fg
            };
            let name = if item.path == self.dir {
                ".  Current repository"
            } else {
                &item.label
            };
            let label = clipped(name, list.width - 10);
            frame.render_widget(Paragraph::new(format!(" {label}")).style(style), line);
            if item.git {
                frame.render_widget(
                    Paragraph::new(" git ").style(style.fg(p.good)),
                    Rect::new(line.right() - 8, line.y, 5, 1),
                );
            }
            frame.render_widget(
                Paragraph::new(" → ").style(style.fg(p.accent)),
                Rect::new(line.right() - 3, line.y, 3, 1),
            );
        }

        if area.width > width {
            let area = Rect::new(width, body.y, area.width - width, body.height);
            let block = Block::default()
                .borders(Borders::ALL)
                .title(" Preview ")
                .border_style(muted);
            let inner = block.inner(area);
            frame.render_widget(block, area);
            if let Some(folder) = self.current() {
                let label = clipped(&display(&folder.path), inner.width);
                frame.render_widget(Paragraph::new(label).style(accent), row(inner, 0));
                if self.contents.is_empty() && self.preview.is_none() && self.preview_due.is_none()
                {
                    frame
                        .render_widget(Paragraph::new(" Empty folder").style(muted), row(inner, 1));
                }
                for (i, line) in self
                    .contents
                    .iter()
                    .take(usize::from(inner.height - 1))
                    .enumerate()
                {
                    frame.render_widget(
                        Paragraph::new(line.as_str()).style(fg),
                        row(inner, i as u16 + 1),
                    );
                }
            }
        }

        let busy = self.scan.is_some() || self.checking.is_some();
        let mut hints = row(area, area.height - 2);
        if busy {
            let glyphs = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            let spin = glyphs[(self.started.elapsed().as_millis() / 120) as usize % glyphs.len()];
            let what = if self.checking.is_some() {
                "Checking Git root…"
            } else if self.recursive {
                "Searching subfolders…  Esc stop"
            } else {
                "Reading folders…"
            };
            frame.render_widget(
                Paragraph::new(format!(" {spin} {what}")).style(accent),
                hints,
            );
        } else if !self.message.is_empty() {
            frame.render_widget(
                Paragraph::new(format!(" {}", self.message)).style(fg.fg(p.bad)),
                hints,
            );
        } else {
            for (name, action) in [
                (" ↑ ", Action::Step(-1)),
                (" ↓ select ", Action::Step(1)),
                (" ← parent ", Action::Parent),
                (" → enter folder ", Action::Enter),
                (" Tab complete path ", Action::Complete),
            ] {
                self.areas.button(frame, &mut hints, name, muted, action);
            }
        }

        let mut bar = row(area, area.height - 1);
        let label = if self.current().is_some_and(|item| item.git) {
            if add { " Enter Add " } else { " Enter Open " }
        } else {
            " Enter Go "
        };
        self.areas
            .button(frame, &mut bar, label, primary, Action::Open);
        self.areas.button(
            frame,
            &mut bar,
            if self.recursive && self.scan.is_some() || self.checking.is_some() {
                " Esc Stop "
            } else {
                " Esc Back "
            },
            button,
            Action::Cancel,
        );
        self.areas.button(
            frame,
            &mut bar,
            if area.width >= 52 {
                " Tab Complete "
            } else {
                " Tab "
            },
            button,
            Action::Complete,
        );
        self.areas
            .button(frame, &mut bar, " → Enter folder ", button, Action::Enter);
    }
}
