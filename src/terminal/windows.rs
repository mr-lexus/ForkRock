//! Preserve bracketed paste on Windows. The standard Win32 event translation
//! swallows its delimiters before crossterm can distinguish paste from typing.
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm_winapi::{Console, ConsoleMode, Handle, InputRecord};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::time::{Duration, Instant};

const VT_INPUT: u32 = 0x0200;
const ESC_TIMEOUT: Duration = Duration::from_millis(35);

pub fn mouse(on: bool) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let op = if on { 'h' } else { 'l' };
    write!(out, "\x1b[?1002{op}\x1b[?1006{op}")?;
    out.flush()
}

pub struct Input {
    console: Console,
    decoder: Decoder,
}

impl Input {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            console: Console::from(Handle::current_in_handle()?),
            decoder: Decoder::default(),
        })
    }

    pub fn enable(&self) -> io::Result<()> {
        let mode = ConsoleMode::from(Handle::current_in_handle()?);
        mode.set_mode(mode.mode()? | VT_INPUT | 0x0008)
    }

    pub fn next(&mut self, timeout: Duration) -> io::Result<Option<Event>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(event) = self.decoder.queue.pop_front() {
                return Ok(Some(event));
            }
            for record in self.console.read_console_input()? {
                match record {
                    // The Windows console also delivers Unicode code units on
                    // Alt release (VK_MENU), including surrogate pairs in a paste.
                    InputRecord::KeyEvent(k)
                        if (k.key_down || k.virtual_key_code == 0x12) && k.u_char != 0 =>
                    {
                        for _ in 0..k.repeat_count.max(1) {
                            let unit = match (k.virtual_key_code, k.u_char) {
                                (0x08, 8) => 127, // VK_BACK
                                (0x0d, 10) => 13, // VK_RETURN
                                _ => k.u_char,
                            };
                            self.decoder.feed(unit)?;
                        }
                    }
                    InputRecord::WindowBufferSizeEvent(w) => {
                        self.decoder
                            .queue
                            .push_back(Event::Resize(w.size.x as u16, w.size.y as u16));
                    }
                    InputRecord::FocusEvent(f) => self.decoder.queue.push_back(if f.set_focus {
                        Event::FocusGained
                    } else {
                        Event::FocusLost
                    }),
                    _ => {}
                }
            }
            self.decoder.finish_escape();
            if !self.decoder.queue.is_empty() {
                continue;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            std::thread::sleep(remaining.min(Duration::from_millis(5)));
        }
    }
}

#[derive(Default)]
struct Decoder {
    queue: VecDeque<Event>,
    sequence: String,
    escape: Option<Instant>,
    paste: Option<Vec<u16>>,
    surrogate: Option<u16>,
}

impl Decoder {
    fn finish_escape(&mut self) {
        if self.escape.is_some_and(|t| t.elapsed() >= ESC_TIMEOUT) {
            self.escape = None;
            self.queue.push_back(key(KeyCode::Esc));
        }
    }

    fn feed(&mut self, unit: u16) -> io::Result<()> {
        const END: &[u16] = &[27, 91, 50, 48, 49, 126]; // CSI 201~
        if let Some(buffer) = &mut self.paste {
            buffer.push(unit);
            if buffer.len() > 4 * 1024 * 1024 {
                return Err(io::Error::other("Paste exceeds 4 million UTF-16 units"));
            }
            if buffer.ends_with(END) {
                let text = String::from_utf16_lossy(&buffer[..buffer.len() - END.len()]);
                self.paste = None;
                self.queue
                    .push_back(Event::Paste(text.replace("\r\n", "\n").replace('\r', "\n")));
            }
            return Ok(());
        }
        let ch = if let Some(high) = self.surrogate.take() {
            char::decode_utf16([high, unit])
                .next()
                .unwrap()
                .unwrap_or(char::REPLACEMENT_CHARACTER)
        } else if (0xd800..=0xdbff).contains(&unit) {
            self.surrogate = Some(unit);
            return Ok(());
        } else {
            char::from_u32(unit.into()).unwrap_or(char::REPLACEMENT_CHARACTER)
        };
        if self.escape.take().is_some() {
            if ch == '[' || ch == 'O' {
                self.sequence.push(ch);
                return Ok(());
            }
            self.queue.push_back(key(KeyCode::Esc));
        }
        if ch == '\x1b' {
            self.sequence.clear();
            self.escape = Some(Instant::now());
        } else if !self.sequence.is_empty() {
            self.sequence.push(ch);
            if self.sequence.len() > 64 {
                return Err(io::Error::other("Invalid terminal input sequence"));
            }
            if ('@'..='~').contains(&ch) {
                if self.sequence == "[200~" {
                    self.paste = Some(Vec::new());
                } else if let Some(event) = sequence(&self.sequence) {
                    self.queue.push_back(event);
                }
                self.sequence.clear();
            }
        } else {
            let event = match ch {
                '\r' => key(KeyCode::Enter),
                '\t' => key(KeyCode::Tab),
                '\x7f' => key(KeyCode::Backspace),
                '\x01'..='\x1a' => Event::Key(KeyEvent::new(
                    KeyCode::Char((b'a' + ch as u8 - 1) as char),
                    KeyModifiers::CONTROL,
                )),
                _ => key(KeyCode::Char(ch)),
            };
            self.queue.push_back(event);
        }
        Ok(())
    }
}

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn sequence(s: &str) -> Option<Event> {
    use KeyCode::*;
    Some(match s {
        "[I" => Event::FocusGained,
        "[O" => Event::FocusLost,
        "[A" | "OA" => key(Up),
        "[B" | "OB" => key(Down),
        "[C" | "OC" => key(Right),
        "[D" | "OD" => key(Left),
        "[H" | "OH" | "[1~" => key(Home),
        "[F" | "OF" | "[4~" => key(End),
        "[3~" => key(Delete),
        "[5~" => key(PageUp),
        "[6~" => key(PageDown),
        "OQ" | "[12~" => key(F(2)),
        "OR" | "[13~" => key(F(3)),
        "OS" | "[14~" => key(F(4)),
        "[15~" => key(F(5)),
        "[17~" => key(F(6)),
        "[18~" => key(F(7)),
        "[20~" => key(F(9)),
        "[21~" => key(F(10)),
        "[Z" => key(BackTab),
        "[1;5A" | "[1;5B" | "[1;5C" | "[1;5D" | "[1;2A" | "[1;2B" => {
            let code = match s.as_bytes()[4] {
                b'A' => Up,
                b'B' => Down,
                b'C' => Right,
                _ => Left,
            };
            let modifiers = if s.as_bytes()[3] == b'5' {
                KeyModifiers::CONTROL
            } else {
                KeyModifiers::SHIFT
            };
            Event::Key(KeyEvent::new(code, modifiers))
        }
        _ => return sgr_mouse(s),
    })
}

fn sgr_mouse(s: &str) -> Option<Event> {
    use MouseEventKind::*;
    let data = s.strip_prefix("[<")?.strip_suffix(['M', 'm'])?;
    let mut values = data.split(';').map(|s| s.parse::<u16>().ok());
    let code = values.next()??;
    let column = values.next()??.checked_sub(1)?;
    let row = values.next()??.checked_sub(1)?;
    let kind = if code & 64 != 0 {
        [ScrollUp, ScrollDown, ScrollLeft, ScrollRight][usize::from(code & 3)]
    } else {
        let button = match code & 3 {
            0 => MouseButton::Left,
            1 => MouseButton::Middle,
            2 => MouseButton::Right,
            _ => return None,
        };
        if s.ends_with('m') {
            Up(button)
        } else if code & 32 != 0 {
            Drag(button)
        } else {
            Down(button)
        }
    };
    Some(Event::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: {
            let mut keys = KeyModifiers::empty();
            keys.set(KeyModifiers::SHIFT, code & 4 != 0);
            keys.set(KeyModifiers::ALT, code & 8 != 0);
            keys.set(KeyModifiers::CONTROL, code & 16 != 0);
            keys
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheel_direction_and_shift_survive_sgr_decoding() {
        use MouseEventKind::*;
        for (code, kind, modifiers) in [
            (16, Down(MouseButton::Left), KeyModifiers::CONTROL),
            (
                20,
                Down(MouseButton::Left),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
            (64, ScrollUp, KeyModifiers::NONE),
            (66, ScrollLeft, KeyModifiers::NONE),
            (67, ScrollRight, KeyModifiers::NONE),
            (68, ScrollUp, KeyModifiers::SHIFT),
            (69, ScrollDown, KeyModifiers::SHIFT),
        ] {
            assert_eq!(
                sgr_mouse(&format!("[<{code};7;9M")),
                Some(Event::Mouse(MouseEvent {
                    kind,
                    column: 6,
                    row: 8,
                    modifiers,
                }))
            );
        }
    }

    #[test]
    fn navigation_keys_keep_their_modifiers() -> io::Result<()> {
        let mut d = Decoder::default();
        for unit in "\x08\x0a\r\x7f\x1b[1;5A\x1b[1;2B".encode_utf16() {
            d.feed(unit)?;
        }
        use KeyCode::*;
        let modified = |code, keys| Event::Key(KeyEvent::new(code, keys));
        assert_eq!(
            d.queue.into_iter().collect::<Vec<_>>(),
            vec![
                modified(Char('h'), KeyModifiers::CONTROL),
                modified(Char('j'), KeyModifiers::CONTROL),
                key(Enter),
                key(Backspace),
                modified(Up, KeyModifiers::CONTROL),
                modified(Down, KeyModifiers::SHIFT),
            ]
        );
        Ok(())
    }

    #[test]
    fn paste_does_not_confirm_or_inject_keys() -> io::Result<()> {
        let mut d = Decoder::default();
        for unit in "\x1b[200~Ysq\r\nА🌊\x1b[A\x1b[201~Y\x0f\x1b[<0;7;9M".encode_utf16() {
            d.feed(unit)?;
        }
        assert_eq!(
            d.queue.pop_front(),
            Some(Event::Paste("Ysq\nА🌊\x1b[A".into()))
        );
        assert_eq!(d.queue.pop_front(), Some(key(KeyCode::Char('Y'))));
        assert_eq!(
            d.queue.pop_front(),
            Some(Event::Key(KeyEvent::new(
                KeyCode::Char('o'),
                KeyModifiers::CONTROL
            )))
        );
        assert!(matches!(
            d.queue.pop_front(),
            Some(Event::Mouse(MouseEvent {
                column: 6,
                row: 8,
                kind: MouseEventKind::Down(MouseButton::Left),
                ..
            }))
        ));
        assert!(d.queue.is_empty());
        Ok(())
    }
}
