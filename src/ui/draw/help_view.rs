//! A topic list and a width-aware keyboard and command reference.
use super::*;
use crate::ui::help::Topic;
use unicode_width::UnicodeWidthChar;

fn wrap(mut text: &str, width: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    while text.width() > width {
        let mut used = 0;
        let mut space = None;
        let mut end = text.len();
        for (i, c) in text.char_indices() {
            if c == ' ' && i > 0 {
                space = Some(i);
            }
            used += c.width().unwrap_or(0);
            if used > width {
                end = space.unwrap_or(i);
                break;
            }
        }
        parts.push(&text[..end]);
        text = text[end..].trim_start();
    }
    parts.push(text);
    parts
}

fn section(name: &str, entries: &[(&str, &str)], width: usize, p: &Palette) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let heading = name.to_uppercase();
    for text in wrap(&heading, width) {
        let rule = "─".repeat(width.saturating_sub(text.width() + 2));
        lines.push(Line::from(vec![
            Span::styled(text.to_owned(), bold(p.accent)),
            Span::styled(
                if rule.is_empty() {
                    rule
                } else {
                    format!("  {rule}")
                },
                style(p.select),
            ),
        ]));
    }
    let limit = (width / 2).min(46);
    let col = entries
        .iter()
        .map(|(key, _)| key.width() + 4)
        .filter(|&w| w <= limit)
        .max()
        .unwrap_or(4)
        .max(12);
    for &(key, description) in entries {
        let command = key.starts_with([':', '-']);
        let key_style = if command {
            style(p.good)
        } else {
            bold(p.fg).bg(p.select)
        };
        let wide = key.width() + 4 > col;
        let indent = if wide { 2 } else { col };
        if wide {
            for part in wrap(key, width - 2) {
                lines.push(Line::from(Span::styled(format!(" {part} "), key_style)));
            }
        }
        for (n, text) in wrap(description, width - indent).into_iter().enumerate() {
            let mut line = Vec::new();
            if n == 0 && !wide {
                line.push(Span::styled(format!(" {key} "), key_style));
                line.push(Span::raw(" ".repeat(indent - key.width() - 2)));
            } else {
                line.push(Span::raw(" ".repeat(indent)));
            }
            line.push(Span::styled(
                text.to_owned(),
                style(if wide { p.muted } else { p.fg }),
            ));
            lines.push(Line::from(line));
        }
    }
    lines
}

impl App {
    fn help_lines(
        &self,
        topic: Topic,
        query: &str,
        width: usize,
        p: &Palette,
    ) -> Vec<Line<'static>> {
        let query = query.trim();
        let needle = query.to_lowercase();
        let exact_key = if query.chars().count() == 1 {
            Some(query.to_owned())
        } else {
            needle
                .strip_prefix("shift+")
                .filter(|key| key.len() == 1)
                .map(str::to_uppercase)
        };
        let two = width >= 88 && needle.is_empty();
        let column = if two { (width - 5) / 2 } else { width };
        let mut groups = Vec::new();
        for t in Topic::ALL {
            if needle.is_empty() && topic != t {
                continue;
            }
            for &(heading, items) in t.sections() {
                let name = if needle.is_empty() {
                    heading.to_owned()
                } else {
                    format!("{} · {heading}", t.label().1)
                };
                let found: Vec<_> = items
                    .iter()
                    .copied()
                    .filter(|(k, d)| {
                        if needle.is_empty() {
                            return true;
                        }
                        if let Some(key) = &exact_key {
                            return k.split(" / ").any(|part| part == key);
                        }
                        let haystack = format!("{name} {k} {d}").to_lowercase();
                        needle
                            .split_whitespace()
                            .all(|word| haystack.contains(word))
                    })
                    .collect();
                if !found.is_empty() {
                    groups.push(section(&name, &found, column, p));
                }
            }
        }
        if topic == Topic::Settings && needle.is_empty() {
            let root = plain(&self.ws.repo.root.to_string_lossy());
            let common = plain(&self.ws.repo.common.to_string_lossy());
            groups.push(section(
                "Current repository",
                &[("Root", &root), ("Git dir", &common)],
                column,
                p,
            ));
        }
        if groups.is_empty() {
            return vec![
                Line::from(Span::styled(
                    "No matching shortcuts or commands",
                    bold(p.fg),
                )),
                Line::from(Span::styled(
                    "Try a key or a word like commit.",
                    style(p.muted),
                )),
            ];
        }
        let mut rows = Vec::new();
        for band in groups.chunks(if two { 2 } else { 1 }) {
            if !rows.is_empty() {
                rows.push(Line::default());
            }
            let height = band.iter().map(Vec::len).max().unwrap_or(0);
            for i in 0..height {
                let mut line = band[0].get(i).cloned().unwrap_or_default();
                if let Some(right) = band.get(1).and_then(|b| b.get(i)) {
                    line.spans.push(Span::raw(
                        " ".repeat(column.saturating_sub(line.width()) + 5),
                    ));
                    line.spans.extend(right.spans.iter().cloned());
                }
                rows.push(line);
            }
        }
        rows
    }

    fn help_topics(&mut self, frame: &mut Frame, area: Rect, topic: Topic, p: &Palette) {
        frame.render_widget(Block::default().style(style(p.fg).bg(p.panel)), area);
        frame.render_widget(
            Paragraph::new(format!("  {}Help", self.icon("  "))).style(bold(p.accent)),
            row(area, 0),
        );
        let roomy = area.height >= 21;
        let capacity = usize::from(area.height.saturating_sub(2));
        let first = self
            .place
            .list_scroll
            .position(topic.index(), Topic::ALL.len(), capacity);
        let mut y = 2;
        for t in Topic::ALL.into_iter().skip(first).take(capacity) {
            if roomy {
                let category = match t {
                    Topic::Start => Some("ESSENTIALS"),
                    Topic::Branches => Some("WORKFLOWS"),
                    Topic::Tools => Some("REFERENCE"),
                    _ => None,
                };
                if let Some(label) = category {
                    y += u16::from(y != 2);
                    frame.render_widget(
                        Paragraph::new(format!("  {label}")).style(bold(p.muted)),
                        row(area, y),
                    );
                    y += 1;
                }
            }
            let (icon, title) = t.label();
            let active = t == topic
                && self.place.filter.is_empty()
                && !self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.mode == Mode::Find && !e.text.is_empty());
            let marker = if active { "▌ " } else { "  " };
            let paint = if active {
                bold(p.accent).bg(p.select)
            } else {
                style(p.fg).bg(p.panel)
            };
            let rect = row(area, y);
            frame.render_widget(
                Paragraph::new(format!("{marker}{} {title}", self.icon(icon))).style(paint),
                rect,
            );
            self.areas.buttons.push((rect, Action::Help(t)));
            y += 1;
        }
        let topics = Rect::new(area.x, area.y + 2, area.width - 1, capacity as u16);
        self.areas.scrollbar(
            frame,
            p,
            ScrollPane::Topics,
            topics,
            first,
            Topic::ALL.len(),
        );
    }

    pub(super) fn draw_help(&mut self, frame: &mut Frame, area: Rect, p: &Palette, topic: Topic) {
        let sidebar = if area.width >= 83 && area.height >= 9 {
            25
        } else {
            0
        };
        let content = Rect::new(sidebar, area.y, area.width - sidebar, area.height - 1);
        if sidebar != 0 {
            self.help_topics(
                frame,
                Rect::new(0, area.y, sidebar, content.height),
                topic,
                p,
            );
        }
        let pad = if content.width >= 56 { 3 } else { 1 };
        let x = content.x + pad;
        let w = content.width - 2 * pad;
        let search = self.editor.as_ref().filter(|e| e.mode == Mode::Find);
        let query = search.map_or(self.place.filter.as_str(), |e| e.text.as_str());
        let filtering = search.is_some() || !query.is_empty();
        let head = Rect::new(x, content.y, w, 1);
        let (icon, title) = topic.label();
        if filtering {
            let prompt = if search.is_some() { " / " } else { " Find " };
            let value = if let Some(e) = search {
                format!("{}▏{}", &e.text[..e.cursor], &e.text[e.cursor..])
            } else {
                query.to_owned()
            };
            let value = desktop::clipped(&value, usize::from(w).saturating_sub(prompt.width() + 1));
            let line = Line::from(vec![
                Span::styled(prompt, bold(p.bg).bg(p.accent)),
                Span::styled(format!(" {value}"), bold(p.fg)),
            ]);
            frame.render_widget(Paragraph::new(line).style(style(p.fg).bg(p.select)), head);
            self.areas.buttons.push((head, Action::Filter));
        } else {
            let mut label = vec![Span::styled(format!("{title} ▾"), bold(p.fg))];
            if w >= 60 {
                label.insert(
                    0,
                    Span::styled(format!("{} ", self.icon(icon)), bold(p.accent)),
                );
                label.push(Span::styled(
                    format!("   {:02} / {}", topic.index() + 1, Topic::ALL.len()),
                    style(p.muted),
                ));
            }
            self.areas.buttons.push((
                Rect::new(x, head.y, title.width() as u16 + 5, 1),
                Action::Context,
            ));
            frame.render_widget(Paragraph::new(Line::from(label)), head);
        }
        let rows = self.help_lines(topic, query, usize::from(w), p);
        let gap = if content.height >= 9 { 2 } else { 1 };
        let body = Rect::new(x, content.y + gap, w, content.height - gap);
        let max = rows.len().saturating_sub(usize::from(body.height));
        let top = if search.is_some() {
            0
        } else {
            self.place.top.min(max)
        };
        if search.is_none() {
            self.place.top = top;
        }
        self.areas.detail = body;
        self.areas
            .scrollbar(frame, p, ScrollPane::Detail, body, top, rows.len());
        frame.render_widget(Paragraph::new(rows).scroll((top as u16, 0)), body);
        let footer = if search.is_some() {
            "  Enter  Show results    Esc  Cancel"
        } else if filtering {
            "  ↑↓ Scroll   / Edit   Esc Clear"
        } else if area.width < 88 {
            " ←→ Topic  t List  / Search  Esc Back"
        } else {
            "  ← →  Topics    t  Contents    ↑ ↓  Scroll    /  Search all    Esc or Ctrl+O  Back"
        };
        let hint = if self.notice.is_empty() {
            self.areas.shortcuts(row(area, area.height - 1), footer);
            footer.to_owned()
        } else {
            format!("  {}", plain(&self.notice))
        };
        frame.render_widget(
            Paragraph::new(hint).style(style(p.muted).bg(p.panel)),
            row(area, area.height - 1),
        );
        if !filtering {
            let search_width = if w >= 56 { 17 } else { 8 };
            let start = head.right() - search_width;
            let paint = bold(p.accent).bg(p.panel);
            self.button(
                frame,
                Rect::new(start, head.y, search_width, 1),
                if w >= 56 { "/  Search help" } else { "/ Find" },
                paint,
                Action::Filter,
            );
            for (shift, next, label) in [(8, false, "‹"), (4, true, "›")] {
                self.button(
                    frame,
                    Rect::new(start - shift, head.y, 3, 1),
                    label,
                    paint,
                    Action::Help(topic.adjacent(next)),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{isolated_ui_test, screen};

    #[test]
    fn topics_fit_and_search_across_views() -> Result<()> {
        if !isolated_ui_test("ui::draw::help_view::tests::topics_fit_and_search_across_views")? {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        forkrock::repository::output(tmp.path(), &["init", "--template=", "-b", "local"])?;
        let mut app = App::open(Workspace::open(Repo::discover(tmp.path())?)?)?;
        let p = Palette::new(Theme::default());
        for topic in Topic::ALL {
            app.help_topic(topic);
            for width in [38, 52, 87, 88, 100, 150] {
                for line in app.help_lines(topic, "", width, &p) {
                    assert!(
                        line.width() <= width,
                        "{} at {width}: {line:?}",
                        topic.label().1
                    );
                }
            }
            for (w, h) in [(40, 10), (84, 18), (120, 25), (180, 42)] {
                app.icons = w >= 100;
                app.profile.light = h <= 18;
                let view = screen(&mut app, w, h)?;
                assert!(view.contains(topic.label().1));
                assert!(view.contains(&topic.sections()[0].0.to_uppercase()));
            }
        }
        assert_eq!(app.back.len(), 1);
        for query in ["copy path", "Shift+Y", "Y"] {
            app.place.filter = query.into();
            let view = screen(&mut app, 95, 25)?;
            assert!(view.contains("Copy the relative file path"));
            assert!(!view.contains("Review file changes"));
        }
        for query in ["n", "N", "Shift+N"] {
            app.place.filter = query.into();
            assert!(screen(&mut app, 95, 25)?.contains("Next or previous match"));
        }
        app.place.filter = "no such shortcut".into();
        assert!(screen(&mut app, 40, 10)?.contains("No matching shortcuts"));
        app.help_key(KeyCode::Esc)?;
        app.help_key(KeyCode::Right)?;
        assert_eq!(app.place.help, Some(Topic::Start));
        app.restore(true)?;
        assert!(app.place.help.is_none());
        Ok(())
    }

    #[test]
    fn wraps_paths_and_words_by_display_width() {
        let path = "工具/папка/README.md";
        let lines = wrap(path, 7);
        assert!(lines.iter().all(|line| line.width() <= 7));
        assert_eq!(lines.concat(), path);
        assert_eq!(
            wrap("Open a browser link", 9),
            ["Open a", "browser", "link"]
        );
    }
}
