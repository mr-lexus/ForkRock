use super::*;
use ops::{CommitPlan, Pick};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

mod lines;
pub(super) use lines::LineMarks;
#[cfg(test)]
mod tests;

// The independent selection never calls add/reset. Hunk ordinals may be
// reused only against the exact diff that was visible at selection time.
#[derive(Default)]
struct FileChoice {
    // Disk, Index. An absent layer contributes nothing to the commit.
    layers: [Option<LayerChoice>; 2],
    stamp: Option<FileStamp>,
}

#[derive(Default)]
struct LayerChoice {
    source: Option<String>,
    // No mask means the whole layer. Only changed patch rows have checkboxes.
    rows: Option<Arc<[Option<bool>]>>,
}

impl FileChoice {
    fn whole(c: &Change) -> Self {
        Self {
            layers: [
                (c.unstaged() || c.xy == "??").then(LayerChoice::default),
                c.staged().then(LayerChoice::default),
            ],
            stamp: None,
        }
    }

    fn complete(&self, c: &Change) -> bool {
        let full = |i: usize| {
            self.layers[i]
                .as_ref()
                .is_some_and(|layer| layer.rows.is_none())
        };
        (!c.staged() || full(1)) && (!(c.unstaged() || c.xy == "??") || full(0))
    }
}
// After "git rm --cached", Git reports both a staged deletion and a new
// untracked file at the same path. Those are two distinct choices.
type FileKey = (PathBuf, String);
fn key(c: &Change) -> FileKey {
    (c.path.clone(), c.xy.clone())
}
type Basket = BTreeMap<FileKey, FileChoice>;
struct Selection {
    picks: Vec<Pick>,
    sources: Vec<(Change, Layer, String, Option<FileStamp>)>,
}
pub(super) fn include_rename(args: &mut Vec<String>, c: &Change) -> Result<()> {
    if args[0] == "unstage"
        && c.xy.starts_with('R')
        && let Some(old) = &c.old
    {
        args.push(old.to_str().context("Unsupported original name")?.into());
    }
    Ok(())
}
#[derive(Default)]
pub(super) struct Choices {
    pub index: bool,
    active: String,
    saved: BTreeMap<String, Basket>,
    stale: BTreeSet<String>,
    brush: Option<lines::Brush>,
}

#[derive(Default)]
pub(super) struct Composer {
    pub plan: Option<CommitPlan>,
    preparing: Option<Task<CommitPlan>>,
    pub problem: String,
    pub scroll: usize,
    pub width: u16,
    pub rows: Vec<(usize, std::ops::Range<usize>)>,
    pub review: String,
}
pub(super) fn icons_enabled() -> Result<bool> {
    if let Ok(value) = std::env::var("FORKROCK_ICONS") {
        return Ok(!matches!(value.as_str(), "plain" | "0" | "off"));
    }
    Ok(!forkrock::state_dir()?.join("plain-icons").try_exists()?)
}
impl App {
    pub(super) fn set_icons(&mut self, option: &str) -> Result<()> {
        let icons = match option {
            "" => !self.icons,
            "nerd" | "on" => true,
            "plain" | "off" => false,
            _ => bail!("Use :icons nerd or :icons plain"),
        };
        let path = forkrock::state_dir()?.join("plain-icons");
        if icons && path.try_exists()? {
            std::fs::remove_file(path)?;
        } else if !icons && !path.try_exists()? {
            std::fs::File::create_new(path)?;
        }
        self.icons = icons;
        self.notice = if icons {
            "Nerd Fonts · :icons plain for text"
        } else {
            "Text icons · :icons nerd to restore"
        }
        .into();
        Ok(())
    }
    pub(super) fn refresh_selection(&mut self) {
        let context = draft_key(&self.ws);
        let status = &self.ws.status;
        let basket = self
            .choices
            .saved
            .entry(context.clone())
            .or_insert_with(|| {
                status
                    .changes
                    .iter()
                    .filter(|c| c.unstaged() && !c.staged() && !c.xy.contains('U'))
                    .map(|c| (key(c), FileChoice::whole(c)))
                    .collect()
            });
        self.choices.active = context;
        // Never reselect something the user removed on a background refresh.
        let paths: BTreeSet<_> = status.changes.iter().map(key).collect();
        basket.retain(|p, item| {
            let present = paths.contains(p);
            if !present && item.stamp.is_some() {
                self.choices.stale.insert(self.choices.active.clone());
            }
            present
        });
    }
    pub(super) fn change_mode(&mut self) {
        self.choices.index = !self.choices.index;
        self.place.anchor = None;
        self.notice = if self.choices.index {
            "Git index · checkboxes stage and unstage changes".into()
        } else {
            "For commit · your private selection is restored".into()
        };
    }
    pub(super) fn next_layer(&mut self) {
        self.place.layer = match self.place.layer {
            Layer::Disk => Layer::Index,
            Layer::Index => Layer::Total,
            Layer::Total => Layer::Disk,
        };
        self.place.anchor = None;
        self.place.cursor = 0;
        self.preview = Preview::default();
        self.preview_now();
    }
    // 0/1/2 = clear, partial, complete. The index view reflects actual Git
    // state, even when a different client made the last change.
    pub(super) fn checked(&self, c: &Change) -> u8 {
        if self.choices.index {
            if !c.staged() {
                0
            } else if c.unstaged() {
                1
            } else {
                2
            }
        } else {
            match self.choices.saved[&self.choices.active].get(&key(c)) {
                None => 0,
                Some(choice) if choice.complete(c) => 2,
                Some(_) => 1,
            }
        }
    }
    pub(super) fn picked_count(&self) -> usize {
        if self.choices.index {
            self.ws.status.counts().0
        } else {
            self.choices.saved[&self.choices.active].len()
        }
    }
    pub(super) fn pick_list(&mut self) -> Result<()> {
        ensure!(
            self.place.tab == Tab::Changes && !self.rows.is_empty(),
            "No files listed"
        );
        let files: Vec<_> = self
            .rows
            .iter()
            .filter_map(|row| match &row.target {
                Target::File(c) => Some(c),
                _ => None,
            })
            .collect();
        let all = files.iter().all(|c| self.checked(c) == 2);
        if self.choices.index {
            let mut args = vec![if all {
                "unstage".into()
            } else {
                "stage".into()
            }];
            for c in files {
                if all || self.checked(c) != 2 {
                    args.push(c.path.to_str().context("Unsupported name")?.into());
                    include_rename(&mut args, c)?;
                }
            }
            return self.request(args);
        }
        let basket = self
            .choices
            .saved
            .get_mut(&self.choices.active)
            .expect("active selection");
        for c in files {
            if all {
                basket.remove(&key(c));
            } else {
                basket.insert(key(c), FileChoice::whole(c));
            }
        }
        Ok(())
    }
    pub(super) fn pick_layer(&mut self, layer: Layer) -> Result<()> {
        let Some(Target::File(c)) = self.target() else {
            bail!("Select a change")
        };
        let staged = layer == Layer::Index;
        let mut item = FileChoice::default();
        item.layers[usize::from(staged)] = Some(LayerChoice {
            source: Some(self.ws.repo.diff(&c, layer)?),
            rows: None,
        });
        self.choices
            .saved
            .get_mut(&self.choices.active)
            .expect("active selection")
            .insert(key(&c), item);
        self.place.layer = layer;
        self.place.anchor = None;
        self.place.cursor = 0;
        self.preview = Preview::default();
        self.preview_now();
        self.notice = if staged {
            "Staged changes only · c review"
        } else {
            "Disk changes only · c review"
        }
        .into();
        Ok(())
    }
    pub(super) fn pick_current(&mut self) -> Result<()> {
        let Some(Target::File(c)) = self.target() else {
            bail!("Select a change")
        };
        if self.choices.index {
            let undo = if self.place.focus {
                self.place.layer == Layer::Index
            } else {
                c.staged() && !c.unstaged()
            };
            return self.selected_action(if undo { "unstage" } else { "stage" });
        }
        let basket = self
            .choices
            .saved
            .get_mut(&self.choices.active)
            .expect("active selection");
        if !self.place.focus {
            if basket.remove(&key(&c)).is_none() {
                basket.insert(key(&c), FileChoice::whole(&c));
            }
            return Ok(());
        }
        ensure!(c.old.is_none(), "Choose the whole file in the list");
        ensure!(
            self.place.layer != Layer::Total,
            "Choose Disk or Index with d"
        );
        self.toggle_patch()
    }
    pub(super) fn patch_range(&self) -> Result<(usize, Option<(usize, usize)>)> {
        let (start, end) = self.selection();
        let headers: Vec<_> = self
            .preview
            .lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.starts_with("@@ ").then_some(i))
            .collect();
        let index = headers
            .iter()
            .rposition(|i| *i <= start)
            .context("Select a hunk with ]c or click a changed line")?;
        let lines = if self.place.anchor.is_some() {
            ensure!(
                start > headers[index]
                    && end < headers.get(index + 1).copied().unwrap_or(usize::MAX),
                "Select lines within a single hunk"
            );
            let offset = headers[index] + 1;
            Some((start - offset, end - offset))
        } else {
            None
        };
        Ok((index, lines))
    }

    fn picks(&self) -> Result<Selection> {
        ensure!(
            !self.choices.stale.contains(&self.choices.active),
            lines::STALE
        );
        let basket = &self.choices.saved[&self.choices.active];
        let mut picks = Vec::new();
        let mut sources = Vec::new();
        for c in &self.ws.status.changes {
            let Some(item) = basket.get(&key(c)) else {
                continue;
            };
            if let Some(stamp) = item.stamp {
                ensure!(stamp == file_stamp(&self.ws.repo, c), lines::STALE);
            }
            for staged in [true, false] {
                let Some(choice) = &item.layers[usize::from(staged)] else {
                    continue;
                };
                let path = c.path.to_str().context("Unsupported name")?;
                choice.append_picks(&mut picks, path, staged)?;
                if let Some(raw) = &choice.source {
                    let layer = if staged { Layer::Index } else { Layer::Disk };
                    sources.push((c.clone(), layer, raw.clone(), item.stamp));
                }
            }
        }
        ensure!(
            !picks.is_empty(),
            "No files selected · Esc, then x to pick a file"
        );
        Ok(Selection { picks, sources })
    }
    pub(super) fn prepare_composer(&mut self) {
        self.composer = Composer::default();
        let picks = if self.choices.index {
            None
        } else {
            match self.picks() {
                Ok(v) => Some(v),
                Err(e) => {
                    self.composer.problem = e.to_string();
                    return;
                }
            }
        };
        let repo = self.ws.repo.clone();
        self.composer.preparing = Some(Task::start(false, move |_| {
            let plan = ops::prepare_commit(&repo.root, picks.as_ref().map(|s| s.picks.as_slice()))?;
            if let Some(selection) = picks {
                for (c, layer, snapshot, stamp) in selection.sources {
                    ensure!(
                        repo.diff(&c, layer)? == snapshot
                            && stamp.is_none_or(|s| s == file_stamp(&repo, &c)),
                        "{} · {}",
                        c.path.display(),
                        lines::STALE
                    );
                }
            }
            Ok(plan)
        }));
    }
    pub(super) fn poll_composer(&mut self) -> Result<()> {
        let Some(t) = &self.composer.preparing else {
            return Ok(());
        };
        let result = match t.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            other => other.context("Commit preview worker stopped"),
        };
        self.composer.preparing = None;
        self.composer.width = 0;
        self.dirty = true;
        match result.and_then(|v| v) {
            Ok(plan) => {
                self.composer.review = clean(&format!("{}\n\n{}", plan.summary, plan.patch));
                self.composer.plan = Some(plan);
            }
            Err(e) => self.composer.problem = clean(&format!("{e:#}")),
        }
        Ok(())
    }

    pub(super) fn submit_draft(&mut self, screen: &mut Screen) -> Result<()> {
        let Some(e) = self.editor.as_ref().filter(|e| e.mode == Mode::Draft) else {
            return Ok(());
        };
        ensure!(!e.text.trim().is_empty(), "Enter a commit message");
        ensure!(
            self.areas.review_ready,
            "Review the changes before committing"
        );
        let text = e.text.clone();
        let key = self.draft_key.clone();
        let path = Profile::path(&self.ws.repo)?;
        ensure!(
            self.profile.save_draft(&path, &key, text.clone())?,
            "Draft conflict · both texts saved, :drafts to compare"
        );
        ensure!(
            key == draft_key(&self.ws),
            "Changed branch. Draft saved in original checkout."
        );
        let plan = self
            .composer
            .plan
            .take()
            .context("Review the refreshed selection")?;
        let root = &self.ws.repo.root;
        let result = self
            .ws
            .validate()
            .and_then(|_| screen.suspend(|| plan.commit(root, &text)));
        self.monitor.refresh();
        self.editor = None;
        self.composer = Composer::default();
        let report = match result {
            Ok(report) => report,
            Err(error) => {
                self.page("Commit stopped · draft saved",&format!("{error:#}\n\nCheck History before retrying. Esc returns to Changes. Reopen the draft to review the current patch."));
                return Ok(());
            }
        };
        self.choices.saved.insert(key.clone(), Basket::new());
        self.choices.stale.remove(&key);
        self.save(|p| {
            if p.draft.get(&key) == Some(&text) {
                p.draft.remove(&key);
            }
        })?;
        self.notice = format!(
            "Commit created · {}",
            report.lines().next().unwrap_or("See History")
        );
        self.tab(Tab::Changes);
        Ok(())
    }
}
