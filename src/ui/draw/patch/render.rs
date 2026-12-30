use super::*;

impl PatchView {
    fn draw_bar(&self, frame: &mut Frame, p: &Palette, area: Rect, id: usize, areas: &mut Areas) {
        let gap = &self.gaps[id];
        let [top, bottom] = self.shown(id);
        let left = gap.len() - top - bottom;
        let mut x = area.x;
        frame.render_widget(Block::default().style(style(p.muted).bg(p.panel)), area);
        let mut button = |label: &str, action| {
            let width = (label.width() as u16).min(area.right().saturating_sub(x));
            let hit = Rect::new(x, area.y, width, 1);
            frame.render_widget(
                Paragraph::new(label).style(bold(p.accent).bg(p.select)),
                hit,
            );
            areas.folds.push((hit, id, action));
            x += width + 1;
        };
        if left > 0 {
            let n = left.min(STEP);
            button(&format!(" ↓{n} "), Fold::Top);
            button(&format!(" ↑{n} "), Fold::Bottom);
            button(" All ", Fold::All);
        }
        if top + bottom > 0 {
            button(" Fold ", Fold::Close);
        }
        let caption = if left > 0 {
            format!("{left} hidden")
        } else {
            format!("{} unchanged lines", gap.len())
        };
        if x < area.right() {
            frame.render_widget(
                Paragraph::new(caption).style(style(p.muted).bg(p.panel)),
                Rect::new(x, area.y, area.right() - x, 1),
            );
        }
    }
}

impl App {
    pub(in crate::ui::draw) fn draw_text(
        &mut self,
        frame: &mut Frame,
        p: &Palette,
        columns: bool,
        patch: bool,
        code: bool,
        picks: Option<&selection::LineMarks>,
    ) {
        let area = self.areas.detail;
        let untracked = picks.is_some_and(|p| p.untracked);
        let format = Format {
            width: area.width,
            columns,
            wrap: code && self.place.wrap,
            checks: picks.is_some(),
            numbers: self.areas.show_numbers,
            untracked,
        };
        let preview = &mut self.preview;
        // Give untracked lines display-only '+' markers without changing their source indices.
        let lines = if untracked {
            preview.additions.get_or_init(|| {
                std::iter::once(format!(
                    "@@ -0,0 +1,{} @@ Untracked",
                    preview.lines.len() - 1
                ))
                .chain(preview.lines.iter().skip(1).map(|s| format!("+{s}")))
                .collect()
            })
        } else {
            &preview.lines
        };
        let view = &mut preview.view;
        let place = &mut self.place;
        view.prepare(format, lines, place, area.height.into());
        let rows = view.rows.as_ref().unwrap();
        let top = place.top;
        let visible = top..(top + area.height as usize).min(rows.height);
        let gutter = area.x + area.width / 2;
        self.areas.gutter = columns.then_some(gutter);
        self.areas.text_view = true;
        self.areas
            .scrollbar(frame, p, ScrollPane::Detail, area, top, rows.height);
        let pairs = visible.clone().filter_map(|y| match rows.get(y).content {
            Content::Patch(i) => Some(rows.pair(i)),
            _ => None,
        });
        let indices = pairs.clone().flat_map(Pair::indices).flatten();
        let from = indices.clone().min().unwrap_or(0);
        let to = indices.max().map_or(0, |i| i + 1);
        let marks = if patch {
            diff::Highlights::viewport(lines, from..to, visible.len(), pairs)
        } else {
            diff::Highlights::default()
        };
        let numbers = (patch && !columns).then(|| diff::numbers(lines, from..to));
        let skip = match preview.source {
            syntax::Source::File(_, offset) => offset,
            _ => 0,
        };
        let current = view.cursor(place, rows);
        let cursor_on_patch = rows.height > 0 && rows.get(current).content.gap().is_none();
        for y in visible {
            let line = row(area, (y - top) as u16);
            let visual = rows.get(y);
            let mut hits = [None; 2];
            if let Content::Bar(id) = visual.content {
                view.draw_bar(frame, p, line, id, &mut self.areas);
                self.areas.detail_rows.push(hits);
                continue;
            }
            let pair = match visual.content {
                Content::Patch(i) => Some(rows.pair(i)),
                _ => None,
            };
            let divided = columns && !matches!(pair, Some(Pair::Header(_)));
            if divided {
                frame.render_widget(
                    Paragraph::new("│").style(style(p.muted)),
                    Rect::new(gutter, line.y, 1, 1),
                );
            }
            for side in 0..=usize::from(divided) {
                let mut cell = if !divided {
                    line
                } else if side == 0 {
                    Rect::new(line.x, line.y, gutter - line.x, 1)
                } else {
                    Rect::new(gutter + 1, line.y, line.right() - gutter - 1, 1)
                };
                let (source, number, text, marker) = match pair {
                    Some(Pair::Header(i)) => {
                        let n = if patch {
                            numbers.as_ref().and_then(|v| v[i - from])
                        } else {
                            i.checked_sub(skip).map(|n| n + 1)
                        };
                        (Some(i), n, lines[i].as_str(), "")
                    }
                    Some(Pair::Code(cells)) => {
                        let Some(c) = cells[side] else { continue };
                        let s = &lines[c.source];
                        (Some(c.source), Some(c.number), &s[1..], &s[..1])
                    }
                    None => {
                        let Content::Context(id, i) = visual.content else {
                            unreachable!()
                        };
                        let gap = &view.gaps[id];
                        let n = gap.numbers[if divided { side } else { 1 }] + i;
                        (None, Some(n), gap.line(i), " ")
                    }
                };
                let Some(range) = visual.range(if source.is_some() { side } else { 0 }, text)
                else {
                    continue;
                };
                let active = place.focus && cursor_on_patch && source == Some(place.cursor);
                let mut fg = p.fg;
                let mut bg = p.bg;
                let content = if let Some(i) = source {
                    hits[side] = Some(i);
                    let raw = &lines[i];
                    if patch {
                        fg = if raw.starts_with("@@") || raw.starts_with("diff --git") {
                            p.accent
                        } else if columns && !divided {
                            p.muted
                        } else if raw.starts_with('+') {
                            p.good
                        } else if raw.starts_with('-') {
                            p.bad
                        } else {
                            p.fg
                        };
                    }
                    bg = if place
                        .anchor
                        .is_some_and(|a| (a.min(place.cursor)..=a.max(place.cursor)).contains(&i))
                    {
                        p.select
                    } else if active {
                        p.panel
                    } else {
                        marks.tint(i, p).unwrap_or(p.bg)
                    };
                    marks.paint(
                        i,
                        &text[range.clone()],
                        // Plain files and split cells already exclude the patch marker.
                        range.start + usize::from(divided || !patch),
                        p,
                        preview.syntax.colors.runs(i, divided && side == 0),
                    )
                } else {
                    if place.focus && y == current {
                        bg = p.panel;
                    }
                    let Content::Context(id, i) = visual.content else {
                        unreachable!()
                    };
                    diff::Highlights::default().paint(
                        i,
                        &text[range.clone()],
                        range.start + 1,
                        p,
                        preview.syntax.colors.context(id, i, divided && side == 0),
                    )
                };
                if !columns || divided {
                    let margin = rows.margin;
                    if let Some(picks) = picks {
                        if visual.part == 0
                            && let Some(i) = source
                        {
                            self.areas.line_check(
                                frame,
                                Rect::new(
                                    cell.x,
                                    cell.y,
                                    if format.numbers { margin + 4 } else { 4 },
                                    1,
                                ),
                                i,
                                picks.at(i, &lines[i]),
                                bold(fg).bg(bg),
                            );
                        }
                        cell.x += 4;
                        cell.width = cell.width.saturating_sub(4);
                    }
                    if margin > 0 {
                        let label = if visual.part > 0 {
                            String::new()
                        } else if divided {
                            if format.numbers {
                                format!(
                                    "{:>width$}{marker} ",
                                    number.unwrap(),
                                    width = usize::from(margin - 2)
                                )
                            } else {
                                format!("{marker} ")
                            }
                        } else {
                            number.map_or_else(String::new, |n| {
                                format!("{n:>width$} ", width = usize::from(margin - 1))
                            })
                        };
                        let paint = if active && divided {
                            bold(p.bg).bg(p.accent)
                        } else if active {
                            style(p.accent).bg(bg)
                        } else {
                            style(if divided && marker != " " {
                                fg
                            } else {
                                p.muted
                            })
                            .bg(bg)
                        };
                        frame.render_widget(
                            Paragraph::new(label).style(paint),
                            Rect::new(cell.x, cell.y, margin, 1),
                        );
                        cell.x += margin;
                        cell.width = cell.width.saturating_sub(margin);
                    }
                    if !divided && source.is_none() {
                        cell.x += 1;
                        cell.width = cell.width.saturating_sub(1);
                    }
                }
                frame.render_widget(
                    Paragraph::new(content)
                        .style(style(fg).bg(bg))
                        .scroll((0, place.horizontal)),
                    cell,
                );
                if patch && number.is_some() {
                    // This is the final code rectangle, after checkboxes and numbers.
                    // Only unified patch rows still have a marker in their text.
                    let prefix = usize::from(!divided && source.is_some());
                    let marker = u16::from(prefix == 1 && range.start == 0);
                    let indent = marker.saturating_sub(place.horizontal);
                    cell.x += indent;
                    cell.width = cell.width.saturating_sub(indent);
                    let hit = TextHit {
                        area: cell,
                        side,
                        line: match source {
                            Some(i) => Content::Patch(i),
                            None => visual.content,
                        },
                        bytes: range.start.saturating_sub(prefix)..range.end.saturating_sub(prefix),
                        scroll: place.horizontal.saturating_sub(marker),
                    };
                    if let Some(selected) = &view.text {
                        hit.highlight(frame, p, selected, &text[prefix..]);
                    }
                    self.areas.text_hits.push(hit);
                }
            }
            if !divided {
                hits[1] = hits[0];
            }
            self.areas.detail_rows.push(hits);
        }
    }
}
