use super::*;
use crate::ui::resolve::{Resolver, View};
use forkrock::ops::conflict::{Choice, Take};

fn controls(
    frame: &mut Frame,
    p: &Palette,
    s: &mut Resolver,
    line: Rect,
    items: &[(KeyCode, &str, bool)],
) {
    let mut x = line.x;
    for &(key, title, enabled) in items {
        let w = title.width() as u16 + 2;
        if x + w > line.right() {
            break;
        }
        let rect = Rect::new(x, line.y, w, 1);
        let style = if enabled {
            s.buttons.push((rect, key));
            if matches!(key, KeyCode::Enter | KeyCode::Char('c')) {
                bold(p.bg).bg(p.accent)
            } else if matches!(key, KeyCode::Char('d' | 'A' | 'S')) {
                style(p.bad).bg(p.panel)
            } else {
                style(p.fg).bg(p.panel)
            }
        } else {
            style(p.muted)
        };
        frame.render_widget(Paragraph::new(format!(" {title} ")).style(style), rect);
        x += w;
    }
}

fn files(frame: &mut Frame, p: &Palette, s: &mut Resolver, area: Rect) {
    let block = Block::default()
        .title(" Unresolved ")
        .borders(Borders::ALL)
        .border_style(style(p.muted));
    s.list = block.inner(area);
    let top = s
        .list_scroll
        .position(s.selected, s.paths.len(), s.list.height as usize);
    frame.render_widget(block, area);
    for (n, path) in s
        .paths
        .iter()
        .enumerate()
        .skip(top)
        .take(s.list.height as usize)
    {
        let chosen = n == s.selected;
        let file = plain(&path.path.to_string_lossy());
        let title = format!(
            "{} {} {}",
            if chosen { "›" } else { " " },
            path.xy,
            crop_right(&file, s.list.width.saturating_sub(6) as usize)
        );
        frame.render_widget(
            Paragraph::new(title).style(if chosen {
                bold(p.fg).bg(p.select)
            } else {
                style(p.fg)
            }),
            row(s.list, (n - top) as u16),
        );
    }
}

fn contents(frame: &mut Frame, p: &Palette, s: &Resolver, area: Rect) {
    if !s.issue.is_empty() {
        frame.render_widget(
            Paragraph::new(clean(&s.issue))
                .wrap(Wrap { trim: false })
                .style(style(p.accent)),
            area,
        );
        return;
    }
    let paired = s.columns.len() == 2;
    let marks = match s.columns.as_slice() {
        [(_, old), (_, new)] => diff::Highlights::pair(old, new),
        [(_, lines)] if s.view == View::Index => {
            diff::Highlights::lines(lines, s.scroll..s.scroll + area.height as usize)
        }
        _ => diff::Highlights::default(),
    };
    for (i, (title, lines)) in s.columns.iter().enumerate() {
        let start = if i == 1 { s.columns[0].1.len() } else { 0 };
        let mut pane = area;
        if paired {
            pane.width = area.width / 2;
            if i == 1 {
                pane.x += pane.width;
                pane.width = area.right() - pane.x;
            }
        }
        let block = Block::default()
            .title(Span::styled(format!(" {title} "), bold(p.accent)))
            .borders(Borders::ALL)
            .border_style(style(p.muted));
        let inner = block.inner(pane);
        frame.render_widget(block, pane);
        for (i, line) in lines
            .iter()
            .skip(s.scroll)
            .take(inner.height as usize)
            .enumerate()
        {
            let marker = line.starts_with("<<<<<<<")
                || line.starts_with(">>>>>>>")
                || line.starts_with("|||||||")
                || line == "=======";
            let fg = if s.view == View::Index && line.starts_with('+') {
                p.good
            } else if s.view == View::Index && line.starts_with('-') || marker {
                p.bad
            } else {
                p.fg
            };
            frame.render_widget(
                Paragraph::new(marks.paint(
                    start + s.scroll + i,
                    line,
                    usize::from(paired),
                    p,
                    if marker {
                        &[]
                    } else {
                        s.syntax.colors.runs(start + s.scroll + i, false)
                    },
                ))
                .scroll((0, s.horizontal))
                .style(style(fg).bg(marks.tint(s.scroll + i, p).unwrap_or(p.bg))),
                row(inner, i as u16),
            );
        }
    }
}

impl App {
    pub(super) fn draw_resolver(&mut self, frame: &mut Frame, area: Rect, p: &Palette) {
        use KeyCode::*;
        let glyph = self.icon(" ");
        let Some(s) = self.resolver.as_mut() else {
            return;
        };
        s.list = Rect::default();
        s.buttons.clear();
        let wide = area.width >= 82;
        let op = s.op.unwrap_or("index");
        let banner = if wide {
            format!(
                " {glyph}Resolve · {op} · {} unresolved · {}",
                s.paths.len(),
                plain(&self.ws.status.branch)
            )
        } else {
            format!(" Resolve {op} · {}", s.paths.len())
        };
        frame.render_widget(
            Paragraph::new(banner).style(bold(p.accent).bg(p.panel)),
            row(area, 0),
        );
        let reload = if wide { "F5 Reload" } else { "F5" };
        controls(
            frame,
            p,
            s,
            Rect::new(
                area.width - if wide { 22 } else { 11 },
                0,
                if wide { 22 } else { 11 },
                1,
            ),
            &[
                (F(5), reload, true),
                (Esc, if wide { "Esc Back" } else { "Esc" }, true),
            ],
        );
        let mut body = Rect::new(0, 2, area.width, area.height - 6);
        if wide && !s.paths.is_empty() {
            let width = (area.width / 4).clamp(23, 43);
            files(frame, p, s, Rect::new(0, body.y, width, body.height));
            self.areas.scrollbar(
                frame,
                p,
                ScrollPane::Conflicts,
                s.list,
                s.list_scroll.top,
                s.paths.len(),
            );
            body.x += width;
            body.width -= width;
        }
        let mut mark = String::new();
        let mut have_blocks = false;
        let mut apply = false;
        let mut left = false;
        let mut right = false;
        let mut disk = false;
        if let Some(file) = &s.file {
            have_blocks = !file.blocks().is_empty();
            left = file.has_side(true);
            right = file.has_side(false);
            disk = file.has_file();
            apply = file.ready();
            let (a, b) = s.labels();
            mark = match file.choice() {
                Choice::Left => format!("File · {a}"),
                Choice::Right => format!("File · {b}"),
                Choice::Delete => "Delete".into(),
                Choice::Manual => "Working file".into(),
                Choice::Blocks if have_blocks => {
                    let chosen = match file.picks()[s.block] {
                        Some(Take::Left) => a,
                        Some(Take::Right) => b,
                        Some(Take::Both) => "Both",
                        None => "?",
                    };
                    format!(
                        "Block {}/{} · L{} · {chosen}",
                        s.block + 1,
                        file.blocks().len(),
                        file.blocks()[s.block].line
                    )
                }
                Choice::Blocks => "File".into(),
            };
        }
        let path = if let Some(c) = s.paths.get(s.selected) {
            format!(
                "{} · ↑↓ {}/{} {} {}",
                mark,
                s.selected + 1,
                s.paths.len(),
                c.xy,
                plain(&c.path.to_string_lossy())
            )
        } else {
            format!("Review the entire {op} result before continuing")
        };
        frame.render_widget(Paragraph::new(path).style(bold(p.fg)), row(area, 1));
        s.syntax.prepare(p.theme, || {
            if s.view == View::Index {
                syntax::Input::lines(
                    &self.ws.repo.root,
                    &syntax::Source::Patch,
                    &s.columns.first()?.1,
                )
            } else {
                syntax::Input::conflict(&self.ws.repo.root, s.file.as_ref()?.path(), &s.columns)
            }
        });
        let detail = Rect::new(body.x + 1, body.y + 1, body.width - 2, body.height - 2);
        let lines = s.line_count();
        s.scroll = s
            .scroll
            .min(lines.saturating_sub(usize::from(detail.height)));
        contents(frame, p, s, body);
        if s.issue.is_empty() {
            self.areas.scrollbar(
                frame,
                p,
                ScrollPane::ConflictPreview,
                detail,
                s.scroll,
                lines,
            );
        }
        let y = area.height - 4;
        if s.file.is_some() {
            if have_blocks {
                controls(
                    frame,
                    p,
                    s,
                    row(area, y),
                    &[
                        (Char('['), if wide { "[ Prev" } else { "[" }, true),
                        (Char(']'), if wide { "] Next" } else { "]" }, true),
                        (Char('1'), "1 Left", true),
                        (Char('2'), "2 Right", true),
                        (Char('3'), "3 Both", true),
                        (Char('0'), if wide { "0 Clear" } else { "0" }, true),
                    ],
                );
            } else {
                frame.render_widget(
                    Paragraph::new(" Choose a file version or edit manually").style(style(p.muted)),
                    row(area, y),
                );
            }
            controls(
                frame,
                p,
                s,
                row(area, y + 1),
                &[
                    (Char('o'), if wide { "o Left file" } else { "o Left" }, left),
                    (
                        Char('t'),
                        if wide { "t Right file" } else { "t Right" },
                        right,
                    ),
                    (Char('d'), if wide { "d Delete" } else { "d Del" }, true),
                    (
                        Char('m'),
                        if wide {
                            "m Mark working file"
                        } else {
                            "m Manual"
                        },
                        disk,
                    ),
                    (Char('v'), if wide { "v Versions" } else { "v" }, true),
                    (Char('b'), if wide { "b Base" } else { "b" }, true),
                ],
            );
            controls(
                frame,
                p,
                s,
                row(area, y + 2),
                &[
                    (Char('r'), if wide { "r Result" } else { "r View" }, true),
                    (
                        Char('e'),
                        if wide { "e Open editor" } else { "e Edit" },
                        disk,
                    ),
                    (Char('g'), if wide { "g Mergetool" } else { "g Tool" }, true),
                    (
                        Enter,
                        if wide {
                            "Enter Review & apply"
                        } else {
                            "Enter Apply"
                        },
                        apply,
                    ),
                ],
            );
        } else if s.paths.is_empty() {
            controls(
                frame,
                p,
                s,
                row(area, y + 1),
                &[
                    (Char('i'), "i Review index", true),
                    (
                        Char('c'),
                        "c Continue",
                        s.op.is_some() && s.index_stamp.is_some(),
                    ),
                ],
            );
        }
        if s.op.is_some() {
            let can_skip = op != "merge";
            controls(
                frame,
                p,
                s,
                row(area, y + 3),
                &[
                    (Char('A'), "A Abort", true),
                    (Char('S'), "S Skip", can_skip),
                ],
            );
        }
        if self.notice.is_empty() {
            let keys = if wide {
                "PgUp/PgDn scroll   ← → pan   F5 discard choices & reload"
            } else {
                "PgUp/Dn   ← →"
            };
            self.areas
                .shortcuts(Rect::new(19, y + 3, area.width - 19, 1), keys);
            frame.render_widget(
                Paragraph::new(keys).style(style(p.muted)),
                Rect::new(19, y + 3, area.width - 19, 1),
            );
        } else {
            frame.render_widget(
                Paragraph::new(plain(&self.notice)).style(style(p.accent)),
                Rect::new(19, y + 3, area.width - 19, 1),
            );
        }
    }
}
