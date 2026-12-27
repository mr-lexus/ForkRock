use super::*;
use crate::ui::{commit_files::HistoryAction, explorer::Panel};
use forkrock::history::Publication;

fn take_left(area: &mut Rect, width: u16) -> Rect {
    let slice = Rect::new(area.x, area.y, width, area.height);
    area.x += width;
    area.width -= width;
    slice
}

impl App {
    /// Paint the lists and metadata. The remaining rectangle uses the same
    /// diff renderer and selection hit testing as the Changes view.
    pub(super) fn draw_history(&mut self, frame: &mut Frame, mut area: Rect, p: &Palette) -> Rect {
        let w = area.width;
        let panel = self.history_panel();
        let pair = self.place.history.pair.is_some();
        let image_split =
            w >= 61 && panel != Panel::Commits && self.selected_path().is_some_and(image_path);
        let compact = (w < 98 && !image_split) || self.place.zoom;
        let files = self.history_has_files();
        let commits_visible =
            !pair && (panel == Panel::Commits || (!compact && (w >= 120 || !files)));
        let show_files = files && (!compact || panel == Panel::Files);
        let show_patch =
            panel == Panel::Patch || (!compact && (pair || !files || w >= 120 || !commits_visible));
        if commits_visible {
            let width = if compact {
                w
            } else {
                let max = if w >= 120 && files { w - 80 } else { w - 40 };
                ((u32::from(w) * u32::from(self.width()) / 100) as u16).clamp(24, max)
            };
            let list = take_left(&mut area, width);
            if !compact {
                self.areas.divider = Some(list.right());
            }
            self.commit_rows(frame, list, p);
        }
        if area.width == 0 {
            return Rect::default();
        }
        if files {
            self.commit_summary(frame, &mut area, p, !commits_visible);
            if show_files {
                let width = if show_patch {
                    let width = self.history_files_width(w, area.width);
                    self.areas.files_divider =
                        Rect::new(area.x + width - 1, area.y, 2, area.height);
                    width
                } else {
                    area.width
                };
                self.file_rows(frame, take_left(&mut area, width), p);
            }
        }
        if show_patch { area } else { Rect::default() }
    }

    fn commit_rows(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let count = self.rows.len();
        let active = self.history_panel() == Panel::Commits;
        let scope = plain(&self.place.caption());
        let caption = if self.place.graph {
            let label = format!(" {}Graph · {scope} · {count} ", self.icon(" "));
            if label.width() + 22 > usize::from(area.width) {
                format!(" Graph · {scope} ")
            } else {
                label
            }
        } else {
            format!(" {scope} · {count} ")
        };
        let title_width = caption.width();
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(style(if active { p.accent } else { p.muted }))
            .title(Span::styled(caption, bold(p.fg)));
        let inner = block.inner(area);
        self.areas.list = inner;
        frame.render_widget(block, area);
        if self.place.tab == Tab::Stashes && title_width + 8 <= usize::from(area.width) {
            self.button(
                frame,
                Rect::new(area.right() - 8, area.y, 7, 1),
                "New n",
                bold(p.accent).bg(p.select),
                Action::Input(Mode::StashAll, String::new()),
            );
        } else if title_width + 12 <= usize::from(area.width) {
            self.button(
                frame,
                Rect::new(area.right() - 10, area.y, 9, 1),
                if self.place.graph {
                    "List g"
                } else {
                    "Graph g"
                },
                style(p.accent).bg(p.panel),
                Action::Command("graph".into()),
            );
            if self.place.graph && title_width + 22 <= usize::from(area.width) {
                self.button(
                    frame,
                    Rect::new(area.right() - 20, area.y, 9, 1),
                    if self.place.query == "scope:all" {
                        "HEAD"
                    } else {
                        "All refs"
                    },
                    style(p.accent).bg(p.panel),
                    Action::History(HistoryAction::GraphScope),
                );
            }
        }
        if count == 0 {
            let text = if self.busy.is_some() {
                &self.loading_label()
            } else if self.place.tab == Tab::Stashes {
                " No stashes · n New"
            } else {
                " No matching commits"
            };
            frame.render_widget(Paragraph::new(text).style(style(p.muted)), inner);
            return;
        }
        let h = if inner.height >= 12 { 2 } else { 1 };
        let capacity = usize::from(inner.height / h);
        self.areas.list.height = (capacity as u16) * h;
        self.areas.commit_height = h;
        self.draw_list_scrollbar(frame, p);
        let top = self.areas.top;
        if self.place.graph {
            self.draw_graph(frame, p);
            return;
        }
        let selected = self.history_span();
        for (i, item) in self.rows.iter().enumerate().skip(top).take(capacity) {
            let Target::Commit(e) = &item.target else {
                continue;
            };
            let y = (i - top) as u16 * h;
            let bg = if selected.contains(&i) {
                p.select
            } else {
                p.bg
            };
            let (glyph, status, fg) = match e.publication {
                Some(Publication::Local) => ("↑ ", "Local", p.accent),
                Some(Publication::Published) => ("✓ ", "Published", p.good),
                None => (self.icon(" "), "", p.muted),
            };
            let marker = if i == self.place.item { "›" } else { " " };
            let line = Line::from(vec![
                Span::styled(marker, bold(p.accent)),
                Span::styled(glyph, style(fg)),
                Span::styled(
                    plain(&e.title),
                    if selected.contains(&i) {
                        bold(p.fg)
                    } else {
                        style(p.fg)
                    },
                ),
            ]);
            frame.render_widget(
                Paragraph::new(line).style(style(p.fg).bg(bg)),
                row(inner, y),
            );
            if h > 1 {
                let author = e.detail.split(" <").next().unwrap_or(&e.detail);
                let label = format!(" {}  {}  {}", short_id(&e.oid), status, plain(author));
                frame.render_widget(
                    Paragraph::new(label).style(style(p.muted).bg(bg)),
                    row(inner, y + 1),
                );
            }
        }
    }

    fn commit_summary(&mut self, frame: &mut Frame, area: &mut Rect, p: &Palette, back: bool) {
        let mut header = row(*area, 0);
        if back {
            self.button(
                frame,
                take_left(&mut header, 7),
                "‹ Back",
                bold(p.accent).bg(p.select),
                Action::History(HistoryAction::Previous),
            );
        }
        let oid = self.current_oid().unwrap_or_default();
        let mut title = if let Some(Target::Commit(e)) = self.target() {
            plain(&e.title)
        } else {
            String::new()
        };
        let mut meta = String::new();
        let mut counts = String::new();
        let mut parents = 0;
        if let Some(listing) = &self.listing {
            let view = &listing.view;
            parents = view.parents.len();
            title = plain(&view.message);
            if !view.author.is_empty() {
                let author = view.author.split(" <").next().unwrap_or_default();
                let date = view.date.get(..16).unwrap_or(&view.date).replace('T', " ");
                meta = format!(" {}   {date}   {}", short_id(&oid), plain(author));
            }
            let n = view.files.len();
            let label = if n == 1 { "file" } else { "files" };
            counts = format!(
                " {n} {label}   +{}  -{}",
                listing.additions, listing.deletions
            );
            if listing.binary > 0 {
                counts.push_str(&format!("   {} binary", listing.binary));
            }
        }
        if parents > 1 {
            let label = format!("P{}/{} ▾", self.place.history.parent + 1, parents);
            header.width -= 10;
            self.button(
                frame,
                Rect::new(header.right(), header.y, 10, 1),
                &label,
                bold(p.accent).bg(p.select),
                Action::History(HistoryAction::Parents),
            );
        }
        frame.render_widget(
            Paragraph::new(format!(" {title}")).style(bold(p.fg).bg(p.panel)),
            header,
        );
        let h = if area.height >= 9 && !meta.is_empty() {
            frame.render_widget(
                Paragraph::new(meta).style(style(p.muted).bg(p.panel)),
                row(*area, 1),
            );
            3
        } else {
            2
        };
        frame.render_widget(
            Paragraph::new(counts).style(style(p.accent)),
            row(*area, h - 1),
        );
        area.y += h;
        area.height -= h;
    }

    fn file_rows(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let selected = self.history_panel() == Panel::Files;
        let filter = &self.place.history.filter;
        let title = if filter.is_empty() {
            " Changed files ".to_owned()
        } else {
            format!(" Files / {} ", plain(filter))
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(style(if selected { p.accent } else { p.muted }))
            .title(Span::styled(title, bold(p.fg)));
        let inner = block.inner(area);
        self.areas.files = inner;
        frame.render_widget(block, area);
        self.button(
            frame,
            Rect::new(area.right() - 7, area.y, 6, 1),
            "Find /",
            style(p.accent).bg(p.panel),
            Action::History(HistoryAction::FilterFiles),
        );
        let Some(listing) = self.listing.as_ref() else {
            return;
        };
        let count = listing.visible.len();
        if count == 0 {
            let msg = if self.place.history.filter.is_empty() {
                " No changes"
            } else {
                " No matches"
            };
            frame.render_widget(Paragraph::new(msg).style(style(p.muted)), inner);
            return;
        }
        let history = &mut self.place.history;
        let top = history
            .files_scroll
            .position(history.file, count, usize::from(inner.height));
        self.areas.files_top = top;
        self.areas
            .scrollbar(frame, p, ScrollPane::Files, inner, top, count);
        for (pos, i) in listing
            .visible
            .iter()
            .enumerate()
            .skip(top)
            .take(inner.height as usize)
        {
            let file = &listing.view.files[*i];
            let on = pos == self.place.history.file;
            let marker = if on { "›" } else { " " };
            let fg = match file.status.as_str() {
                "A" => p.good,
                "D" => p.bad,
                _ => p.accent,
            };
            let path = if file.path == file.old_path {
                plain(&file.path)
            } else {
                format!("{} → {}", plain(&file.old_path), plain(&file.path))
            };
            let counts = file
                .lines
                .map_or_else(|| "binary".to_owned(), |(a, d)| format!("+{a} -{d}"));
            let line = Line::from(vec![
                Span::styled(format!("{marker}{} ", file.status), bold(fg)),
                Span::styled(self.icon(file_icon(&file.path)), style(p.muted)),
                Span::raw(format!(" {path}  ")),
                Span::styled(counts, style(p.muted)),
            ]);
            frame.render_widget(
                Paragraph::new(line).style(if on {
                    bold(p.fg).bg(p.select)
                } else {
                    style(p.fg)
                }),
                row(inner, (pos - top) as u16),
            );
        }
    }
}
