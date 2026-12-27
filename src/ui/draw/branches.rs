use super::*;
use crate::ui::branches::{Branch, BranchAction};

impl App {
    pub(super) fn compare_header(
        &mut self,
        frame: &mut Frame,
        body: &mut Rect,
        p: &Palette,
        c: &history::Comparison,
    ) {
        use crate::ui::compare::Compare::*;
        let w = body.width;
        let compact = w < 72;
        let height = if body.height >= 9 { 3 } else { 2 };
        let row = body.y;
        let picker = if compact { 8 } else { 16 };
        let half = (w - picker) / 2;
        let titles = if compact {
            ("Here", "There")
        } else {
            (c.current_name(), c.other_name())
        };
        let only = if compact { "" } else { "Only in " };
        for (x, width, title, count, action) in [
            (0, half, titles.0, c.left, Local),
            (half, w - picker - half, titles.1, c.right, Other),
        ] {
            self.button(
                frame,
                Rect::new(x, row, width - 1, 1),
                &format!("{only}{title} · {count}"),
                bold(p.accent).bg(p.select),
                Action::Compare(action),
            );
        }
        self.button(
            frame,
            Rect::new(w - picker, row, picker, 1),
            if compact {
                "Base ▾"
            } else {
                "Change base ▾"
            },
            bold(p.fg).bg(p.panel),
            Action::Compare(Choose),
        );
        let actions = if compact {
            vec![
                ("Files", Files),
                ("Direct", Direct),
                ("Preview", Forecast),
                ("More ▾", Menu),
            ]
        } else {
            vec![
                ("Our files", Files),
                ("Their files", IncomingFiles),
                ("Direct diff", Direct),
                ("Merge preview", Forecast),
                ("Actions ▾", Menu),
            ]
        };
        let width = w / actions.len() as u16;
        for (i, (label, action)) in actions.into_iter().enumerate() {
            self.button(
                frame,
                Rect::new(i as u16 * width, row + 1, width - 1, 1),
                label,
                style(p.fg).bg(p.panel),
                Action::Compare(action),
            );
        }
        if height == 3 && !c.bases.is_empty() && c.right > 0 && !c.branch.is_empty() {
            let mut labels = vec![
                ("Merge", "merge"),
                ("Squash", "squash"),
                ("Rebase", "rebase"),
            ];
            if c.left == 0 {
                labels.insert(0, ("FF only", "ff"));
            }
            let size = w / labels.len() as u16;
            for (i, (label, op)) in labels.into_iter().enumerate() {
                self.button(
                    frame,
                    Rect::new(i as u16 * size, row + 2, size - 1, 1),
                    label,
                    bold(p.bg).bg(p.accent),
                    Action::Compare(Integrate(op)),
                );
            }
        }
        body.y += height;
        body.height -= height;
    }

    pub(super) fn branch_header(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let size = if area.width >= 37 { 12 } else { 5 };
        self.button(
            frame,
            Rect::new(area.right() - size - 1, area.y, size, 1),
            if size > 5 { "+ New branch" } else { "+ New" },
            bold(p.bg).bg(p.accent),
            Action::Branch(BranchAction::New),
        );
    }

    pub(super) fn draw_branch(
        &self,
        frame: &mut Frame,
        area: Rect,
        p: &Palette,
        item: &Row,
        b: &Branch,
        selected: bool,
    ) {
        let group = if area.width >= 32 {
            format!("{:7}", item.key)
        } else if item.key == "Current" {
            "*".into()
        } else if b.local() {
            " ".into()
        } else {
            "R".into()
        };
        let icon = if b.local() { "" } else { "" };
        let hint = if item.hint == "local" && area.width < 40 {
            String::new()
        } else {
            item.hint.clone()
        };
        let name = plain(&item.title);
        let suffix = if hint.is_empty() {
            String::new()
        } else {
            format!(" {hint} ")
        };
        let prefix = format!(
            "{}{} {} ",
            if selected { "›" } else { " " },
            group,
            self.icon(icon)
        );
        let available = usize::from(area.width).saturating_sub(prefix.width() + suffix.width());
        let title = if name.width() > available {
            format!("…{}", crop_right(&name, available.saturating_sub(1)))
        } else {
            name
        };
        let pad = available.saturating_sub(title.width());
        let colour = if item.key == "Current" {
            p.accent
        } else if b.local() {
            p.fg
        } else {
            p.muted
        };
        let line = Line::from(vec![
            Span::styled(prefix, style(if selected { p.accent } else { p.muted })),
            Span::styled(title, if selected { bold(p.fg) } else { style(colour) }),
            Span::raw(" ".repeat(pad)),
            Span::styled(
                suffix,
                style(if hint == "gone" {
                    p.bad
                } else if hint.contains('↑') {
                    p.good
                } else {
                    p.accent
                }),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(line).style(style(p.fg).bg(if selected { p.select } else { p.bg })),
            area,
        );
    }

    pub(super) fn branch_panel(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let Some(Target::Branch(b)) = self.target() else {
            return;
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(style(if self.place.focus { p.accent } else { p.muted }))
            .title(Span::styled(
                format!(" {} ", plain(&b.reference)),
                bold(p.fg),
            ));
        let inner = block.inner(area);
        self.areas.detail = inner;
        frame.render_widget(block, area);
        let mut details = Vec::new();
        let mut info = |label: &str, value: String| {
            details.push(Line::from(vec![
                Span::styled(format!(" {label:<10}"), style(p.muted)),
                Span::styled(plain(&value), style(p.fg)),
            ]));
        };
        info("Latest", format!("{} · {}", short_id(&b.oid), b.date));
        info("Message", b.subject.clone());
        if b.local() {
            info(
                "Tracking",
                if b.upstream.is_empty() {
                    "No upstream".to_string()
                } else if b.tracking.is_empty() {
                    format!("{}  ·  in sync", b.upstream)
                } else {
                    format!("{}  ·  {}", b.upstream, b.tracking)
                },
            );
            if let Some(tree) = self.ws.members.iter().find(|t| t.branch == b.name()) {
                info("Worktree", tree.path.display().to_string());
            }
        }
        let items = self.branch_items(&b);
        let columns = if inner.width >= 58 { 2 } else { 1 };
        let width = (inner.width - 1) / columns as u16;
        let actions = details.len() + usize::from(inner.height >= 10);
        let spacing = if inner.height >= 15 { 2 } else { 1 };
        let total = actions + (items.len().div_ceil(columns) - 1) * spacing + 1;
        let height = usize::from(inner.height);
        let top = self.place.top.min(total.saturating_sub(height));
        self.place.top = top;
        self.areas
            .scrollbar(frame, p, ScrollPane::Detail, inner, top, total);
        for (i, line) in details.into_iter().skip(top).take(height).enumerate() {
            frame.render_widget(Paragraph::new(line), row(inner, i as u16));
        }
        for (n, (label, action)) in items.into_iter().enumerate() {
            let y = actions + n / columns * spacing;
            if y < top {
                continue;
            }
            if y >= top + height {
                break;
            }
            let x = inner.x + 1 + (n % columns) as u16 * width;
            self.button(
                frame,
                Rect::new(x, inner.y + (y - top) as u16, width - 1, 1),
                &label,
                if n == 0 {
                    bold(p.bg).bg(p.accent)
                } else {
                    style(p.fg).bg(p.select)
                },
                action,
            );
        }
    }
}
