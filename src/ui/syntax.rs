//! Syntax colours are disposable. The original preview and its byte offsets
//! remain authoritative for selection, copy, search and Git operations.
use super::{
    Task,
    theme::{Palette, Theme},
};
use ratatui::style::Color;
use std::{
    collections::BTreeMap,
    ops::Range,
    path::Path,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
        mpsc::TryRecvError,
    },
};
use two_face::{
    re_exports::syntect::{
        easy::HighlightLines,
        highlighting::Theme as SyntaxTheme,
        parsing::{SyntaxReference, SyntaxSet},
    },
    theme::EmbeddedLazyThemeSet,
};

mod patch;
#[cfg(test)]
mod tests;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_no_newlines);
static THEMES: LazyLock<EmbeddedLazyThemeSet> = LazyLock::new(two_face::theme::extra);

const MAX_BYTES: usize = 1024 * 1024;
const MAX_LINES: usize = 25_000;
const MAX_LINE: usize = 8192;
const MAX_SPANS: usize = 100_000;

type Runs = Vec<(Range<usize>, Color)>;

// Context rows never have Git patch offsets. Keep them distinct even when
// two files in a preview have the same line numbers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Row(usize),
    Context(usize, usize),
}

#[derive(Default)]
pub(super) struct Colors {
    rows: BTreeMap<Key, Runs>,
    // A context line may be a comment on just one side of a split diff.
    before: BTreeMap<Key, Runs>,
}

impl Colors {
    pub fn runs(&self, key: usize, left: bool) -> &[(Range<usize>, Color)] {
        self.lookup(Key::Row(key), left)
    }

    pub fn context(&self, id: usize, line: usize, left: bool) -> &[(Range<usize>, Color)] {
        self.lookup(Key::Context(id, line), left)
    }

    fn lookup(&self, key: Key, left: bool) -> &[(Range<usize>, Color)] {
        if left && let Some(runs) = self.before.get(&key) {
            return runs;
        }
        self.rows.get(&key).map_or(&[], Vec::as_slice)
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[derive(Clone, Default)]
pub(super) enum Source {
    #[default]
    Plain,
    Patch,
    Compare(String, String),
    File(String, usize),
    Blame(String),
}

impl Source {
    pub fn command(args: &[String], text: &str) -> Self {
        if text.starts_with("Git LFS pointer · ") || text.starts_with("Бинарный файл · ")
        {
            return Self::Plain;
        }
        match args {
            [cmd, path, ..] if cmd == "file" => Self::File(path.clone(), 0),
            [cmd, path, ..] if cmd == "blame" => Self::Blame(path.clone()),
            [cmd, _, _, left, right] if cmd == "compare" => {
                Self::Compare(left.clone(), right.clone())
            }
            _ if text.contains("@@ -") => Self::Patch,
            _ => Self::Plain,
        }
    }

    pub fn is_patch(&self) -> bool {
        matches!(self, Self::Patch | Self::Compare(..))
    }
}

// One cache per immutable preview. Dropping it cancels the worker and its
// receiver, so stale results cannot reach a new file, revision or theme.
#[derive(Default)]
pub(super) struct Cache {
    theme: Option<Theme>,
    expanded: bool,
    task: Option<Task<Colors>>,
    pub colors: Colors,
}

impl Clone for Cache {
    fn clone(&self) -> Self {
        // Navigation history stores text, not workers or large span maps.
        Self::default()
    }
}

impl Cache {
    pub fn poll(&mut self) -> bool {
        let Some(task) = &self.task else { return false };
        match task.rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok(colors)) => self.colors = colors,
            _ => self.colors = Colors::default(),
        }
        self.task = None;
        true
    }

    pub fn prepare(&mut self, theme: Theme, input: impl FnOnce() -> Option<Input>) {
        if self.theme != Some(theme) {
            self.theme = Some(theme);
            self.colors = Colors::default();
        } else if !self.expanded {
            return;
        }
        self.expanded = false;
        self.task = input()
            .map(|input| Task::start(false, move |cancel| Ok(input.highlight(theme, cancel))));
    }

    pub fn context_expanded(&mut self) {
        // Keep the current patch visible while the worker adds the new lines.
        self.expanded = true;
    }
}

pub(super) struct Input {
    root: std::path::PathBuf,
    source: Source,
    text: String,
    byte_keys: bool,
    second_column: Option<usize>,
    gaps: BTreeMap<usize, (usize, super::context::Gap, [usize; 2])>,
}

impl Input {
    pub fn lines(root: &Path, source: &Source, lines: &[String]) -> Option<Self> {
        if matches!(source, Source::Plain) {
            return None;
        }
        let mut bytes = 0;
        let count = lines
            .iter()
            .take(MAX_LINES)
            .take_while(|line| {
                bytes += line.len() + 1;
                bytes <= MAX_BYTES
            })
            .count();
        Self::text(root, source, &lines[..count].join("\n"), false)
    }

    pub fn text(root: &Path, source: &Source, text: &str, byte_keys: bool) -> Option<Self> {
        let text = if text.len() > MAX_BYTES {
            &text[..text.as_bytes()[..MAX_BYTES]
                .iter()
                .rposition(|b| *b == b'\n')?]
        } else {
            text
        };
        if text.is_empty() || source.is_patch() && !text.contains("@@ -") {
            return None;
        }
        Some(Self {
            root: root.into(),
            source: source.clone(),
            text: text.into(),
            byte_keys,
            second_column: None,
            gaps: BTreeMap::new(),
        })
    }

    pub fn with_context(
        mut self,
        gaps: &[super::context::Gap],
        shown: &BTreeMap<usize, [usize; 2]>,
    ) -> Self {
        for (id, gap) in gaps.iter().enumerate() {
            let visible = shown.get(&id).copied().unwrap_or_default();
            self.gaps.insert(gap.insert, (id, gap.clone(), visible));
        }
        self
    }

    pub fn conflict(root: &Path, path: &str, columns: &[(String, Vec<String>)]) -> Option<Self> {
        let (_, first) = columns.first()?;
        let source = Source::File(path.into(), 0);
        let mut input = Self::lines(root, &source, first)?;
        if let Some((_, second)) = columns.get(1)
            && input.text.split('\n').count() == first.len()
        {
            input.second_column = Some(first.len());
            if let Some(right) = Self::lines(root, &source, second) {
                input.text.push('\n');
                input.text.push_str(&right.text);
            }
        }
        Some(input)
    }

    fn highlight(&self, theme: Theme, cancel: &AtomicBool) -> Colors {
        let mut painter = Painter {
            theme: THEMES.get(theme.syntax()),
            palette: Palette::new(theme),
            foregrounds: BTreeMap::new(),
            cancel,
            colors: Colors::default(),
            remaining: MAX_SPANS,
            context_remaining: MAX_SPANS,
        };
        match &self.source {
            Source::Plain => {}
            Source::File(path, skip) => {
                painter.file(
                    path,
                    self.text.split('\n').enumerate().skip(*skip),
                    false,
                    self.second_column,
                );
            }
            Source::Blame(path) => {
                let rows = self.text.split('\n').enumerate();
                if self.text.lines().next().is_some_and(|s| s.contains(" │ ")) {
                    painter.file(path, rows, true, None);
                } else {
                    painter.file(path, rows.skip(1), false, None);
                }
            }
            Source::Patch | Source::Compare(..) => painter.patch(self),
        }
        painter.colors
    }
}

fn language(path: &str) -> Option<&'static SyntaxReference> {
    let name = Path::new(path).file_name()?.to_str()?;
    SYNTAXES
        .find_syntax_by_extension(name)
        .or_else(|| SYNTAXES.find_syntax_by_extension(name.rsplit_once('.')?.1))
}

struct Painter<'a> {
    theme: &'static SyntaxTheme,
    palette: Palette,
    foregrounds: BTreeMap<[u8; 3], Color>,
    cancel: &'a AtomicBool,
    colors: Colors,
    remaining: usize,
    context_remaining: usize,
}

impl Painter<'_> {
    fn stopped(&self) -> bool {
        self.remaining == 0 || self.cancel.load(Ordering::Acquire)
    }

    fn file<'a>(
        &mut self,
        path: &str,
        rows: impl Iterator<Item = (usize, &'a str)>,
        blame: bool,
        second: Option<usize>,
    ) {
        let Some(syntax) = language(path) else { return };
        let mut parser = HighlightLines::new(syntax, self.theme);
        for (i, row) in rows {
            if self.stopped() {
                break;
            }
            if second == Some(i) {
                parser = HighlightLines::new(syntax, self.theme);
            }
            if second.is_some()
                && (matches!(row, "[empty]" | "[absent]") || row.starts_with("[binary · "))
            {
                continue;
            }
            let code = if blame {
                let Some((_, code)) = row.split_once(" │ ") else {
                    continue;
                };
                code
            } else {
                row
            };
            if !self.line(&mut parser, code, Some(Key::Row(i)), row.len() - code.len()) {
                parser = HighlightLines::new(syntax, self.theme);
            }
        }
    }

    fn line(
        &mut self,
        parser: &mut HighlightLines<'_>,
        code: &str,
        key: Option<Key>,
        mut offset: usize,
    ) -> bool {
        if code.len() > MAX_LINE {
            return false;
        }
        let Ok(tokens) = parser.highlight_line(code, &SYNTAXES) else {
            return false;
        };
        let Some(key) = key else { return true };
        let remaining = match key {
            Key::Row(_) => &mut self.remaining,
            Key::Context(..) => &mut self.context_remaining,
        };
        let mut runs = Runs::new();
        for (style, part) in tokens {
            if part.is_empty() {
                continue;
            }
            let fg = style.foreground;
            let channels = [fg.r, fg.g, fg.b];
            let color = *self
                .foregrounds
                .entry(channels)
                .or_insert_with(|| self.palette.code_color(channels));
            let end = offset + part.len();
            if let Some((range, last)) = runs.last_mut()
                && *last == color
            {
                range.end = end;
            } else {
                if *remaining == 0 {
                    break;
                }
                *remaining -= 1;
                runs.push((offset..end, color));
            }
            offset = end;
        }
        if !runs.is_empty() {
            if let Some(old) = self.colors.rows.get(&key) {
                if *old == runs {
                    return true;
                }
                self.colors.before.insert(key, old.clone());
            }
            self.colors.rows.insert(key, runs);
        }
        true
    }
}
