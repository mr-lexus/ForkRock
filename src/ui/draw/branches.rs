use super::*;
use crate::ui::branches::{Branch, BranchAction};

impl App {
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
        let mut y = inner.y;
        let mut info = |label: &str, value: String| {
            if y >= inner.bottom() {
                return;
            }
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(format!(" {label:<10}"), style(p.muted)),
                    Span::styled(plain(&value), style(p.fg)),
                ])),
                Rect::new(inner.x, y, inner.width, 1),
            );
            y += 1;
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
        let columns = if inner.width >= 58 { 2u16 } else { 1 };
        let width = (inner.width - 1) / columns;
        if inner.height >= 10 {
            y += 1;
        }
        for (n, (label, action)) in items.into_iter().enumerate() {
            let col = n as u16 % columns;
            if y >= inner.bottom() {
                break;
            }
            self.button(
                frame,
                Rect::new(inner.x + 1 + col * width, y, width - 1, 1),
                &label,
                if n == 0 {
                    bold(p.bg).bg(p.accent)
                } else {
                    style(p.fg).bg(p.select)
                },
                action,
            );
            if col + 1 == columns {
                y += if inner.height >= 15 { 2 } else { 1 };
            }
        }
    }
}
