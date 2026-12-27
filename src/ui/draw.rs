mod branches;
mod desktop;
pub(super) mod diff;
mod explorer;
mod graph;
mod help_view;
mod patch;
mod pick;
mod resolve;
mod scroll;
pub(super) mod shortcuts;
mod split;
use super::theme::{Palette, Theme};
use super::*;
pub(super) use desktop::file_icon;
pub(super) use patch::PatchView;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};
use scroll::viewport;
pub(super) use scroll::{ListScroll, ScrollPane};
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(super) struct Areas {
    pub files: Rect,
    pub files_top: usize,
    pub commit_height: u16,
    pub list: Rect,
    pub detail: Rect,
    pub image: Rect,
    pub(super) show_numbers: bool,
    scrollbars: Vec<scroll::Scrollbar>,
    text_view: bool,
    folds: Vec<(Rect, usize, patch::Fold)>,
    pub top: usize,
    pub divider: Option<u16>,
    pub files_divider: Rect,
    pub tabs: Rect,
    pub buttons: Vec<(Rect, Action)>,
    pub(super) shortcuts: Vec<(Rect, shortcuts::Shortcut)>,
    pub line_checks: Vec<(Rect, usize, bool)>,
    pub menu: Rect,
    pub menu_popup: Rect,
    pub menu_first: usize,
    pub review_ready: bool,
    pub draft: desktop::message::Draft,
    pub prompt: Rect,
    pub pick_ok: Rect,
    pub pick_cancel: Rect,
    pub choices: Rect,
    pub first_choice: usize,
    /// Hit targets are offsets in Preview.lines, even when two revisions share a screen row.
    detail_rows: Vec<[Option<usize>; 2]>,
    gutter: Option<u16>,
}

impl Areas {
    pub(super) fn files_and_patch_width(&self) -> u16 {
        // The hit areas exclude the two borders of each pane.
        self.files.width + self.detail.width + 4
    }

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
                Rect::new(gutter.x, gutter.y, 4, 1),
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
pub(super) fn trust_prompt(frame: &mut Frame, path: &str, opening: bool) -> (Rect, Rect) {
    let area = frame.area();
    let p = Palette::new(Theme::default());
    let width = area.width.saturating_sub(4).min(100);
    let inner = width.saturating_sub(4) as usize;
    let text = format!(
        "{path}\n\nGit filters and hooks in this project can run code with your permissions.\nTrust this repository and its linked worktrees? Remember this checkout."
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
    if opening {
        frame.render_widget(
            Paragraph::new("Opening repository…").style(bold(p.accent)),
            Rect::new(panel.x + 2, panel.bottom() - 3, width - 4, 1),
        );
        return (Rect::default(), Rect::default());
    }
    let trust = Rect::new(panel.x + 2, panel.bottom() - 3, 20, 1);
    let exit = Rect::new(trust.right() + 1, trust.y, 11, 1);
    frame.render_widget(
        Paragraph::new(" [y] Trust and open ").style(bold(p.bg).bg(p.accent)),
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
    fn detail_title(
        &mut self,
        area: Rect,
        p: &Palette,
        columns: bool,
        controls: u16,
    ) -> Line<'static> {
        let mode = if columns { " · Before │ After" } else { "" };
        let Some(path) = self.selected_path() else {
            return Line::from(Span::styled(
                format!(" {}{mode} ", plain(&self.preview.title)),
                bold(p.fg),
            ));
        };
        let changes = self.place.tab == Tab::Changes;
        let image = image_path(path);
        let title = if changes { path } else { &self.preview.title }.to_owned();
        let mut spans = Vec::new();
        let mut x = area.x + 1;
        if changes {
            let layer = format!(" {:?} ", self.place.layer);
            let width = layer.width() as u16;
            self.areas
                .buttons
                .push((Rect::new(x, area.y, width, 1), Action::Layer));
            spans.push(Span::styled(layer, bold(p.fg)));
            x += width;
        }
        let copy = if self.icons { "  Y " } else { " Copy Y " };
        let width = copy.width() as u16;
        self.areas
            .buttons
            .push((Rect::new(x, area.y, width, 1), Action::CopyPath));
        spans.push(Span::styled(copy, bold(p.accent).bg(p.panel)));
        x += width;
        let end = area.right() - 1 - controls;
        if image && end.saturating_sub(x) >= 12 {
            let label = " Image i ";
            let width = label.width() as u16;
            self.areas
                .buttons
                .push((Rect::new(x, area.y, width, 1), Action::File("image")));
            spans.push(Span::styled(label, bold(p.bg).bg(p.accent)));
            x += width;
        }
        let room = usize::from(end.saturating_sub(x)).saturating_sub(mode.width() + 2);
        let title = desktop::clipped(&title, room);
        spans.push(Span::styled(format!(" {title}{mode} "), bold(p.fg)));
        Line::from(spans)
    }

    pub(super) fn draw(&mut self, frame: &mut Frame) {
        let p = Palette::new(self.theme());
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
        if self.picker.is_some() {
            if self.confirm.is_some() {
                self.draw_confirmation(frame, area, &p);
            } else {
                self.draw_pick(frame, area, &p);
            }
            return;
        }
        if self.resolver.is_some() {
            self.draw_resolver(frame, area, &p);
            self.draw_confirmation(frame, area, &p);
            return;
        }
        self.toolbar(frame, area, &p);
        let top = self.areas.tabs.bottom();
        if let Some(topic) = self.place.help {
            let body = Rect::new(0, top, area.width, area.height - top);
            self.draw_help(frame, body, &p, topic);
            self.draw_overlays(frame, area, body, &p);
            return;
        }
        let mut body = Rect::new(0, top, area.width, area.height - top - 2);
        if let Some(c) = self.place.comparison.clone() {
            self.compare_header(frame, &mut body, &p, &c);
        }
        let browsing = self.place.tab.browser();
        if browsing {
            body = self.draw_history(frame, body, &p);
        }
        let compact = self.place.zoom
            || body.width < 60
            || (body.width < 98 && !self.selected_path().is_some_and(image_path));
        let only_detail = browsing || self.place.tab == Tab::Page || (self.place.focus && compact);
        let only_list = body.width == 0 || !only_detail && compact;
        let split = if only_detail {
            0
        } else if only_list {
            body.width
        } else {
            let min = if self.place.tab == Tab::Changes {
                11
            } else {
                23
            };
            ((body.width as u32 * self.width() as u32 / 100) as u16).clamp(min, body.width - 37)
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
                let editing = self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft);
                let form_h = self.commit_height(list, editing);
                list.height -= form_h;
                if !editing {
                    let form = Rect::new(0, list.bottom(), split, form_h);
                    self.commit_box(frame, form, &p);
                }
            }
            let inner = block.inner(list);
            self.areas.list = inner;
            frame.render_widget(block, list);
            self.draw_list_scrollbar(frame, &p);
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
                    &self.loading_label()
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
                    self.draw_change(
                        frame,
                        line,
                        &p,
                        c,
                        self.place.highlight.contains(c, on),
                        full_labels,
                    );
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
            let patch = self.preview.source.is_patch() || untracked;
            let code = patch
                || matches!(
                    self.preview.source,
                    syntax::Source::File(..) | syntax::Source::Blame(_)
                );
            self.areas.show_numbers = match self.line_numbers() {
                LineNumbers::Focus => self.place.focus,
                LineNumbers::Off => false,
                LineNumbers::Always => code || self.place.focus,
            };
            self.preview.syntax.prepare(p.theme, || {
                syntax::Input::lines(
                    &self.ws.repo.root,
                    &self.preview.source,
                    &self.preview.lines,
                )
            });
            let can_split = (self.place.split || browsing)
                && detail.width >= 56
                && patch
                && (untracked
                    || self
                        .preview
                        .lines
                        .iter()
                        .any(|line| line.starts_with("@@ -")));
            let columns = self.place.split && can_split;
            let wrap_button = code && detail.width >= 37;
            let controls = 10 * u16::from(browsing && can_split) + 10 * u16::from(wrap_button);
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(style(if self.place.focus { p.accent } else { p.muted }))
                .title(self.detail_title(detail, &p, columns, controls));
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
            if wrap_button {
                self.button(
                    frame,
                    Rect::new(detail.right() - controls - 1, detail.y, 10, 1),
                    if self.place.wrap {
                        "Unwrap W"
                    } else {
                        "Wrap W"
                    },
                    if self.place.wrap {
                        bold(p.bg).bg(p.accent)
                    } else {
                        style(p.accent).bg(p.panel)
                    },
                    Action::Command("wrap".into()),
                );
            }
            if let Some(picture) = &self.preview.picture {
                if self.menu.is_none()
                    && self.editor.is_none()
                    && self.confirm.is_none()
                    && self.drag.is_none()
                    && inner.width >= 4
                    && inner.height >= 2
                {
                    self.areas.image = inner;
                    self.images.render(frame, picture, inner);
                } else if inner.width < 4 || inner.height < 2 {
                    frame.render_widget(picture.as_ref(), inner);
                }
            } else if browsing && self.busy.is_some() {
                frame.render_widget(
                    Paragraph::new(self.loading_label()).style(style(p.muted)),
                    inner,
                );
            } else {
                self.draw_text(frame, &p, columns, patch, code, picks.as_ref());
            }
        }
        let info = if let Some(error) = &self.ws.unavailable {
            format!("  Read-only · {error}")
        } else if !self.notice.is_empty() {
            format!("  {}", self.notice)
        } else if self.place.tab == Tab::Changes
            && !self.place.focus
            && self.place.highlight.count() > 1
        {
            let prefix = format!("  {} files selected", self.place.highlight.count());
            let actions = "   ; Actions   s Stage   u Unstage   Y Copy paths   Ctrl+A Select all";
            let mut line = row(area, area.height - 2);
            line.x += prefix.width() as u16;
            line.width = area.right().saturating_sub(line.x);
            self.areas.shortcuts(line, actions);
            prefix + actions
        } else {
            let hints = self.hints();
            self.areas.shortcuts(row(area, area.height - 2), hints);
            hints.to_string()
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
        } else if area.width < 67 {
            " Ctrl+P palette  F9 menu  ? help"
        } else if area.width < 105 {
            " Ctrl+P palette   F9 menu   F2 repos   ; actions   ? help"
        } else {
            " Ctrl+P palette   F9 menu   F2 repos   F3 switch   F4 sync   F5 fetch   F6 branches   ; actions   : commands   ? help   Tab focus   Esc back   q quit "
        };
        let ai = if self.ai_task.is_some() {
            " AI working ·  :stop-ai "
        } else if let Some(s) = &self.suggestion {
            if s.origin == self.ws.repo && s.key == draft_key(&self.ws) {
                " AI ready ·  Space c "
            } else {
                " AI ready in other checkout "
            }
        } else {
            ""
        };
        let mut status = Line::from(vec![
            Span::styled(mode, bold(p.bg).bg(p.accent)),
            Span::styled(
                ai,
                bold(if self.ai_task.is_some() {
                    p.accent
                } else {
                    p.good
                }),
            ),
        ]);
        let footer = row(area, area.height - 1);
        let left = footer.x + mode.width() as u16;
        self.areas.shortcuts(
            Rect::new(left, footer.y, footer.right().saturating_sub(left), 1),
            ai,
        );
        let x = footer.x + status.width() as u16;
        self.areas.shortcuts(
            Rect::new(x, footer.y, footer.right().saturating_sub(x), 1),
            label,
        );
        status.spans.push(Span::styled(label, style(p.muted)));
        frame.render_widget(Paragraph::new(status), footer);
        if self.editor.is_some() {
            self.areas.shortcuts.retain(|(rect, _)| rect.y < top);
            let keys = " Enter submit   Esc cancel   F9 menu";
            frame.render_widget(
                Paragraph::new(keys).style(style(p.muted).bg(p.panel)),
                footer,
            );
            self.areas.shortcuts(footer, keys);
        }
        self.draw_overlays(frame, area, body, &p);
    }

    fn draw_overlays(&mut self, frame: &mut Frame, area: Rect, body: Rect, p: &Palette) {
        if self.editor.as_ref().is_some_and(|e| e.mode != Mode::Draft) {
            self.areas.scrollbars.clear();
        }
        if self.editor.as_ref().is_some_and(|e| e.mode == Mode::Draft) {
            self.draw_composer(frame, body, p);
        } else if let Some(editor) = &mut self.editor
            && !(self.place.help.is_some() && editor.mode == Mode::Find)
        {
            let h = 3;
            let popup = Rect::new(1, area.height - h - 1, area.width - 2, h);
            // The input covers the normal notice row. Keep validation errors visible.
            if matches!(editor.mode, Mode::Binding(_)) && !self.notice.is_empty() {
                self.areas
                    .shortcuts
                    .retain(|(rect, _)| rect.y != area.bottom() - 1);
                frame.render_widget(
                    Paragraph::new(plain(&self.notice)).style(style(p.bad).bg(p.panel)),
                    row(area, area.height - 1),
                );
            }
            let choices = editor.choices();
            if !choices.is_empty() {
                let count = choices.len().min(6).min(popup.y.saturating_sub(2) as usize);
                let first = editor
                    .choice_scroll
                    .position(editor.choice, choices.len(), count);
                let menu = Rect::new(
                    popup.x + 1,
                    popup.y - count as u16,
                    popup.width - 2,
                    count as u16,
                );
                self.areas.choices = menu;
                self.areas.first_choice = first;
                frame.render_widget(Clear, menu);
                self.areas
                    .scrollbar(frame, p, ScrollPane::Choices, menu, first, choices.len());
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
            self.areas.shortcuts.clear();
            self.draw_menu(frame, area, p);
        }
        self.draw_confirmation(frame, area, p);
    }
    fn draw_confirmation(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        if let Some(confirm) = &mut self.confirm {
            self.areas.scrollbars.clear();
            let opens_project = confirm.opens_project();
            self.areas.shortcuts.clear();
            self.areas.buttons.clear();
            let popup = Rect::new(2, 1, area.width - 4, area.height - 2);
            frame.render_widget(Clear, popup);
            let block = Block::default()
                .borders(Borders::ALL)
                .title(if opens_project {
                    " Open project · Enter/Y/Н · Esc "
                } else {
                    " Review action · Y confirm · Esc cancel · ↑↓ scroll "
                })
                .style(style(p.fg).bg(p.panel))
                .border_style(bold(p.accent));
            self.areas.prompt = block.inner(popup);
            let message = clean(&confirm.message);
            let resolve = confirm.args.first().is_some_and(|cmd| cmd == "resolve");
            let patch = !resolve && message.contains("\n@@ -");
            confirm.syntax.prepare(p.theme, || {
                let source = if resolve {
                    syntax::Source::File(confirm.args.get(1)?.clone(), 3)
                } else {
                    syntax::Source::Patch
                };
                syntax::Input::text(&self.ws.repo.root, &source, &message, patch)
            });
            let colors = &confirm.syntax.colors;
            if patch {
                frame.render_widget(block, popup);
                let area = self.areas.prompt;
                let rows = wrap_rows(&message, area.width as usize);
                let start = usize::from(confirm.scroll).min(rows.len());
                let end = (start + usize::from(area.height)).min(rows.len());
                diff::Highlights::render_wrapped(
                    frame,
                    area,
                    p,
                    &message,
                    &rows[start..end],
                    colors,
                    false,
                );
            } else {
                let body = if colors.is_empty() {
                    Paragraph::new(message)
                } else {
                    let marks = diff::Highlights::default();
                    Paragraph::new(
                        message
                            .split('\n')
                            .enumerate()
                            .map(|(i, line)| marks.paint(i, line, 0, p, colors.runs(i, false)))
                            .collect::<Vec<_>>(),
                    )
                };
                frame.render_widget(
                    body.wrap(Wrap { trim: false })
                        .scroll((confirm.scroll, 0))
                        .block(block),
                    popup,
                );
            }
            let y = popup.bottom() - 1;
            self.button(
                frame,
                Rect::new(popup.x + 2, y, 13, 1),
                if opens_project {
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
