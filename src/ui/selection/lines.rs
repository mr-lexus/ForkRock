//! Checkboxes refer to the original patch, even when two rows share a screen line.
use super::*;

pub(super) const STALE: &str =
    "File or index changed · Ctrl+R to refresh the diff, then select the lines again";

pub(super) struct Brush {
    column: u16,
    row: u16,
    checked: bool,
}

/// Share the checkbox mask with the renderer. Moving the cursor should only
/// visit the visible rows, even when the file has thousands of edits.
pub(in crate::ui) struct LineMarks {
    pub(in crate::ui) untracked: bool,
    first: usize,
    checked: bool,
    rows: Option<Arc<[Option<bool>]>>,
}

impl LineMarks {
    pub(in crate::ui) fn at(&self, i: usize, line: &str) -> Option<bool> {
        if i <= self.first || !self.untracked && !line.starts_with(['+', '-']) {
            return None;
        }
        self.rows
            .as_ref()
            .map_or(Some(self.checked), |rows| rows.get(i).copied().flatten())
    }
}

impl LayerChoice {
    /// Translate the final mask to inclusive, disjoint ranges in each original
    /// hunk. The same row can be toggled repeatedly or by overlapping gestures.
    pub(super) fn append_picks(
        &self,
        picks: &mut Vec<Pick>,
        path: &str,
        staged: bool,
    ) -> Result<()> {
        let whole = Pick {
            path: path.into(),
            staged,
            hunk: None,
            lines: None,
        };
        let Some(rows) = &self.rows else {
            picks.push(whole);
            return Ok(());
        };
        let source = self.source.as_deref().context(STALE)?;
        let untracked = source.starts_with("Untracked\n");
        let mut hunk = 0;
        let mut start = 0;
        let mut first = None;
        for (i, line) in source.lines().enumerate() {
            if (untracked && i == 0) || (!untracked && line.starts_with("@@ ")) {
                hunk += 1;
                start = i + 1;
            }
            if rows.get(i) == Some(&Some(true)) {
                let lo = *first.get_or_insert(i);
                if rows.get(i + 1) != Some(&Some(true)) {
                    ensure!(hunk > 0 && lo >= start, STALE);
                    picks.push(Pick {
                        hunk: Some(hunk - 1),
                        lines: Some((lo - start, i - start)),
                        ..whole.clone()
                    });
                    first = None;
                }
            }
        }
        Ok(())
    }
}

impl App {
    pub(in crate::ui) fn line_marks(&self) -> Option<LineMarks> {
        if self.place.tab != Tab::Changes || self.choices.index || self.place.layer == Layer::Total
        {
            return None;
        }
        let Target::File(c) = self.target()? else {
            return None;
        };
        let staged = self.place.layer == Layer::Index;
        let lines = &self.preview.lines;
        let untracked = c.xy == "??";
        let first = if untracked {
            if staged
                || lines.len() < 2
                || lines[0] != "Untracked"
                || self
                    .ws
                    .status
                    .changes
                    .iter()
                    .any(|other| other.staged() && other.path == c.path)
            {
                return None;
            }
            0
        } else {
            if c.old.is_some()
                || !matches!(c.xy.as_bytes().get(usize::from(!staged)), Some(b'M' | b'A'))
            {
                return None;
            }
            lines.iter().position(|line| line.starts_with("@@ "))?
        };
        if lines[..first].iter().any(|s| {
            s.starts_with("old mode ")
                || (s.starts_with("index ") || s.starts_with("new file mode "))
                    && (s.ends_with(" 160000") || s.ends_with(" 120000"))
        }) {
            return None;
        }
        let choice = self.choices.saved[&self.choices.active].get(&key(&c));
        if choice.is_some_and(|item| item.stamp.is_some() && item.stamp != self.stamp) {
            return None;
        }
        let layer = choice.and_then(|item| item.layers[usize::from(staged)].as_ref());
        Some(LineMarks {
            untracked,
            first,
            checked: layer.is_some(),
            rows: layer.and_then(|p| p.rows.clone()),
        })
    }

    pub(in crate::ui) fn toggle_line(&mut self) -> Result<()> {
        self.preview.view.require_source(&self.place)?;
        self.mark_rows([self.place.cursor], None, false)
    }

    pub(super) fn toggle_patch(&mut self) -> Result<()> {
        let (start, end) = self.selection();
        if self.place.anchor.is_some() {
            return self.mark_rows(start..=end, None, start != end);
        }
        let rows = &self.preview.lines;
        if rows.first().is_some_and(|s| s == "Untracked") {
            return self.mark_rows(1..rows.len(), None, false);
        }
        let start = rows
            .get(..=start)
            .and_then(|before| before.iter().rposition(|s| s.starts_with("@@ ")))
            .context("Select a block with Ctrl+↓ or click a changed line")?
            + 1;
        let count = rows[start..]
            .iter()
            .take_while(|s| !s.starts_with("@@ "))
            .count();
        self.mark_rows(start..start + count, None, true)
    }

    fn mark_rows(
        &mut self,
        rows: impl IntoIterator<Item = usize>,
        paint: Option<bool>,
        isolate: bool,
    ) -> Result<()> {
        let Some(Target::File(c)) = self.target() else {
            bail!("Select a change")
        };
        let stamp = file_stamp(&self.ws.repo, &c);
        let item = self.choices.saved[&self.choices.active].get(&key(&c));
        ensure!(
            self.stamp == Some(stamp) && item.is_none_or(|i| i.stamp.is_none_or(|s| s == stamp)),
            STALE
        );
        let view = self
            .line_marks()
            .context("Select a changed text line on Disk or Index in For commit")?;
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|&i| {
                self.preview
                    .lines
                    .get(i)
                    .is_some_and(|line| view.at(i, line).is_some())
            })
            .collect();
        ensure!(!rows.is_empty(), "Choose a + or - line");
        // Preserve the x shortcut for narrowing an initially checked file.
        // Clicking a checkbox or pressing p always keeps all other lines.
        let narrow = isolate && item.is_some_and(|item| item.stamp.is_none() && item.complete(&c));
        let side = usize::from(self.place.layer == Layer::Index);
        let source = if self.choices.brush.is_none() {
            let raw = self.ws.repo.diff(&c, self.place.layer)?;
            ensure!(self.preview.lines == Preview::from("", &raw).lines, STALE);
            ensure!(
                item.and_then(|i| i.layers[side].as_ref())
                    .and_then(|layer| layer.source.as_ref())
                    .is_none_or(|s| s == &raw),
                STALE
            );
            Some(raw)
        } else {
            None
        };
        let checked = paint.unwrap_or_else(|| {
            narrow
                || rows
                    .iter()
                    .any(|&i| view.at(i, &self.preview.lines[i]) == Some(false))
        });
        let basket = self
            .choices
            .saved
            .get_mut(&self.choices.active)
            .expect("active selection");
        let item = basket.entry(key(&c)).or_default();
        if narrow {
            *item = FileChoice::default();
        }
        item.stamp = Some(stamp);
        let layer = item.layers[side].get_or_insert_with(LayerChoice::default);
        if source.is_some() {
            layer.source = source;
        }
        let initial = view.checked && !narrow;
        let first = view.first;
        let untracked = view.untracked;
        drop(view);
        let mask = layer.rows.get_or_insert_with(|| {
            self.preview
                .lines
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    (i > first && (untracked || line.starts_with(['+', '-']))).then_some(initial)
                })
                .collect()
        });
        let mask = Arc::make_mut(mask);
        for i in rows {
            mask[i] = Some(checked);
        }
        let selected = mask.iter().filter(|m| **m == Some(true)).count();
        if selected == 0 {
            item.layers[side] = None;
        } else if !mask.contains(&Some(false)) {
            layer.rows = None;
        }
        if item.layers.iter().all(Option::is_none) {
            basket.remove(&key(&c));
        }
        self.place.anchor = None;
        self.notice = format!(
            "{selected} lines selected on {:?} · p line   x block   c review",
            self.place.layer
        );
        Ok(())
    }

    pub(in crate::ui) fn refresh_line_picks(&mut self) {
        self.choices.stale.remove(&self.choices.active);
        let basket = self
            .choices
            .saved
            .get_mut(&self.choices.active)
            .expect("active selection");
        for c in &self.ws.status.changes {
            if basket
                .get(&key(c))
                .and_then(|item| item.stamp)
                .is_some_and(|stamp| stamp != file_stamp(&self.ws.repo, c))
            {
                basket.remove(&key(c));
            }
        }
    }

    pub(in crate::ui) fn end_brush(&mut self) {
        self.choices.brush = None;
    }

    pub(in crate::ui) fn line_mouse(&mut self, m: event::MouseEvent) -> Result<bool> {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.end_brush();
                let Some(&(_, line, old)) = self
                    .areas
                    .line_checks
                    .iter()
                    .find(|(r, ..)| r.contains(pos))
                else {
                    return Ok(false);
                };
                self.place.focus = true;
                self.place.cursor = line;
                self.mark_rows([line], Some(!old), false)?;
                self.choices.brush = Some(Brush {
                    column: m.column,
                    row: m.row,
                    checked: !old,
                });
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(brush) = self.choices.brush.as_mut() else {
                    return Ok(false);
                };
                let range = brush.row.min(m.row)..=brush.row.max(m.row);
                let lines: Vec<_> = self
                    .areas
                    .line_checks
                    .iter()
                    .filter(|(r, ..)| {
                        range.contains(&r.y) && r.contains(Position::new(brush.column, r.y))
                    })
                    .map(|&(_, i, _)| i)
                    .collect();
                brush.row = m.row;
                let checked = brush.checked;
                if !lines.is_empty() {
                    self.mark_rows(lines, Some(checked), false)?;
                }
            }
            _ => {
                self.end_brush();
                return Ok(false);
            }
        }
        Ok(true)
    }
}
