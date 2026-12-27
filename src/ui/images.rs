//! Image selection shares the preview worker with text patches. Native terminal
//! graphics are prepared for just the visible pane and published after a draw.
use super::*;
use ratatui::{Frame, buffer::CellDiffOption, layout::Rect};

pub(super) fn change_source(change: &Change, layer: Layer, head: &str) -> Result<Vec<String>> {
    // Deletions have a blob only on the left side of the diff.
    let (path, rev) = match layer {
        _ if change.xy == "??" => (&change.path, ":disk"),
        _ if change.xy.starts_with('D') => (&change.path, head),
        Layer::Total if change.xy.ends_with('D') && change.xy != "AD" => {
            (change.old.as_ref().unwrap_or(&change.path), head)
        }
        _ if change.xy.ends_with('D') => (&change.path, ":index"),
        Layer::Index => (&change.path, ":index"),
        _ => (&change.path, ":disk"),
    };
    Ok(vec![
        path.to_str().context("Unsupported name")?.into(),
        rev.into(),
    ])
}

impl App {
    pub(super) fn load_image(&mut self, title: String, source: Result<Vec<String>>) {
        self.preview = Preview::from(&title, "Loading image…");
        let repo = self.ws.repo.clone();
        self.job(false, move |cancel| {
            let picture = source.and_then(|args| {
                ensure!(!cancel.load(Ordering::Acquire), "Cancelled");
                media::Picture::load(&repo, args)
            });
            let preview = match picture {
                Ok(picture) => Preview {
                    picture: Some(Arc::new(picture)),
                    ..Preview::from(&title, "")
                },
                Err(e) => Preview::from(&title, &format!("Image unavailable · {e}")),
            };
            Ok(Response::Preview(preview))
        });
    }

    pub(super) fn open_image(&mut self, source: Vec<String>) -> Result<()> {
        ensure!(self.ws.unavailable.is_none(), "Worktree unavailable");
        self.fullscreen = Some(match &self.preview.picture {
            Some(picture) if picture.source == source => picture.clone(),
            _ => Arc::new(media::Picture::load(&self.ws.repo, source)?),
        });
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Pane {
    target: Option<(Arc<media::Picture>, Rect)>,
    pending: Option<Task<media::Inline>>,
    ready: Option<media::Inline>,
    visible: bool,
}

impl Pane {
    fn matches(&self, image: &Arc<media::Picture>, area: Rect) -> bool {
        self.target
            .as_ref()
            .is_some_and(|(current, rect)| Arc::ptr_eq(current, image) && *rect == area)
    }

    pub(super) fn render(&self, frame: &mut Frame, image: &Arc<media::Picture>, area: Rect) {
        if !self.matches(image, area) || self.pending.is_some() {
            // The very first draw precedes present(). No capability decision yet.
            frame.render_widget("Loading image…", area);
        } else if self.ready.is_some() {
            // The next ordinary frame must repaint even the blank cells behind the image.
            for y in area.y..area.bottom() {
                for x in area.x..area.right() {
                    frame.buffer_mut()[(x, y)].set_diff_option(CellDiffOption::Skip);
                }
            }
        } else {
            frame.render_widget(image.as_ref(), area);
        }
    }

    pub(super) fn poll(&mut self) -> bool {
        let Some(task) = &self.pending else {
            return false;
        };
        self.ready = match task.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Ok(Ok(graphic)) => Some(graphic),
            _ => None,
        };
        self.pending = None;
        // A failed probe must also replace the loading label with the fallback.
        true
    }

    pub(super) fn hide(&mut self) -> Result<()> {
        if self.visible
            && let Some(graphic) = &self.ready
        {
            graphic.clear()?;
        }
        self.visible = false;
        Ok(())
    }

    pub(super) fn present(
        &mut self,
        repo: &Repo,
        image: Option<&Arc<media::Picture>>,
        area: Rect,
    ) -> Result<bool> {
        let Some(image) = image.filter(|_| !area.is_empty()) else {
            self.hide()?;
            *self = Self::default();
            return Ok(false);
        };
        if !self.matches(image, area) {
            self.hide()?;
            self.target = Some((image.clone(), area));
            self.ready = None;
            let repo = repo.clone();
            let picture = image.clone();
            self.pending = Some(Task::start(false, move |_| {
                media::Inline::prepare(&repo, &picture, area)
            }));
        }
        if !self.visible
            && let Some(graphic) = &self.ready
        {
            if graphic.paint(repo).is_err() {
                graphic.clear()?;
                self.ready = None;
                return Ok(true);
            }
            self.visible = true;
        }
        Ok(false)
    }
}
