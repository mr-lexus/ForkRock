use super::*;

impl App {
    pub(super) fn draw_pick(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let picker = self.picker.as_mut().unwrap();
        let commits = &picker.commits;
        let selection = if commits.len() == 1 {
            short_id(&commits[0]).to_owned()
        } else {
            format!(
                "{} commits · {} → {}",
                commits.len(),
                short_id(&commits[0]),
                short_id(commits.last().unwrap())
            )
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" Cherry-pick ", bold(p.bg).bg(p.accent)),
                Span::styled(format!(" {selection}"), bold(p.fg)),
                Span::styled(
                    format!("   ·   Current branch  {}", plain(&self.ws.status.branch)),
                    style(p.muted),
                ),
            ]))
            .style(style(p.fg).bg(p.panel)),
            row(area, 0),
        );
        let h = area.height - 2;
        let w = area.width;
        let (left, right) = if w >= 78 {
            let n = (w / 3).clamp(26, 50);
            (Rect::new(0, 1, n, h), Rect::new(n, 1, w - n, h))
        } else {
            let n = (h / 3).clamp(4, 9);
            (Rect::new(0, 1, w, n), Rect::new(0, 1 + n, w, h - n))
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Target branch ")
            .border_style(style(p.accent));
        let list = block.inner(left);
        frame.render_widget(block, left);
        let filter = if picker.filter.is_empty() {
            " Type to filter…".to_owned()
        } else {
            format!(" {}▏", picker.filter)
        };
        frame.render_widget(
            Paragraph::new(filter).style(style(p.muted).bg(p.panel)),
            row(list, 0),
        );
        self.areas.menu = Rect::new(list.x, list.y + 1, list.width, list.height - 1);
        let rows = usize::from(self.areas.menu.height);
        let start = picker
            .list_scroll
            .position(picker.selected, picker.visible.len(), rows);
        self.areas.menu_first = start;
        self.areas.scrollbar(
            frame,
            p,
            ScrollPane::PickBranches,
            self.areas.menu,
            start,
            picker.visible.len(),
        );
        for (i, branch) in picker.visible.iter().enumerate().skip(start).take(rows) {
            let active = i == picker.selected;
            let name = plain(branch.name());
            let marker = if name == self.ws.status.branch {
                "*"
            } else {
                " "
            };
            let line = format!("{}{} {name}", if active { "›" } else { " " }, marker);
            let paint = if active {
                bold(p.bg).bg(p.accent)
            } else {
                style(p.fg)
            };
            frame.render_widget(
                Paragraph::new(line).style(paint),
                row(self.areas.menu, (i - start) as u16),
            );
        }
        let (verdict, color) = match &picker.result {
            Some(plan) if plan.conflict => (" Conflicts predicted ", p.bad),
            Some(_) => (" No conflicts predicted ", p.good),
            None => (" Preview ", p.muted),
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .title(Span::styled(verdict, bold(color)))
            .border_style(style(color));
        let detail = block.inner(right);
        self.areas.detail = detail;
        frame.render_widget(block, right);
        let text = &picker.text;
        picker.syntax.prepare(p.theme, || {
            syntax::Input::text(&self.ws.repo.root, &syntax::Source::Patch, text, true)
        });
        let lines = wrap_rows(text, detail.width as usize);
        let height = detail.height as usize;
        picker.scroll = picker.scroll.min(lines.len().saturating_sub(height));
        self.areas.scrollbar(
            frame,
            p,
            ScrollPane::PickPreview,
            detail,
            picker.scroll,
            lines.len(),
        );
        let end = (picker.scroll + height).min(lines.len());
        diff::Highlights::render_wrapped(
            frame,
            detail,
            p,
            text,
            &lines[picker.scroll..end],
            &picker.syntax.colors,
            false,
        );

        let y = area.bottom() - 1;
        let ok = Rect::new(w - 26, y, 12, 1);
        let cancel = Rect::new(w - 13, y, 13, 1);
        let enabled = picker.result.is_some();
        if enabled {
            self.areas.pick_ok = ok;
        }
        self.areas.pick_cancel = cancel;
        let keys = " ↑↓ Branch   PgUp/PgDn Preview   Ctrl+R Refresh";
        let line = Rect::new(0, y, w - 26, 1);
        self.areas.shortcuts(line, keys);
        frame.render_widget(Paragraph::new(keys).style(style(p.muted)), line);
        frame.render_widget(
            Paragraph::new(" Enter  OK ").style(if enabled {
                bold(p.bg).bg(p.accent)
            } else {
                style(p.muted).bg(p.panel)
            }),
            ok,
        );
        frame.render_widget(
            Paragraph::new(" Esc Cancel ").style(bold(p.fg).bg(p.select)),
            cancel,
        );
    }
}
