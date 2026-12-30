use super::{App, Tab};
use anyhow::{Context, Result};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

impl App {
    // Defer only a digit that could represent a tab. A second digit starts
    // a count, while a following command acts on the newly selected tab.
    pub(super) fn digit(&mut self, c: char, now: Instant) -> bool {
        let digit = (c as u8 - b'0') as usize;
        if let Some((first, _)) = self.pending_tab.take() {
            self.count = first;
        }
        if self.count == 0 {
            if digit == 0 {
                return false;
            }
            if digit <= Tab::NUMBERED.len() && self.place.anchor.is_none() {
                self.pending_tab = Some((digit, now + Duration::from_millis(180)));
                return true;
            }
        }
        self.count = (self.count * 10 + digit).min(9999);
        true
    }

    pub(super) fn activate_tab(&mut self) {
        if let Some((number, _)) = self.pending_tab.take() {
            self.tab(Tab::NUMBERED[number - 1]);
            self.dirty = true;
        }
    }

    pub(super) fn text_motion(&mut self, key: char) {
        let Some(line) = self.preview.lines.get(self.place.cursor) else {
            return;
        };
        // Match the tab expansion used by the text renderer. Scroll in cells,
        // never in UTF-8 bytes or UTF-16 code units.
        let text = line.replace('\t', "    ");
        let current = usize::from(self.place.horizontal);
        let mut column = 0;
        let mut words = text
            .split_inclusive(char::is_whitespace)
            .filter_map(|part| {
                let start = column;
                column += part.width();
                (!part.starts_with(char::is_whitespace)).then_some(start)
            });
        let offset = match key {
            'w' => words.find(|&i| i > current).unwrap_or(current),
            'b' => words.take_while(|&i| i < current).last().unwrap_or(0),
            '$' => text
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| text[..i].width()),
            _ => 0,
        };
        self.place.horizontal = u16::try_from(offset).unwrap_or(u16::MAX);
    }

    pub(super) fn copy_lines(&mut self) -> Result<()> {
        if let Some(text) = self.preview.selected_text() {
            return self.request(vec!["project".into(), "copy".into(), text]);
        }
        self.preview.view.require_source(&self.place)?;
        let (first, last) = self.selection();
        let text = self
            .preview
            .lines
            .get(first..=last)
            .context("No lines to copy")?
            .join("\n");
        self.request(vec!["project".into(), "copy".into(), text])
    }
}
