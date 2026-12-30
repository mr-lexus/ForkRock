//! Map terminal rows to the immutable Git patch. Only gaps and wrapped lines
//! need extra entries. Scrolling a large expanded block visits one screenful.
use super::*;
use split::{Layout, Pair};
use std::ops::Range;
pub(super) use text::TextHit;

const STEP: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fold {
    Top,
    Bottom,
    All,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    Patch(usize),
    Context(usize, usize),
    Bar(usize),
}

impl Content {
    fn advance(self, n: usize) -> Self {
        match self {
            Self::Patch(i) => Self::Patch(i + n),
            Self::Context(id, i) => Self::Context(id, i + n),
            Self::Bar(id) => Self::Bar(id),
        }
    }

    fn gap(self) -> Option<usize> {
        match self {
            Self::Patch(_) => None,
            Self::Context(id, _) | Self::Bar(id) => Some(id),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Format {
    pub width: u16,
    pub columns: bool,
    pub wrap: bool,
    pub checks: bool,
    pub numbers: bool,
    pub untracked: bool,
}

struct Band {
    at: usize,
    content: Content,
    // Byte ranges in the unmodified text of each column, only for continuations.
    parts: Option<Box<[Vec<Range<usize>>; 2]>>,
}

struct Rows {
    format: Format,
    split: Option<Layout>,
    margin: u16,
    height: usize,
    max_x: u16,
    bands: Vec<Band>,
    // The start of each contiguous range of original patch rows.
    starts: Vec<(usize, usize)>,
}

impl Rows {
    fn new(format: Format, lines: &[String], view: &PatchView) -> Self {
        let split = format.columns.then(|| Layout::new(lines));
        let count = split.as_ref().map_or(lines.len(), |s| s.height);
        let margin = if format.numbers {
            let last = lines
                .iter()
                .filter_map(|s| diff::hunk(s))
                .flat_map(|h| h.map(|(n, count)| n.saturating_add(count.saturating_sub(1))))
                .chain(
                    view.gaps
                        .iter()
                        .flat_map(|g| g.numbers.map(|n| n + g.len() - 1)),
                )
                .max()
                .unwrap_or(lines.len())
                .max(1);
            (last.ilog10() as u16 + 2 + u16::from(format.columns)).max(6)
        } else if format.columns {
            2
        } else {
            0
        };
        let mut rows = Self {
            format,
            split,
            margin,
            height: 0,
            max_x: 0,
            bands: vec![],
            starts: vec![],
        };
        let mut begin = 0;
        for (id, gap) in view.gaps.iter().enumerate() {
            let end = if gap.insert == lines.len() {
                count
            } else {
                rows.base(gap.insert)
            };
            rows.add(Content::Patch(begin), end - begin, lines, view);
            let [top, bottom] = view.shown(id);
            if top + bottom == gap.len() {
                rows.bar(id);
                rows.add(Content::Context(id, 0), gap.len(), lines, view);
                rows.bar(id);
            } else {
                rows.add(Content::Context(id, 0), top, lines, view);
                rows.bar(id);
                rows.add(
                    Content::Context(id, gap.len() - bottom),
                    bottom,
                    lines,
                    view,
                );
            }
            begin = end;
        }
        rows.add(Content::Patch(begin), count - begin, lines, view);
        rows
    }

    fn base(&self, source: usize) -> usize {
        self.split.as_ref().map_or(source, |s| s.row_for(source))
    }

    fn row_for(&self, source: usize) -> usize {
        let row = self.base(source);
        let i = self.starts.partition_point(|&(base, _)| base <= row);
        if i == 0 {
            return 0;
        }
        let (base, at) = self.starts[i - 1];
        (at + row - base).min(self.height.saturating_sub(1))
    }

    fn bar(&mut self, id: usize) {
        self.bands.push(Band {
            at: self.height,
            content: Content::Bar(id),
            parts: None,
        });
        self.height += 1;
    }

    fn add(&mut self, first: Content, len: usize, lines: &[String], view: &PatchView) {
        let f = self.format;
        let width = if f.columns {
            (f.width - 1) / 2
        } else {
            f.width
        };
        let width = width
            .saturating_sub(self.margin + 4 * u16::from(f.checks))
            .max(1);
        let mut start = true;
        for n in 0..len {
            let content = first.advance(n);
            let (texts, width) = match content {
                Content::Patch(i) => match &self.split {
                    None => ([Some(lines[i].as_str()), None], width),
                    Some(layout) => match layout.pair(i) {
                        Pair::Header(i) => ([Some(lines[i].as_str()), None], f.width),
                        Pair::Code(cells) => {
                            (cells.map(|cell| cell.map(|c| &lines[c.source][1..])), width)
                        }
                    },
                },
                Content::Context(id, i) => {
                    let s = view.gaps[id].line(i);
                    (
                        [Some(s), None],
                        width.saturating_sub(u16::from(!f.columns)).max(1),
                    )
                }
                Content::Bar(_) => unreachable!(),
            };
            let mut height = 1;
            let mut parts = [Vec::new(), Vec::new()];
            for (side, text) in texts.into_iter().enumerate() {
                let Some(text) = text else { continue };
                let cols = usize::from(width);
                if text.len() <= cols && !text.contains('\t') {
                    continue;
                }
                if f.wrap {
                    parts[side] = wrap_rows(text, cols).into_iter().map(|(_, r)| r).collect();
                    height = height.max(parts[side].len());
                } else {
                    let cells = if text.contains('\t') {
                        text.replace('\t', "    ").width()
                    } else {
                        text.width()
                    };
                    self.max_x = self
                        .max_x
                        .max(cells.saturating_sub(cols).min(u16::MAX as usize) as u16);
                }
            }
            if start || height > 1 {
                if let Content::Patch(i) = content {
                    self.starts.push((i, self.height));
                }
                self.bands.push(Band {
                    at: self.height,
                    content,
                    parts: (height > 1).then(|| Box::new(parts)),
                });
            }
            start = height > 1;
            self.height += height;
        }
    }

    fn get(&self, y: usize) -> Visual<'_> {
        let band = &self.bands[self.bands.partition_point(|b| b.at <= y) - 1];
        let offset = y - band.at;
        if band.parts.is_some() {
            Visual {
                content: band.content,
                part: offset,
                parts: band.parts.as_deref(),
            }
        } else {
            Visual {
                content: band.content.advance(offset),
                part: 0,
                parts: None,
            }
        }
    }

    // Find the same context line after resizing, toggling split or changing the gutter.
    fn context_row(&self, target: Content, old_y: usize) -> Option<usize> {
        if let Content::Bar(id) = target {
            return self
                .bands
                .iter()
                .filter(|b| matches!(b.content, Content::Bar(i) if i == id))
                .map(|b| b.at)
                .min_by_key(|y| y.abs_diff(old_y));
        }
        if !matches!(target, Content::Context(..)) {
            return None;
        }
        self.bands
            .iter()
            .rev()
            .find_map(|band| match (band.content, target) {
                (Content::Context(id, start), Content::Context(wanted, line))
                    if id == wanted && start <= line =>
                {
                    Some(band.at + (line - start))
                }
                _ => None,
            })
    }

    fn pair(&self, i: usize) -> Pair {
        self.split.as_ref().map_or(Pair::Header(i), |s| s.pair(i))
    }
}

struct Visual<'a> {
    content: Content,
    part: usize,
    parts: Option<&'a [Vec<Range<usize>>; 2]>,
}

impl Visual<'_> {
    fn height(&self, side: usize) -> usize {
        self.parts.map_or(1, |parts| parts[side].len().max(1))
    }

    fn range(&self, side: usize, text: &str) -> Option<Range<usize>> {
        match self.parts {
            Some(parts) if !parts[side].is_empty() => parts[side].get(self.part).cloned(),
            _ => (self.part == 0).then_some(0..text.len()),
        }
    }
}

#[derive(Default, Clone)]
pub(in crate::ui) struct PatchView {
    pub gaps: Vec<context::Gap>,
    pub(super) shown: std::collections::BTreeMap<usize, [usize; 2]>,
    rows: Option<Arc<Rows>>,
    // Track a visual position independently of the source cursor inside a
    // wrap or a read-only gap. A search or a hunk jump changes the source.
    position: Option<(usize, usize)>,
    pending: Option<(usize, Fold, usize)>,
    // Keep preview messages compact. A gesture exists only after a code click.
    text: Option<Box<text::Selection>>,
}

impl PatchView {
    fn shown(&self, id: usize) -> [usize; 2] {
        self.shown.get(&id).copied().unwrap_or_default()
    }

    fn cursor(&self, place: &Place, rows: &Rows) -> usize {
        self.position
            .filter(|&(i, _)| i == place.cursor)
            .map_or_else(|| rows.row_for(place.cursor), |(_, y)| y)
    }

    fn move_to(&mut self, place: &mut Place, y: usize) {
        let rows = self.rows.as_ref().unwrap();
        let visual = rows.get(y);
        if let Content::Patch(i) = visual.content {
            let side =
                usize::from(rows.pair(rows.base(place.cursor)).indices()[0] != Some(place.cursor));
            let pair = rows.pair(i);
            let mut indices = pair.indices();
            if let Some(parts) = visual.parts {
                for (idx, part) in indices.iter_mut().zip(parts) {
                    if visual.part >= part.len().max(1) {
                        *idx = None;
                    }
                }
            }
            place.cursor = indices[side]
                .or(indices[1 - side])
                .unwrap_or_else(|| pair.first());
        }
        self.position = Some((place.cursor, y));
    }

    pub(in crate::ui) fn follow_source(&mut self) {
        self.position = None;
    }

    pub(in crate::ui) fn require_source(&self, place: &Place) -> Result<()> {
        if let Some(rows) = &self.rows
            && rows.height != 0
        {
            ensure!(
                rows.get(self.cursor(place, rows)).content.gap().is_none(),
                "Unchanged context · select a patch line first"
            );
        }
        Ok(())
    }

    pub(in crate::ui) fn point(&mut self, place: &Place, source: Option<usize>, offset: usize) {
        let Some(rows) = &self.rows else { return };
        let y = place.top + offset;
        if y < rows.height && (source.is_some() || rows.get(y).content.gap().is_some()) {
            self.position = Some((source.unwrap_or(place.cursor), y));
        }
    }

    pub(in crate::ui) fn step(&mut self, place: &mut Place, delta: isize) -> bool {
        let Some(rows) = &self.rows else { return false };
        if rows.height == 0 || place.anchor.is_some() || (!rows.format.wrap && self.gaps.is_empty())
        {
            self.position = None;
            return false;
        }
        let at = self.cursor(place, rows);
        let to = at.saturating_add_signed(delta).min(rows.height - 1);
        // Visit both halves of a replacement in patch order, even when
        // removal and addition share a screen row.
        if rows.format.columns
            && delta.unsigned_abs() == 1
            && let Content::Patch(i) = rows.get(at).content
        {
            let next = place.cursor.saturating_add_signed(delta);
            let side = usize::from(rows.pair(i).indices()[0] != Some(place.cursor));
            let target = rows.get(to);
            let staying = to != at
                && matches!(target.content, Content::Patch(j) if j==i)
                && target.part < target.height(side);
            let next_pair = rows.pair(rows.base(next)).indices();
            if !staying
                && next != place.cursor
                && next_pair.contains(&Some(next))
                && (target.content.gap().is_none() || rows.base(next) == i)
            {
                let mut dest = rows.row_for(next);
                if delta < 0 {
                    let side = usize::from(next_pair[0] != Some(next));
                    dest += rows.get(dest).height(side) - 1;
                }
                place.cursor = next;
                self.position = Some((next, dest));
                return true;
            }
        }
        self.move_to(place, to);
        true
    }

    pub(super) fn scroll(&mut self, place: &mut Place, top: usize, last: usize) {
        let Some(rows) = &self.rows else { return };
        let y = self.cursor(place, rows).clamp(top, last);
        place.top = top;
        self.move_to(place, y);
    }

    fn fold(&mut self, id: usize, action: Fold, offset: usize) {
        let Some(gap) = self.gaps.get(id) else { return };
        self.text = None;
        let shown = self.shown.entry(id).or_default();
        let step = STEP.min(gap.len() - shown[0] - shown[1]);
        match action {
            Fold::Top => shown[0] += step,
            Fold::Bottom => shown[1] += step,
            Fold::All => *shown = [gap.len(), 0],
            Fold::Close => *shown = [0, 0],
        }
        self.pending = Some((id, action, offset));
        self.rows = None;
        self.position = None;
    }
}

impl App {
    pub(in crate::ui) fn diff_wheel(&mut self, m: event::MouseEvent, pos: Position) -> bool {
        use MouseEventKind::*;
        if !self.areas.detail.contains(pos)
            || self.menu.is_some()
            || self.editor.is_some()
            || self.confirm.is_some()
            || self.picker.is_some()
            || self.resolver.is_some()
            || !self.areas.text_view
        {
            return false;
        }
        let shift = m.modifiers.contains(KeyModifiers::SHIFT);
        let right = match m.kind {
            ScrollRight => true,
            ScrollLeft => false,
            ScrollDown if shift => true,
            ScrollUp if shift => false,
            _ => return false,
        };
        self.end_brush();
        self.last_click = None;
        if let Some(rows) = &self.preview.view.rows {
            let x = &mut self.place.horizontal;
            *x = if right {
                x.saturating_add(5).min(rows.max_x)
            } else {
                x.saturating_sub(5)
            };
        }
        true
    }

    pub(in crate::ui) fn fold_click(&mut self, pos: Position) -> bool {
        let Some(&(rect, id, action)) = self.areas.folds.iter().find(|(r, ..)| r.contains(pos))
        else {
            return false;
        };
        self.end_brush();
        self.last_click = None;
        self.preview
            .view
            .fold(id, action, usize::from(rect.y - self.areas.detail.y));
        if action != Fold::Close {
            self.preview.syntax.context_expanded();
        }
        true
    }

    pub(in crate::ui) fn fold_key(&mut self, key: char) {
        let view = &mut self.preview.view;
        let Some(rows) = &view.rows else { return };
        if view.gaps.is_empty() {
            return;
        }
        let at = view.cursor(&self.place, rows);
        let current = rows.get(at).content.gap();
        let Some((id, y)) = rows
            .bands
            .iter()
            .filter_map(|b| match b.content {
                Content::Bar(id) if current.is_none_or(|i| i == id) => Some((id, b.at)),
                _ => None,
            })
            .min_by_key(|&(_, y)| at.abs_diff(y))
        else {
            return;
        };
        let [top, bottom] = view.shown(id);
        let action = match key {
            'z' if top + bottom == view.gaps[id].len() => Fold::Close,
            'z' => Fold::All,
            '>' => Fold::Top,
            _ => Fold::Bottom,
        };
        let offset = y
            .saturating_sub(self.place.top)
            .min(usize::from(self.areas.detail.height) / 2);
        view.fold(id, action, offset);
        if action != Fold::Close {
            self.preview.syntax.context_expanded();
        }
    }
}

impl PatchView {
    pub(super) fn prepare(
        &mut self,
        format: Format,
        lines: &[String],
        place: &mut Place,
        height: usize,
    ) {
        if self.rows.as_ref().is_none_or(|r| r.format != format) {
            if self
                .rows
                .as_ref()
                .is_some_and(|r| r.format.columns != format.columns)
            {
                self.text = None;
            }
            let previous = self.rows.as_ref().filter(|r| r.height > 0).map(|r| {
                let y = self.cursor(place, r);
                (r.get(y).content, y, y.saturating_sub(place.top))
            });
            let rows = Arc::new(Rows::new(format, lines, self));
            self.position = None;
            if let Some((content, old_y, offset)) = previous {
                let y = rows
                    .context_row(content, old_y)
                    .unwrap_or_else(|| rows.row_for(place.cursor));
                place.top = y.saturating_sub(offset);
                self.position = Some((place.cursor, y));
            }
            self.rows = Some(rows.clone());
            if let Some((id, action, offset)) = self.pending.take() {
                let mut bars = rows
                    .bands
                    .iter()
                    .filter(|b| matches!(b.content, Content::Bar(i) if i == id));
                if let Some(first) = bars.next() {
                    let last = bars.next();
                    let at = if action == Fold::Bottom {
                        last.unwrap_or(first).at
                    } else {
                        first.at
                    };
                    let offset = match action {
                        Fold::Top if last.is_none() => offset.max(height * 2 / 3),
                        Fold::Bottom if last.is_some() => offset.max(height * 2 / 3),
                        Fold::Close => offset,
                        _ => offset.min(height / 3),
                    };
                    place.top = at.saturating_sub(offset);
                    self.move_to(place, at);
                }
            }
        }
        let rows = self.rows.as_ref().unwrap();
        place.top = viewport(place.top, self.cursor(place, rows), rows.height, height);
        if rows.format.wrap {
            place.horizontal = 0;
        }
    }
}

mod render;
#[cfg(test)]
mod tests;
mod text;
