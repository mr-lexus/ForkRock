//! Highlighted rows are independent of the index and the commit basket.
use super::*;
use selection::{FileKey, key};
use std::collections::BTreeSet;

#[derive(Default, Clone)]
pub(super) struct Highlight {
    // None follows the cursor. An explicitly empty selection stays empty.
    files: Option<BTreeSet<FileKey>>,
    anchor: Option<FileKey>,
}

fn change(row: &Row) -> Option<&Change> {
    match &row.target {
        Target::File(c) => Some(c),
        _ => None,
    }
}

impl Highlight {
    pub(super) fn retain_visible(&mut self, rows: &[Row]) {
        if let Some(files) = &mut self.files {
            let visible: BTreeSet<_> = rows.iter().filter_map(change).map(key).collect();
            files.retain(|file| visible.contains(file));
            if self.anchor.as_ref().is_some_and(|a| !visible.contains(a)) {
                self.anchor = None;
            }
        }
    }

    pub(super) fn count(&self) -> usize {
        self.files.as_ref().map_or(1, BTreeSet::len)
    }

    pub(super) fn contains(&self, c: &Change, current: bool) -> bool {
        self.files
            .as_ref()
            .map_or(current, |files| files.contains(&key(c)))
    }
}

impl App {
    pub(super) fn highlighted(&self) -> Vec<&Change> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                change(row).filter(|c| self.place.highlight.contains(c, self.place.item == i))
            })
            .collect()
    }

    pub(super) fn select_files(&mut self) {
        let files = self.rows.iter().filter_map(change).map(key).collect();
        self.place.highlight = Highlight {
            files: Some(files),
            anchor: self.rows.get(self.place.item).and_then(change).map(key),
        };
    }

    pub(super) fn select_row(&mut self, index: usize, modifiers: KeyModifiers, right: bool) {
        let Some(file) = self.rows.get(index).and_then(change) else {
            return;
        };
        let current = self.place.item;
        let old = self.rows.get(current).and_then(change).map(key);
        let shift = modifiers.contains(KeyModifiers::SHIFT);
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        let group = &mut self.place.highlight;
        if right && group.contains(file, current == index) {
            // The context menu targets the whole selection.
        } else if !right && shift {
            let anchor = group
                .anchor
                .get_or_insert_with(|| old.unwrap_or_else(|| key(file)));
            let start = self
                .rows
                .iter()
                .position(|row| change(row).is_some_and(|c| key(c) == *anchor))
                .unwrap_or(current);
            if !ctrl {
                group.files = None;
            }
            group.files.get_or_insert_with(BTreeSet::new).extend(
                self.rows[start.min(index)..=start.max(index)]
                    .iter()
                    .filter_map(change)
                    .map(key),
            );
        } else if !right && ctrl {
            let files = group.files.get_or_insert_with(|| old.into_iter().collect());
            if !files.remove(&key(file)) {
                files.insert(key(file));
            }
            group.anchor = Some(key(file));
        } else {
            *group = Highlight::default();
        }
        self.place.focus = false;
        self.place.anchor = None;
        self.move_list(index);
    }

    pub(super) fn highlighted_paths(&self) -> Result<Vec<String>> {
        let mut paths = Vec::new();
        for c in self.highlighted() {
            paths.push(c.path.to_str().context("Unsupported name")?.into());
            if c.xy.contains('R')
                && let Some(old) = &c.old
            {
                paths.push(old.to_str().context("Unsupported original name")?.into());
            }
        }
        ensure!(!paths.is_empty(), "Select a file first");
        Ok(paths)
    }

    pub(super) fn file_action(&mut self, verb: &str) -> Result<()> {
        if verb == "discard" {
            self.ws.validate()?;
            let plan =
                ops::prepare_discard_selected(&self.ws.repo.root, &self.highlighted_paths()?)?;
            return self.request(plan.args);
        }
        let files = self.highlighted();
        ensure!(!files.is_empty(), "Select a file first");
        let mut args = vec![verb.to_owned()];
        for c in files {
            if (verb == "stage" && !c.unstaged() && c.xy != "??")
                || (verb == "unstage" && !c.staged())
            {
                continue;
            }
            args.push(c.path.to_str().context("Unsupported name")?.into());
            selection::include_rename(&mut args, c)?;
        }
        ensure!(args.len() > 1, "No selected files to {verb}");
        self.request(args)
    }

    pub(super) fn group_items(&self, files: &[&Change]) -> Vec<(String, Action)> {
        let mut items = vec![("Select all files  Ctrl+A".into(), Action::SelectFiles)];
        if files.is_empty() {
            return items;
        }
        if files.iter().any(|c| c.unstaged() || c.xy == "??") {
            items.push(("Stage selected  s".into(), Action::Change("stage")));
        }
        if files.iter().any(|c| c.staged()) {
            items.push(("Unstage selected  u".into(), Action::Change("unstage")));
        }
        items.push((
            "Stash selected…".into(),
            Action::Input(Mode::StashSelected, String::new()),
        ));
        if files.iter().any(|c| c.xy == "??") {
            items.push((
                "Ignore selected…".into(),
                Action::Ignore(ignore::Command::Choose),
            ));
        }
        items.push(("Copy relative paths  Y".into(), Action::CopyPath));
        items.push((
            format!("Discard {} selected changes…", files.len()),
            Action::Change("discard"),
        ));
        items
    }
}
