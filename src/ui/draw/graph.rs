//! Commit graph gutter and ref labels. The second row continues each live lane
//! through the metadata so the graph stays connected at both row heights.
use super::*;
use forkrock::history::{Entry, Publication, graph::GraphNode};

struct Gutter<'a> {
    first: usize,
    lanes: usize,
    step: usize,
    palette: &'a Palette,
}

impl Gutter<'_> {
    fn draw(&self, node: &GraphNode, below: bool) -> Vec<Span<'static>> {
        let mut spans = Vec::new();
        for col in 0..self.lanes {
            let i = self.first + col;
            let Some(cell) = node.cells.get(i) else {
                spans.push(Span::raw(" ".repeat(self.step)));
                continue;
            };
            let ch = if below { cell.below } else { cell.mark };
            let lane = if ch == '─' {
                cell.link.unwrap_or(i)
            } else {
                i
            };
            let color = self.palette.lane(lane);
            spans.push(Span::styled(ch.to_string(), style(color)));
            if !below
                && let Some(lane) = cell.link
                && col + 1 < self.lanes
            {
                spans.push(Span::styled(
                    "─".repeat(self.step - 1),
                    style(self.palette.lane(lane)),
                ));
            } else {
                spans.push(Span::raw(" ".repeat(self.step - 1)));
            }
        }
        let edge = if below {
            " "
        } else if node.lane < self.first {
            "‹"
        } else if node.lane >= self.first + self.lanes {
            "›"
        } else if self.first > 0 || node.overflow || node.cells.len() > self.lanes {
            "…"
        } else {
            " "
        };
        spans.push(Span::styled(edge, style(self.palette.lane(node.lane))));
        spans
    }
}

impl App {
    pub(super) fn draw_graph(&self, frame: &mut Frame, p: &Palette) {
        let area = self.areas.list;
        let h = self.areas.commit_height;
        let count = usize::from(area.height / h);
        let width = usize::from(area.width);
        let peak = self
            .rows
            .iter()
            .skip(self.areas.top)
            .take(count)
            .filter_map(|row| match &row.target {
                Target::Commit(e) => e.node.as_ref().map(|n| n.cells.len()),
                _ => None,
            })
            .max()
            .unwrap_or(1);
        let step = if width >= 46 && peak * 3 <= width / 3 {
            3
        } else {
            2
        };
        let lanes = peak.min((width / 3 / step).max(1)).max(1);
        // All visible rows share the same horizontal window. Panning one
        // row at a time would make unrelated lanes look connected.
        let selected = match &self.rows[self.place.item].target {
            Target::Commit(e) => e.node.as_ref().map_or(0, |node| node.lane),
            _ => 0,
        };
        let gutter = Gutter {
            first: selected.saturating_sub(lanes - 1),
            lanes,
            step,
            palette: p,
        };
        let room = width.saturating_sub(3 + gutter.lanes * step);
        let range = self.history_span();
        for (i, item) in self
            .rows
            .iter()
            .enumerate()
            .skip(self.areas.top)
            .take(count)
        {
            let Target::Commit(e) = &item.target else {
                continue;
            };
            let y = (i - self.areas.top) as u16 * h;
            let selected = range.contains(&i);
            let bg = if selected { p.select } else { p.bg };
            let marker = if i == self.place.item {
                "▌ "
            } else if selected {
                "▏ "
            } else {
                "  "
            };
            let mut title = vec![Span::styled(marker, style(p.accent))];
            let mut meta = title.clone();
            if let Some(node) = &e.node {
                title.extend(gutter.draw(node, false));
                self.graph_labels(&mut title, node, room, p);
                if h == 2 {
                    meta.extend(gutter.draw(node, true));
                    self.graph_meta(&mut meta, e, node, room, p);
                }
            } else {
                meta.push(Span::styled(plain(&e.detail), style(p.muted)));
            }
            title.push(Span::styled(
                plain(&e.title),
                if selected { bold(p.fg) } else { style(p.fg) },
            ));
            let paint = style(p.fg).bg(bg);
            let title = Line::from(title);
            let mut line = row(area, y);
            if title.width() > width {
                line.width -= 1;
                frame.render_widget(
                    Paragraph::new("…").style(style(p.muted).bg(bg)),
                    Rect::new(line.right(), line.y, 1, 1),
                );
            }
            frame.render_widget(Paragraph::new(title).style(paint), line);
            if h == 2 {
                frame.render_widget(
                    Paragraph::new(Line::from(meta)).style(paint),
                    row(area, y + 1),
                );
            }
        }
    }

    fn graph_labels(
        &self,
        spans: &mut Vec<Span<'static>>,
        node: &GraphNode,
        room: usize,
        p: &Palette,
    ) {
        let mut budget = room.saturating_sub(12).min(room * 3 / 5);
        if node.hidden > 0 {
            let gap = format!("⋮{} ", node.hidden);
            budget = budget.saturating_sub(gap.width());
            spans.push(Span::styled(gap, style(p.muted)));
        }
        for reference in node.refs.split(", ").filter(|s| !s.is_empty()) {
            let (icon, name, color) = if let Some(head) = reference.strip_prefix("HEAD -> ") {
                (self.icon(" "), head, p.accent)
            } else if reference == "HEAD" {
                ("", reference, p.accent)
            } else if let Some(tag) = reference.strip_prefix("tag: ") {
                (if self.icons { " " } else { "#" }, tag, p.lane(6))
            } else {
                (self.icon(" "), reference, p.lane(node.lane))
            };
            if budget < icon.width() + 6 {
                break;
            }
            let name = desktop::clipped(name, budget - icon.width() - 3);
            let label = format!(" {icon}{name} ");
            budget = budget.saturating_sub(label.width() + 1);
            let paint = if reference == "HEAD" || reference.starts_with("HEAD -> ") {
                bold(p.bg).bg(color)
            } else {
                bold(color).bg(p.select)
            };
            spans.push(Span::styled(label, paint));
            spans.push(Span::raw(" "));
        }
    }

    fn graph_meta(
        &self,
        spans: &mut Vec<Span<'static>>,
        e: &Entry,
        node: &GraphNode,
        room: usize,
        p: &Palette,
    ) {
        let color = p.lane(node.lane);
        spans.push(Span::styled(short_id(&e.oid).to_owned(), style(color)));
        let mut left = room.saturating_sub(11);
        if left == 0 {
            return;
        }
        let merge = node.merge() && self.icons && left >= 9;
        let publication = e.publication.filter(|_| left >= 12);
        left -= 3 * (usize::from(merge) + usize::from(publication.is_some()));
        let date = !node.date.is_empty() && left >= 20;
        if date {
            left -= 12;
        }
        let author = desktop::clipped(&node.author, left);
        let padding = left.saturating_sub(author.width());
        spans.push(Span::styled(format!("  {author}"), style(p.muted)));
        spans.push(Span::raw(" ".repeat(padding)));
        if merge {
            spans.push(Span::styled("  ", style(color)));
        }
        if let Some(publication) = publication {
            let (label, fg) = match publication {
                Publication::Local => ("  ↑", p.accent),
                Publication::Published => ("  ✓", p.good),
            };
            spans.push(Span::styled(label, style(fg)));
        }
        if date {
            spans.push(Span::styled(format!("  {}", node.date), style(p.muted)));
        }
    }
}
