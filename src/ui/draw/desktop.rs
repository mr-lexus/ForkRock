use super::*;
use fetch::FetchAction;
use menubar::Section;
use navigation::{Direction, Nav, Sync};

pub(in crate::ui) fn file_icon(path: &str) -> &'static str {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    match name.as_str() {
        ".gitignore" | ".gitattributes" | ".gitmodules" => "",
        "dockerfile" | "compose.yaml" | "docker-compose.yml" => "",
        "license" | "license.md" => "",
        "cargo.toml" | "cargo.lock" => "",
        "package.json" | "package-lock.json" => "",
        "makefile" | "cmakelists.txt" => "",
        _ => match name.rsplit('.').next().unwrap_or("") {
            "rs" => "",
            "md" | "mdx" => "",
            "py" | "pyi" => "",
            "js" | "mjs" | "cjs" => "",
            "ts" | "mts" => "",
            "jsx" | "tsx" => "",
            "vue" => "",
            "css" | "scss" => "",
            "html" | "htm" => "",
            "go" => "",
            "java" | "jar" => "",
            "rb" => "",
            "php" => "",
            "c" | "h" => "",
            "cpp" | "hpp" | "cc" => "",
            "cs" => "󰌛",
            "swift" => "",
            "kt" => "",
            "lua" => "",
            "sql" | "db" => "",
            "sh" | "fish" | "zsh" | "bash" | "ps1" | "bat" => "",
            "toml" | "ini" | "conf" | "cfg" | "env" => "",
            "json" | "jsonc" => "",
            "yml" | "yaml" => "",
            "lock" | "pem" | "key" => "",
            "svg" | "png" | "webp" | "jpeg" | "jpg" | "gif" | "ico" => "",
            "pdf" => "",
            "zip" | "tar" | "gz" | "xz" | "7z" => "",
            "txt" | "log" => "",
            _ => "",
        },
    }
}

fn clipped(s: &str, n: usize) -> String {
    let s = plain(s);
    if s.width() <= n {
        s
    } else {
        format!("…{}", crop_right(&s, n.saturating_sub(1)))
    }
}
impl App {
    pub(super) fn draw_composer(&mut self, frame: &mut Frame, body: Rect, p: &Palette) {
        let e = self.editor.as_ref().unwrap();
        let inline = body.width >= 98
            && body.height >= 16
            && self.areas.list.width >= 30
            && self.areas.divider.is_some();
        if !inline {
            self.areas
                .buttons
                .retain(|(_, action)| matches!(action, Action::Bar(_)));
            self.areas.list = Rect::default();
        }
        if body.height < 12 || body.width < 48 {
            frame.render_widget(Clear, body);
            frame.render_widget(
                Paragraph::new(
                    "Commit message · enlarge terminal to 48 × 16 to review or Esc to save draft",
                )
                .wrap(Wrap { trim: true }),
                body,
            );
            return;
        }
        let (edit, review) = if inline {
            let w = self.areas.list.width + 2;
            let h = 8;
            (
                Rect::new(0, body.bottom() - h, w, h),
                Rect::new(w, body.y, body.width - w, body.height),
            )
        } else if body.width >= 98 {
            let w = (body.width / 5 * 2).clamp(38, 68);
            (
                Rect::new(0, body.y, w, body.height),
                Rect::new(w, body.y, body.width - w, body.height),
            )
        } else {
            let h = (body.height / 2).clamp(6, 9);
            (
                Rect::new(0, body.bottom() - h, body.width, h),
                Rect::new(0, body.y, body.width, body.height - h),
            )
        };
        for rect in [edit, review] {
            frame.render_widget(Clear, rect);
            frame.render_widget(Block::default().style(style(p.fg).bg(p.bg)), rect);
        }
        let message = Block::default()
            .borders(Borders::ALL)
            .title(format!(" {}Commit message ", self.icon(" ")))
            .border_style(bold(p.accent));
        let inner = message.inner(edit);
        frame.render_widget(message, edit);
        let field = Rect::new(inner.x, inner.y, inner.width, inner.height - 2);
        self.areas.draft_field = field;
        let before = &e.text[..e.cursor];
        let start = before.matches('\n').count();
        let lines: Vec<_> = e.text.split('\n').collect();
        let first = offset(start, lines.len(), field.height as usize);
        self.areas.draft_first = first;
        let col = before.rsplit('\n').next().unwrap_or("").len();
        for i in 0..field.height {
            let n = i as usize + first;
            let line = lines.get(n).copied().unwrap_or("");
            let mut value = if n == start {
                let head = format!("{}▏", plain(&line[..col]));
                format!(
                    "{}{}",
                    crop_right(&head, field.width as usize - 2),
                    plain(&line[col..])
                )
            } else {
                plain(line)
            };
            let hint = value.is_empty() || value == "▏";
            if hint && n == 0 {
                value.push_str("Summary");
            }
            if hint && n == 2 && lines.len() <= 3 {
                value.push_str("Description (optional)");
            }
            frame.render_widget(
                Paragraph::new(format!(" {value}")).style(
                    (if n == 0 { bold(p.fg) } else { style(p.fg) })
                        .fg(if hint { p.muted } else { p.fg })
                        .bg(if e.select_all || n == start {
                            p.select
                        } else {
                            p.panel
                        }),
                ),
                row(field, i),
            );
        }
        let plan = self.composer.plan.as_ref();
        let brief = plan
            .map(|v| {
                format!(
                    "{} selected · {} left staged",
                    v.files.len(),
                    v.remaining.len()
                )
            })
            .unwrap_or_default();
        let info = if self.choices.index {
            "Git index"
        } else {
            "For commit"
        };
        let check = Block::default()
            .borders(Borders::ALL)
            .title(format!(" {}{info} · {brief} ", self.icon(" ")))
            .border_style(style(p.muted));
        let content = check.inner(review);
        self.areas.detail = content;
        frame.render_widget(check, review);
        let text = if plan.is_some() {
            &self.composer.review[..]
        } else if !self.composer.problem.is_empty() {
            &self.composer.problem[..]
        } else {
            "Preparing exact changes…"
        };
        if self.composer.width != content.width {
            self.composer.width = content.width;
            self.composer.rows = wrap_rows(text, content.width as usize);
        }
        let height = content.height as usize;
        self.composer.scroll = self
            .composer
            .scroll
            .min(self.composer.rows.len().saturating_sub(height));
        let visible = &self.composer.rows[self.composer.scroll..];
        let visible = &visible[..height.min(visible.len())];
        let from = visible.first().map_or(0, |(start, _)| *start);
        let to = visible.last().map_or(0, |(start, _)| start + 1);
        let marks = diff::Highlights::text(text, from..to);
        let rows = visible
            .iter()
            .map(|(start, range)| {
                let l = &text[*start..];
                let paint = if l.starts_with('+') {
                    p.good
                } else if l.starts_with('-') || !self.composer.problem.is_empty() {
                    p.bad
                } else if l.starts_with("@@")
                    || l.starts_with("Commit (")
                    || l.starts_with("Remaining staged")
                    || l.starts_with("Mixed · ")
                    || l.starts_with("Final commit · ")
                {
                    p.accent
                } else {
                    p.fg
                };
                marks
                    .line(*start, &text[range.clone()], range.start - start, p)
                    .style(style(paint))
            })
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(rows), content);
        self.areas.review_ready = plan.is_some_and(|v| v.branch == self.ws.status.branch)
            && self.draft_key == draft_key(&self.ws)
            && self.ws.unavailable.is_none();
        let enabled = self.areas.review_ready && !e.text.trim().is_empty();
        let summary = plan.map_or("Review before committing", |v| v.author.as_str());
        frame.render_widget(
            Paragraph::new(plain(summary)).style(style(p.muted)),
            row(inner, inner.height - 2),
        );
        let button = format!(
            "{}Commit to {}",
            self.icon(" "),
            clipped(
                &self.ws.status.branch,
                (inner.width as usize).saturating_sub(14)
            )
        );
        self.button(
            frame,
            row(inner, inner.height - 1),
            &button,
            if enabled {
                bold(p.bg).bg(p.accent)
            } else {
                style(p.muted).bg(p.select)
            },
            Action::Submit,
        );
        let footer = Rect::new(0, body.bottom(), body.width, 2);
        frame.render_widget(Clear, footer);
        let total = self.composer.rows.len();
        let hint = if self.ai_task.is_some() {
            " Ctrl+S commit   Esc save draft   AI working · :stop-ai ".to_owned()
        } else if total > height {
            format!(
                " Ctrl+S commit   Esc save   PgUp/PgDn {}/{total}",
                self.composer.scroll + height
            )
        } else {
            " Ctrl+S commit   PgUp/PgDn review   Esc save draft ".to_owned()
        };
        frame.render_widget(
            Paragraph::new(hint).style(style(p.fg).bg(p.panel)),
            row(frame.area(), body.bottom() + 1),
        );
        let hint = if self.notice.is_empty() {
            " First line is the summary · add a blank line before the description".to_owned()
        } else {
            plain(&self.notice)
        };
        frame.render_widget(
            Paragraph::new(hint).style(style(p.muted).bg(p.panel)),
            row(frame.area(), body.bottom()),
        );
    }
    pub(super) fn button(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        text: &str,
        paint: Style,
        action: Action,
    ) {
        let s = clipped(text, rect.width as usize);
        frame.render_widget(Clear, rect);
        frame.render_widget(Paragraph::new(s).centered().style(paint), rect);
        self.areas.buttons.push((rect, action));
    }
    fn sync_buttons(&self, width: u16, p: &Palette) -> Vec<(String, Style, Action)> {
        let name = self.remote_name();
        let state = self.sync_direction();
        let running = self.fetch_running();
        let failed = !running && self.fetch_failed(name);
        let fetch = if running {
            "Fetching…"
        } else if failed {
            if width >= 64 { "Retry Fetch" } else { "Retry" }
        } else {
            "Fetch"
        };
        let mut buttons = Vec::new();
        let direct = matches!(
            state,
            Direction::Fetch | Direction::Push(_) | Direction::Pull(_)
        );
        let show_status = (failed || running) && state != Direction::Fetch;
        if width >= 80 || !direct || show_status {
            let caption = if state == Direction::Fetch {
                format!("Last fetch · {} ", self.fetch_age(name))
            } else if width >= 80 {
                format!("{}{fetch} F5 · {} ", self.icon(" "), self.fetch_age(name))
            } else if width >= 52 {
                format!("{fetch} F5 ")
            } else {
                format!("{fetch} ")
            };
            buttons.push((
                caption,
                style(if failed { p.bad } else { p.muted }).bg(p.panel),
                Action::Command("fetch".into()),
            ));
        }
        let status = &self.ws.status;
        if !direct && width >= 110 && !status.upstream.is_empty() {
            let upstream = clipped(&status.upstream, usize::from(width / 6));
            buttons.push((
                format!("{upstream} "),
                style(p.fg).bg(p.panel),
                Action::Command("sync".into()),
            ));
        }
        let review = |action| {
            Action::Nav(Nav::Sync {
                expected: None,
                action,
            })
        };
        let sync = || Action::Command("sync".into());
        let (glyph, label, action) = match state {
            Direction::Push(_) => (" ", "Push", review(Sync::Push)),
            Direction::Pull(_) => (" ", "Pull", review(Sync::Pull)),
            Direction::Fetch => (" ", fetch, Action::Command("fetch".into())),
            Direction::Compare(..) => (" ", "Compare", sync()),
            Direction::Publish => (" ", "Publish", sync()),
            Direction::Resolve if width >= 80 => (" ", "Resolve conflicts", sync()),
            Direction::Resolve => (" ", "Resolve", sync()),
            Direction::Worktrees => (" ", "Worktrees", sync()),
        };
        let icon = if width >= 80 { self.icon(glyph) } else { "" };
        let mut primary = format!(" {icon}{label} ");
        // A background job may be fetching a different remote from this branch's upstream.
        if direct && width >= 52 && !name.is_empty() && !(running && state == Direction::Fetch) {
            let target = if width >= 110
                && !status.upstream.is_empty()
                && status.upstream != format!("{name}/{}", status.branch)
            {
                &status.upstream
            } else {
                name
            };
            primary.push_str(&clipped(target, usize::from(width / 6)));
            primary.push(' ');
        }
        let warn = state == Direction::Resolve || state == Direction::Fetch && failed;
        buttons.push((
            primary,
            bold(if warn { p.bad } else { p.fg }).bg(p.select),
            action,
        ));
        if let Some((up, down)) = self.sync_counts() {
            for (arrow, count, incoming) in [("↑", up, false), ("↓", down, true)] {
                let n = if width < 100 && count > 9999 {
                    "9k+".into()
                } else if count > 999_999_999 {
                    "999M+".into()
                } else {
                    count.to_string()
                };
                buttons.push((
                    format!("{arrow}{n} "),
                    bold(p.accent).bg(p.select),
                    Action::Nav(Nav::CompareUpstream(incoming)),
                ));
            }
        } else if !status.upstream.is_empty() {
            buttons.push(("↑? ↓? ".into(), bold(p.bad).bg(p.select), sync()));
        }
        let arrow = if self.menu.as_ref().is_some_and(|m| m.dropdown) {
            " ▴ "
        } else {
            " ▾ "
        };
        buttons.push((
            arrow.into(),
            bold(p.bg).bg(p.accent),
            Action::Nav(Nav::Fetch(FetchAction::Dropdown)),
        ));
        buttons
    }

    pub(super) fn toolbar(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let w = area.width;
        let y = u16::from(w >= 72 && area.height >= 18);
        frame.render_widget(
            Block::default().style(style(p.fg).bg(p.panel)),
            Rect::new(0, 0, w, y + 2),
        );
        if y > 0 {
            let mut x = 0;
            for section in Section::ALL {
                let width = section.title().width() as u16 + 4;
                let active = self
                    .menu
                    .as_ref()
                    .is_some_and(|m| m.section == Some(section));
                let paint = if active {
                    bold(p.bg).bg(p.accent)
                } else {
                    style(p.fg).bg(p.bg)
                };
                self.button(
                    frame,
                    Rect::new(x, 0, width, 1),
                    section.title(),
                    paint,
                    Action::Bar(section),
                );
                x += width;
            }
            frame.render_widget(
                Paragraph::new(format!("{:>width$}", "F9  ", width = usize::from(w - x)))
                    .style(style(p.muted).bg(p.bg)),
                Rect::new(x, 0, w - x, 1),
            );
        }
        let short = self
            .ws
            .repo
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let state = &self.ws.status;
        let branch = if state.branch == "(detached)" {
            format!("detached {}", short_id(&state.oid))
        } else {
            plain(&state.branch)
        };
        let (a, b, c) = state.counts();
        let stats = format!(" I {a}   D {b}   ? {c} ");
        let operation = self.ws.repo.operation().unwrap_or("");
        let mut controls = self.sync_buttons(w, p);
        // Keep both pickers clickable next to the compact Menu even with
        // large counts or a Fetch status. The arrow still provides Fetch.
        if y == 0
            && controls.iter().map(|(s, _, _)| s.width()).sum::<usize>() + 15 > usize::from(w)
            && matches!(controls.first(), Some((_,_,Action::Command(cmd))) if cmd=="fetch")
        {
            controls.remove(0);
        }
        let sync_width: u16 = controls.iter().map(|(s, _, _)| s.width() as u16).sum();
        let brand = if y == 0 {
            7
        } else if w >= 66 && w >= sync_width + 26 {
            10
        } else {
            0
        };
        let stat_width = if w >= 100 && w >= sync_width + brand + stats.width() as u16 + 22 {
            stats.width() as u16
        } else {
            0
        };
        let space = w.saturating_sub(brand + sync_width + stat_width);
        let project_width = space / 2;
        let branch_width = space - project_width;
        let make = |glyph: &str, value: &str, width: u16| {
            if width < 7 {
                return clipped(value, usize::from(width));
            }
            let icon = self.icon(glyph);
            format!(
                "{icon}{} ▾",
                clipped(value, usize::from(width).saturating_sub(icon.width() + 3))
            )
        };
        let project = make("  ", &short, project_width);
        let branch = make("  ", &branch, branch_width);
        if brand > 0 {
            self.button(
                frame,
                Rect::new(0, y, brand, 1),
                if y == 0 { "Menu ▾" } else { "FORKROCK" },
                bold(p.bg).bg(p.accent),
                if y == 0 {
                    Action::Bar(Section::Root)
                } else {
                    Action::Context
                },
            );
        }
        self.button(
            frame,
            Rect::new(brand, y, project_width, 1),
            &project,
            bold(p.fg).bg(p.panel),
            Action::Command("repos".into()),
        );
        self.button(
            frame,
            Rect::new(brand + project_width, y, branch_width, 1),
            &branch,
            bold(p.accent).bg(p.select),
            Action::Command("branches".into()),
        );
        if stat_width > 0 {
            frame.render_widget(
                Paragraph::new(stats).style(style(p.muted).bg(p.panel)),
                Rect::new(brand + space, y, stat_width, 1),
            );
        }
        let mut x = w - sync_width;
        for (text, paint, action) in controls {
            let width = text.width() as u16;
            self.button(frame, Rect::new(x, y, width, 1), &text, paint, action);
            x += width;
        }
        self.areas.tabs = row(area, y + 1);
        let mut x = 0;
        let primary = [
            (Tab::Changes, " ", "1 Changes", "1 File"),
            (Tab::History, " ", "2 History", "2 Log"),
            (Tab::Branches, " ", "Branches", "Refs"),
            (Tab::Worktrees, " ", "3 Worktrees", "3 WT"),
        ];
        for (tab, glyph, name, short) in primary {
            let label = if w >= 64 {
                format!("{}{name}", self.icon(glyph))
            } else if w >= 56 {
                name.to_string()
            } else {
                short.to_string()
            };
            let width = label.width() as u16 + 2;
            let active = self.place.tab == tab;
            self.button(
                frame,
                Rect::new(x, y + 1, width, 1),
                &label,
                if active {
                    bold(p.accent).bg(p.select)
                } else {
                    style(p.muted).bg(p.panel)
                },
                Action::Tab(tab),
            );
            x += width;
        }
        let mut end = w;
        let back = matches!(self.place.tab, Tab::Page | Tab::Bisect)
            || self.place.scope.is_some()
            || self.place.history.pair.is_some();
        let mut actions = [
            ("Actions", Action::Context),
            ("Compare", Action::Compare(compare::Compare::Open)),
            ("Find", Action::Filter),
            ("View", Action::Open),
            ("Help", Action::Command("help".into())),
        ];
        if back {
            actions[3] = ("Back", Action::Back);
            actions[1..4].rotate_right(1);
        }
        for (label, action) in actions {
            let glyph = match label {
                "Actions" => " ",
                "Compare" => " ",
                "Find" => " ",
                "Back" => " ",
                "View" => " ",
                _ => " ",
            };
            let s = format!("{}{label}", self.icon(glyph));
            let size = s.width() as u16 + 2;
            if end.saturating_sub(x) < size {
                break;
            }
            end -= size;
            self.button(
                frame,
                Rect::new(end, y + 1, size, 1),
                &s,
                style(p.fg).bg(p.panel),
                action,
            );
        }
        if end > x {
            let label = if !operation.is_empty() {
                operation
            } else if self.place.graph {
                "graph"
            } else if self.busy.is_some() {
                "Working…"
            } else {
                ""
            };
            frame.render_widget(
                Paragraph::new(label)
                    .style(style(if operation.is_empty() { p.muted } else { p.bad }).bg(p.panel)),
                Rect::new(x, y + 1, end - x, 1),
            );
        }
    }
    pub(super) fn changes_title(&mut self, frame: &mut Frame, rect: Rect, p: &Palette) {
        let n = self.picked_count();
        let count = self.ws.status.changes.len();
        let mode = if self.choices.index {
            "Git index"
        } else {
            "For commit"
        };
        let mark = if n == 0 {
            "[ ]"
        } else if n == count {
            "[x]"
        } else {
            "[-]"
        };
        let badge = format!("{mark} {n}/{count}");
        let l = (badge.width() as u16 + 2).min(rect.width - 13);
        let mut caption = format!("{}{} ▾", self.icon(" "), mode);
        let m = rect.width - l - 2;
        if caption.width() > m as usize {
            caption = mode.into();
        }
        self.button(
            frame,
            Rect::new(rect.x + 1, rect.y, l, 1),
            &badge,
            bold(p.fg).bg(p.panel),
            Action::All,
        );
        self.button(
            frame,
            Rect::new(rect.x + 1 + l, rect.y, m, 1),
            &caption,
            bold(p.accent).bg(p.select),
            Action::Mode,
        );
    }
    pub(super) fn draw_change(
        &self,
        frame: &mut Frame,
        rect: Rect,
        p: &Palette,
        c: &Change,
        selected: bool,
        full: bool,
    ) {
        let file = c.path.to_string_lossy();
        let checked = self.checked(c);
        let check = if self.icons {
            ["   ", "   ", "   "][checked as usize]
        } else {
            ["[ ] ", "[-] ", "[x] "][checked as usize]
        };
        let glyph = if self.icons {
            format!("{} ", file_icon(&file))
        } else {
            String::new()
        };
        let status = c.xy.trim_matches('.');
        let (icon, label, col) = match status {
            "??" => ("", "New", p.good),
            "A" => ("", "Added", p.good),
            "D" => ("", "Deleted", p.bad),
            "R" => ("", "Renamed", p.accent),
            "M" => ("", "Modified", p.accent),
            s if s.contains('U') || matches!(s, "AA" | "DD") => ("", "Conflict", p.bad),
            _ => ("", status, p.accent),
        };
        let mixed =
            c.staged() && c.unstaged() && !c.xy.contains('U') && !matches!(status, "AA" | "DD");
        let label = if mixed && self.choices.index {
            if full { "1/2 layers" } else { "1/2" }
        } else if full {
            if mixed { "Mixed" } else { label }
        } else if status == "??" {
            "?"
        } else {
            status
        };
        let state = format!(
            "{}{}{label} ",
            if c.staged() { "I " } else { " " },
            if self.icons {
                format!("{icon} ")
            } else {
                String::new()
            }
        );
        let path = clipped(
            &file,
            (rect.width as usize).saturating_sub(check.width() + glyph.width() + state.width()),
        );
        let gap = (rect.width as usize)
            .saturating_sub(check.width() + glyph.width() + path.width() + state.width());
        let color = match glyph.trim() {
            "" => Color::Rgb(224, 149, 93),
            "" | "" => Color::Rgb(208, 178, 97),
            _ => p.accent,
        };
        let spans = vec![
            Span::styled(check, style(if checked > 0 { p.accent } else { p.muted })),
            Span::styled(glyph, style(color)),
            Span::raw(path),
            Span::raw(" ".repeat(gap)),
            Span::styled(state, style(col)),
        ];
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(if selected {
                bold(p.fg).bg(p.select)
            } else {
                style(p.fg)
            }),
            rect,
        );
    }
    pub(super) fn commit_box(&mut self, frame: &mut Frame, rect: Rect, p: &Palette) {
        if self.resolving() {
            self.button(
                frame,
                row(rect, 1),
                " Resolve · F4 ",
                bold(p.bg).bg(p.accent),
                Action::Command("sync".into()),
            );
            return;
        }
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Commit ")
            .border_style(style(p.muted));
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        let msg = self
            .profile
            .draft
            .get(&self.draft_key)
            .map(String::as_str)
            .unwrap_or("");
        let mut lines = msg.lines().filter(|l| !l.is_empty());
        for i in 0..inner.height - 1 {
            let line = lines.next();
            let text = line.unwrap_or(match i {
                0 => "Summary",
                1 => "Description (optional)",
                _ => "",
            });
            frame.render_widget(
                Paragraph::new(format!(" {}", plain(text)))
                    .style(style(if line.is_none() { p.muted } else { p.fg }).bg(p.panel)),
                row(inner, i),
            );
        }
        self.areas.buttons.push((
            Rect {
                height: inner.height - 1,
                ..inner
            },
            Action::Draft,
        ));
        let label = format!(
            "{}Commit to {}",
            self.icon(" "),
            clipped(
                &self.ws.status.branch,
                (inner.width as usize).saturating_sub(13)
            )
        );
        let button = row(inner, inner.height - 1);
        if self.picked_count() > 0 {
            self.button(
                frame,
                button,
                &label,
                bold(p.bg).bg(p.accent),
                Action::Draft,
            );
        } else {
            frame.render_widget(
                Paragraph::new(label)
                    .centered()
                    .style(style(p.muted).bg(p.select)),
                button,
            );
        }
    }

    pub(super) fn draw_menu(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        let m = self.menu.as_mut().unwrap();
        let w = if m.section.is_some() {
            area.width.min(
                (m.items.iter().map(|(s, _)| s.width()).max().unwrap_or(0) + 8).clamp(34, 56)
                    as u16,
            )
        } else if m.dropdown {
            area.width.min((m.title.width() + 5).clamp(48, 86) as u16)
        } else {
            (area.width - 4).min(86)
        };
        let h = (area.height - 2).min(m.items.len().clamp(3, 18) as u16 + 4);
        let rect = if let Some(section) = m.section {
            let x = self
                .areas
                .buttons
                .iter()
                .find_map(|(button, action)| {
                    matches!(action,Action::Bar(s) if *s==section).then_some(button.x)
                })
                .unwrap_or(0);
            Rect::new(x.min(area.width - w), 1, w, h)
        } else if m.dropdown {
            Rect::new(area.width - w, self.areas.tabs.y, w, h)
        } else {
            Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h)
        };
        let title = format!(" {} ", clipped(&m.title, w as usize - 5));
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(bold(p.accent))
            .style(style(p.fg).bg(p.panel))
            .title(title);
        frame.render_widget(Clear, rect);
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        let input = if m.query.is_empty() {
            "Type to filter…"
        } else {
            &m.query
        };
        frame.render_widget(
            Paragraph::new(format!(
                " {}{} ",
                if self.icons { "  " } else { "" },
                plain(input)
            ))
            .style(style(p.muted).bg(p.bg)),
            row(inner, 0),
        );
        // Hover must not scroll the row away before a click.
        let capacity = usize::from(h - 4);
        let first = if m.section.is_some() {
            m.first = m
                .first
                .min(m.selected)
                .min(m.visible.len().saturating_sub(capacity))
                .max((m.selected + 1).saturating_sub(capacity));
            m.first
        } else {
            offset(m.selected, m.visible.len(), capacity)
        };
        self.areas.menu = Rect::new(inner.x, inner.y + 1, inner.width, h - 4);
        self.areas.menu_first = first;
        for n in first..(first + (h - 4) as usize).min(m.visible.len()) {
            let width = inner.width as usize - 3;
            let label = m.label(n);
            let text = if let Some((name, key)) = label.split_once('\t') {
                let name = clipped(name, width.saturating_sub(key.width() + 2));
                format!(
                    "{name}{}{key} ",
                    " ".repeat(width.saturating_sub(name.width() + key.width() + 1))
                )
            } else {
                clipped(label, width)
            };
            let active = n == m.selected;
            let unavailable = matches!(m.items[m.visible[n]].1, Action::Unavailable(_));
            frame.render_widget(
                Paragraph::new(format!("{}{}", if active { " › " } else { "   " }, text)).style(
                    if active {
                        bold(p.accent).bg(p.select)
                    } else if unavailable {
                        style(p.muted).bg(p.panel)
                    } else {
                        style(p.fg).bg(p.panel)
                    },
                ),
                row(self.areas.menu, (n - first) as u16),
            );
        }
        if m.visible.is_empty() {
            frame.render_widget(
                Paragraph::new("   No matches").style(style(p.muted)),
                row(self.areas.menu, 0),
            );
        }
        let keys = match m.visible.get(m.selected).map(|&i| &m.items[i].1) {
            Some(Action::Unavailable(reason)) => reason,
            _ if m.section.is_some() => " ←→ menu  ↑↓ item  Enter  Esc",
            _ => " ↑↓ choose   Enter open   Esc back",
        };
        let summary = format!("{keys}   {} results", m.visible.len());
        let footer = if summary.width() <= usize::from(inner.width) {
            &summary
        } else {
            keys
        };
        frame.render_widget(
            Paragraph::new(footer).style(style(p.muted).bg(p.panel)),
            row(inner, inner.height - 1),
        );
    }
}
