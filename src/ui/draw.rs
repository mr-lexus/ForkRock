mod branches;
mod desktop;
mod diff;
mod explorer;
mod resolve;
mod split;
use super::*;
pub(super) use desktop::file_icon;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(super) struct Areas {
    pub files: Rect,
    pub files_top: usize,
    pub commit_height: u16,
    pub list: Rect,
    pub detail: Rect,
    pub top: usize,
    pub divider: Option<u16>,
    pub tabs: Rect,
    pub buttons: Vec<(Rect, Action)>,
    pub line_checks: Vec<(Rect, usize, bool)>,
    pub menu: Rect,
    pub menu_first: usize,
    pub review_ready: bool,
    pub draft_field: Rect,
    pub draft_first: usize,
    pub prompt: Rect,
    pub choices: Rect,
    pub first_choice: usize,
    /// Hit targets are offsets in Preview.lines, even when two revisions share a screen row.
    detail_rows: Vec<[Option<usize>; 2]>,
    gutter: Option<u16>,
}

impl Areas {
    fn line_check(
        &mut self,
        frame: &mut Frame,
        gutter: Rect,
        source: usize,
        checked: Option<bool>,
        paint: Style,
    ) {
        if let Some(checked) = checked {
            let label = if checked { "[x]" } else { "[ ]" };
            frame.render_widget(
                Paragraph::new(label).style(paint),
                Rect::new(gutter.x, gutter.y, 3, 1),
            );
            self.line_checks.push((gutter, source, checked));
        }
    }

    pub(super) fn detail_line(&self, x: u16, y: u16) -> Option<usize> {
        if !self.detail.contains(Position::new(x, y)) {
            return None;
        }
        let pair = self.detail_rows.get(usize::from(y - self.detail.y))?;
        if self.gutter == Some(x) && pair[0] != pair[1] {
            return None;
        }
        pair[usize::from(self.gutter.is_some_and(|g| x > g))]
    }
}

struct Palette {
    bg: Color,
    panel: Color,
    fg: Color,
    muted: Color,
    accent: Color,
    select: Color,
    good: Color,
    bad: Color,
}
impl Palette {
    fn new(light: bool) -> Self {
        let cols = if light {
            [
                0xf5f6fa, 0xffffff, 0x1e2c47, 0x526483, 0x005f70, 0xd3e8ec, 0x006e43, 0xb72542,
            ]
        } else {
            [
                0x0d131e, 0x141d2b, 0xdde7f5, 0x92a6c1, 0x5ce1c4, 0x213c4a, 0x85e2a2, 0xff8e95,
            ]
        };
        let [bg, panel, fg, muted, accent, select, good, bad] =
            cols.map(|v| Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
        Self {
            bg,
            panel,
            fg,
            muted,
            accent,
            select,
            good,
            bad,
        }
    }
}
fn style(c: Color) -> Style {
    Style::default().fg(c)
}
fn bold(c: Color) -> Style {
    style(c).add_modifier(Modifier::BOLD)
}
fn row(area: Rect, y: u16) -> Rect {
    Rect::new(area.x, area.y + y, area.width, 1)
}
// Store the source line start along with each visual row so continuations
// keep the diff colour. Byte offsets also let long reviews scroll past 64K.
pub(super) fn wrap_rows(text: &str, width: usize) -> Vec<(usize, std::ops::Range<usize>)> {
    let mut rows = Vec::new();
    let mut base = 0;
    for line in text.split('\n') {
        let mut start = 0;
        let mut len = 0;
        for (i, c) in line.char_indices() {
            let w = if c == '\t' {
                4
            } else {
                unicode_width::UnicodeWidthChar::width(c).unwrap_or(0)
            };
            if len > 0 && len + w > width {
                rows.push((base, base + start..base + i));
                start = i;
                len = 0;
            }
            len += w;
        }
        rows.push((base, base + start..base + line.len()));
        base += line.len() + 1;
    }
    rows
}
pub(super) fn trust_prompt(frame: &mut Frame, path: &str) -> (Rect, Rect) {
    let area = frame.area();
    let p = Palette::new(false);
    let width = area.width.saturating_sub(4).min(100);
    let inner = width.saturating_sub(4) as usize;
    let text = format!(
        "{path}\n\nGit filters and hooks in this project can run code with your permissions.\nTrust this repository and its linked worktrees for this session?"
    );
    let wrapped = wrap_rows(&text, inner);
    let needed = wrapped.len() + 6;
    frame.render_widget(Block::default().style(style(p.fg).bg(p.bg)), area);
    if width < 36 || needed > area.height as usize {
        frame.render_widget(
            Paragraph::new("ForkRock · enlarge terminal to review this repository · Esc exit")
                .wrap(Wrap { trim: false }),
            area,
        );
        return (Rect::default(), Rect::default());
    }
    let h = needed as u16;
    let panel = Rect::new((area.width - width) / 2, (area.height - h) / 2, width, h);
    frame.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .title(" ForkRock · Open repository ")
            .border_style(bold(p.accent))
            .style(style(p.fg).bg(p.panel)),
        panel,
    );
    frame.render_widget(
        Paragraph::new(
            wrapped
                .into_iter()
                .map(|(_, r)| Line::from(&text[r]))
                .collect::<Vec<_>>(),
        ),
        Rect::new(panel.x + 2, panel.y + 2, width - 4, h - 6),
    );
    let trust = Rect::new(panel.x + 2, panel.bottom() - 3, 20, 1);
    let exit = Rect::new(trust.right() + 1, trust.y, 11, 1);
    frame.render_widget(
        Paragraph::new(" [Y] Trust and open ").style(bold(p.bg).bg(p.accent)),
        trust,
    );
    frame.render_widget(
        Paragraph::new(" [Esc] Exit").style(style(p.fg).bg(p.select)),
        exit,
    );
    (trust, exit)
}
fn plain(s: &str) -> String {
    clean(s).replace(['\n', '\t'], " ")
}
fn offset(index: usize, count: usize, height: usize) -> usize {
    index
        .saturating_sub(height / 2)
        .min(count.saturating_sub(height))
}
fn crop_right(s: &str, width: usize) -> String {
    let mut total = 0;
    let mut start = s.len();
    for (i, c) in s.char_indices().rev() {
        total += unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if total > width {
            break;
        }
        start = i;
    }
    s[start..].to_string()
}

impl App {
    pub(super) fn draw(&mut self, frame: &mut Frame) {
        let p = Palette::new(self.profile.light);
        let area = frame.area();
        self.areas = Areas::default();
        frame.render_widget(Block::default().style(style(p.fg).bg(p.bg)), area);
        if area.width < 40 || area.height < 10 {
            frame.render_widget(
                Paragraph::new("ForkRock · enlarge terminal to at least 40 × 10"),
                area,
            );
            return;
        }
        if self.resolver.is_some() {
            self.draw_resolver(frame, area, &p);
            self.draw_confirmation(frame, area, &p);
            return;
        }
        self.toolbar(frame, area, &p);
        let top = self.areas.tabs.bottom();
        let mut body = Rect::new(0, top, area.width, area.height - top - 2);
        if let Some(c) = self.place.comparison.clone() {
            self.compare_header(frame, &mut body, &p, &c);
        }
        let browsing = self.place.tab == Tab::History;
        if browsing {
            body = self.draw_history(frame, body, &p);
        }
        let only_detail = browsing
            || self.place.tab == Tab::Page
            || (self.place.focus && (body.width < 98 || self.place.zoom));
        let only_list = body.width == 0 || !only_detail && (body.width < 98 || self.place.zoom);
        let split = if only_detail {
            0
        } else if only_list {
            body.width
        } else {
            ((body.width as u32 * self.width() as u32 / 100) as u16).clamp(23, body.width - 37)
        };
        if !only_detail {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(style(if self.place.focus { p.muted } else { p.accent }))
                .title(Span::styled(
                    format!(" {} · {} ", self.place.caption(), self.rows.len()),
                    bold(p.fg),
                ));
            let mut list = Rect::new(0, body.y, split, body.height);
            if self.place.tab == Tab::Changes && list.height >= 10 {
                let form_h = if list.height >= 16
                    && self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft)
                {
                    8
                } else if list.height >= 17 {
                    6
                } else {
                    4
                };
                list.height -= form_h;
                let form = Rect::new(0, list.bottom(), split, form_h);
                self.commit_box(frame, form, &p);
            }
            let inner = block.inner(list);
            self.areas.list = inner;
            self.areas.top = offset(self.place.item, self.rows.len(), inner.height as usize);
            frame.render_widget(block, list);
            if self.place.tab == Tab::Changes {
                self.changes_title(frame, list, &p);
            }
            if self.place.tab == Tab::Branches {
                self.branch_header(frame, list, &p);
            }
            let full_labels = self.place.tab == Tab::Changes
                && self
                    .rows
                    .iter()
                    .skip(self.areas.top)
                    .take(inner.height as usize)
                    .all(|r| UnicodeWidthStr::width(r.title.as_str()) + 20 <= inner.width as usize);
            if self.rows.is_empty() {
                let no_data = if self.busy.is_some() {
                    " Reading…"
                } else if self.place.tab == Tab::Changes && self.place.filter.is_empty() {
                    " Clean working tree"
                } else {
                    " No results"
                };
                frame.render_widget(Paragraph::new(no_data).style(style(p.muted)), inner);
            }
            for (i, item) in self
                .rows
                .iter()
                .enumerate()
                .skip(self.areas.top)
                .take(inner.height as usize)
            {
                let on = i == self.place.item;
                if let Target::Branch(b) = &item.target {
                    self.draw_branch(
                        frame,
                        row(inner, (i - self.areas.top) as u16),
                        &p,
                        item,
                        b,
                        on,
                    );
                    continue;
                }
                if let Target::File(c) = &item.target {
                    let line = row(inner, (i - self.areas.top) as u16);
                    self.draw_change(frame, line, &p, c, on, full_labels);
                    continue;
                }
                let marker = if on { "› " } else { "  " };
                let label = Line::from(vec![
                    Span::styled(marker, bold(p.accent)),
                    Span::styled(
                        self.icon(match &item.target {
                            Target::Commit(_) => " ",
                            Target::Tree(t) if t.lock.is_some() => " ",
                            Target::Tree(_) => " ",
                            Target::Bisect("good") => " ",
                            Target::Bisect("bad") => " ",
                            Target::Bisect("run" | "test" | "start") => " ",
                            _ => " ",
                        }),
                        style(p.accent),
                    ),
                    Span::styled(
                        plain(&item.key),
                        style(if item.key.contains('?') {
                            p.good
                        } else {
                            p.accent
                        }),
                    ),
                    Span::raw(" "),
                    Span::raw(plain(&item.title)),
                    Span::styled(format!("  {}", plain(&item.hint)), style(p.muted)),
                ]);
                frame.render_widget(
                    Paragraph::new(label).style(if on {
                        bold(p.fg).bg(p.select)
                    } else {
                        style(p.fg)
                    }),
                    row(inner, (i - self.areas.top) as u16),
                );
            }
        }
        if !only_list && self.place.tab == Tab::Branches {
            if !only_detail {
                self.areas.divider = Some(split);
            }
            self.branch_panel(
                frame,
                Rect::new(split, body.y, body.width - split, body.height),
                &p,
            );
        } else if !only_list {
            if !only_detail {
                self.areas.divider = Some(split);
            }
            let detail = Rect::new(body.x + split, body.y, body.width - split, body.height);
            let picks = self.line_marks();
            let untracked = picks.as_ref().is_some_and(|p| p.untracked);
            let can_split = (self.place.split || browsing)
                && detail.width >= 56
                && (untracked
                    || self
                        .preview
                        .lines
                        .iter()
                        .any(|line| line.starts_with("@@ -")));
            let columns = self.place.split && can_split;
            let mode = if columns { " · Before │ After" } else { "" };
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(style(if self.place.focus { p.accent } else { p.muted }))
                .title(Span::styled(
                    format!(" {}{mode} ", plain(&self.preview.title)),
                    bold(p.fg),
                ));
            let inner = block.inner(detail);
            self.areas.detail = inner;
            frame.render_widget(block, detail);
            if browsing && can_split {
                self.button(
                    frame,
                    Rect::new(detail.right() - 11, detail.y, 10, 1),
                    if columns { "Unified D" } else { "Split D" },
                    style(p.accent).bg(p.panel),
                    Action::Command("split".into()),
                );
            }
            if self.place.tab == Tab::Changes {
                self.areas
                    .buttons
                    .push((Rect::new(detail.x + 2, detail.y, 5, 1), Action::Layer));
            }
            let lines = if untracked {
                self.preview.additions()
            } else {
                &self.preview.lines
            };
            if browsing && self.busy.is_some() {
                frame.render_widget(Paragraph::new(" Reading…").style(style(p.muted)), inner);
            } else if columns {
                split::render(
                    frame,
                    &p,
                    lines,
                    &mut self.place,
                    &mut self.areas,
                    picks.as_ref(),
                );
            } else {
                self.place.top = self.place.top.min(lines.len().saturating_sub(1));
                if self.place.cursor < self.place.top {
                    self.place.top = self.place.cursor
                }
                if self.place.cursor >= self.place.top + inner.height as usize {
                    self.place.top = self.place.cursor + 1 - inner.height as usize
                }
                let visible = self.place.top..self.place.top + inner.height as usize;
                let numbers = picks
                    .as_ref()
                    .map(|_| diff::numbers(lines, visible.clone()));
                let marks = diff::Highlights::lines(lines, visible);
                for (i, s) in lines
                    .iter()
                    .enumerate()
                    .skip(self.place.top)
                    .take(inner.height as usize)
                {
                    self.areas.detail_rows.push([Some(i); 2]);
                    let selected = self.place.anchor.is_some_and(|start| {
                        (start.min(self.place.cursor)..=start.max(self.place.cursor)).contains(&i)
                    });
                    let fg = if s.starts_with("@@") || s.starts_with("diff --git") {
                        p.accent
                    } else if s.starts_with('+') {
                        p.good
                    } else if s.starts_with('-') {
                        p.bad
                    } else {
                        p.fg
                    };
                    let bg = if selected {
                        p.select
                    } else if self.place.focus && i == self.place.cursor {
                        p.panel
                    } else {
                        p.bg
                    };
                    let text = marks.line(i, s, 0, &p);
                    let mut line = row(inner, (i - self.place.top) as u16);
                    if let Some(picks) = &picks {
                        self.areas.line_check(
                            frame,
                            Rect::new(line.x, line.y, 10, 1),
                            i,
                            picks.at(i, s),
                            bold(fg).bg(bg),
                        );
                        line.x += 4;
                        line.width -= 4;
                    }
                    if picks.is_some() || self.place.focus && line.width > 32 {
                        frame.render_widget(
                            Paragraph::new(match &numbers {
                                Some(rows) => rows[i - self.place.top]
                                    .map_or_else(String::new, |n| format!("{n:>5} ")),
                                None => format!("{:>5} ", i + 1),
                            })
                            .style(
                                style(if self.place.cursor == i {
                                    p.accent
                                } else {
                                    p.muted
                                })
                                .bg(bg),
                            ),
                            Rect::new(line.x, line.y, 6, 1),
                        );
                        line.x += 6;
                        line.width -= 6;
                    }
                    frame.render_widget(
                        Paragraph::new(text)
                            .style(style(fg).bg(bg))
                            .scroll((0, self.place.horizontal)),
                        line,
                    );
                }
            }
        }
        let info = if let Some(error) = &self.ws.unavailable {
            format!("  Read-only · {error}")
        } else if !self.notice.is_empty() {
            format!("  {}", self.notice)
        } else {
            self.hints().to_string()
        };
        frame.render_widget(
            Paragraph::new(plain(&info)).style(
                style(if self.ws.unavailable.is_some() {
                    p.bad
                } else {
                    p.fg
                })
                .bg(p.panel),
            ),
            row(area, area.height - 2),
        );
        let mode = if self.place.anchor.is_some() {
            " VISUAL "
        } else if self.prefix.is_some() {
            " LEADER "
        } else {
            " NORMAL "
        };
        let label = if self.prefix == Some(' ') {
            " m menu   w trees   W previous   / search   g graph   p file   b blame   h versions   l lines   c commit   a AI "
        } else if self.prefix == Some('w') {
            " h/l focus   < > resize   = reset   z zoom "
        } else {
            " F9 menu   F2 repos   F3 switch   F4 sync   F5 fetch   F6 branches   ; actions   : commands   ? help   Tab focus   Esc back   q quit "
        };
        let status = Line::from(vec![
            Span::styled(mode, bold(p.bg).bg(p.accent)),
            if self.ai_task.is_some() {
                Span::styled(" AI working · :stop-ai ", bold(p.accent))
            } else if let Some(s) = &self.suggestion {
                if s.origin == self.ws.repo && s.key == draft_key(&self.ws) {
                    Span::styled(" AI ready · Space c ", bold(p.good))
                } else {
                    Span::styled(" AI ready in other checkout ", bold(p.good))
                }
            } else {
                Span::raw("")
            },
            Span::styled(label, style(p.muted)),
        ]);
        frame.render_widget(Paragraph::new(status), row(area, area.height - 1));
        if self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft) {
            self.draw_composer(frame, body, &p);
        } else if let Some(editor) = &self.editor {
            let h = 3;
            let popup = Rect::new(1, area.height - h - 1, area.width - 2, h);
            let choices = editor.choices();
            if !choices.is_empty() {
                let count = choices.len().min(6).min(popup.y.saturating_sub(2) as usize);
                let first = offset(editor.choice, choices.len(), count);
                let menu = Rect::new(
                    popup.x + 1,
                    popup.y - count as u16,
                    popup.width - 2,
                    count as u16,
                );
                self.areas.choices = menu;
                self.areas.first_choice = first;
                frame.render_widget(Clear, menu);
                for (i, (cmd, hint)) in choices.iter().enumerate().skip(first).take(count) {
                    let active = editor.choice == i;
                    let option = Line::from(vec![
                        Span::styled(format!("  {cmd:<18}"), bold(p.accent)),
                        Span::styled(*hint, style(p.fg)),
                    ]);
                    frame.render_widget(
                        Paragraph::new(option).style(Style::new().bg(if active {
                            p.select
                        } else {
                            p.panel
                        })),
                        row(menu, (i - first) as u16),
                    );
                }
            }
            let title = format!(
                " {} · {} ",
                editor.mode.title(),
                if !choices.is_empty() {
                    "↑↓ choose  Tab fill  Enter run"
                } else {
                    editor.command_hint().unwrap_or("Enter  Esc")
                }
            );
            frame.render_widget(Clear, popup);
            let block = Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(bold(p.accent))
                .style(style(p.fg).bg(p.panel));
            let body = block.inner(popup);
            let before = clean(&editor.text[..editor.cursor]);
            let after = clean(&editor.text[editor.cursor..]);
            let mut lines: Vec<String> = before.split('\n').map(str::to_owned).collect();
            let cursor = lines.len() - 1;
            let last = &mut lines[cursor];
            last.push('▏');
            if UnicodeWidthStr::width(last.as_str()) > body.width as usize {
                *last = crop_right(last, body.width as usize);
            }
            let mut remaining = after.split('\n');
            last.push_str(remaining.next().unwrap_or_default());
            lines.extend(remaining.map(str::to_owned));
            let first = offset(cursor, lines.len(), body.height as usize);
            frame.render_widget(
                Paragraph::new(lines[first..].join("\n"))
                    .style(if editor.select_all {
                        style(p.bg).bg(p.accent)
                    } else {
                        style(p.fg)
                    })
                    .block(block),
                popup,
            );
        }
        if self.menu.is_some() {
            self.draw_menu(frame, area, &p);
        }
        self.draw_confirmation(frame, area, &p);
    }
    fn draw_confirmation(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        if let Some(confirm) = &self.confirm {
            self.areas.buttons.clear();
            let popup = Rect::new(2, 1, area.width - 4, area.height - 2);
            frame.render_widget(Clear, popup);
            let block = Block::default()
                .borders(Borders::ALL)
                .title(if confirm.opens_project() {
                    " Open project · Enter/Y/Н · Esc "
                } else {
                    " Review action · Y confirm · Esc cancel · ↑↓ scroll "
                })
                .style(style(p.fg).bg(p.panel))
                .border_style(bold(p.accent));
            self.areas.prompt = block.inner(popup);
            let message = clean(&confirm.message);
            frame.render_widget(
                diff::Highlights::confirmation(&message, p)
                    .wrap(Wrap { trim: false })
                    .scroll((confirm.scroll, 0))
                    .block(block),
                popup,
            );
            let y = popup.bottom() - 1;
            self.button(
                frame,
                Rect::new(popup.x + 2, y, 13, 1),
                if confirm.opens_project() {
                    "Enter/Y Open"
                } else {
                    " Y Confirm "
                },
                bold(p.bg).bg(p.accent),
                Action::Confirm,
            );
            self.button(
                frame,
                Rect::new(popup.x + 16, y, 14, 1),
                " Esc Cancel ",
                bold(p.fg).bg(p.select),
                Action::Cancel,
            );
        }
    }
}
