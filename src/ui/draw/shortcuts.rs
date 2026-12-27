//! Hit regions are built from the same, static labels the terminal displays.
//! Never interpret notices, paths, branch names or other user data as keys.
use super::*;
use KeyCode::*;

#[derive(Clone, Copy)]
pub(in crate::ui) enum Shortcut {
    Key(KeyCode),
    Ctrl(KeyCode),
    Shift(KeyCode),
    Leader(char),
    Command(&'static str),
    StopAi,
}

impl App {
    pub(in crate::ui) fn click_shortcut(
        &mut self,
        screen: &mut Screen,
        key: Shortcut,
    ) -> Result<()> {
        let (code, modifiers) = match key {
            Shortcut::Ctrl(code) => (code, KeyModifiers::CONTROL),
            Shortcut::Shift(code) => (code, KeyModifiers::SHIFT),
            Shortcut::Key(code) => (code, KeyModifiers::NONE),
            Shortcut::Leader(c) => {
                self.prefix = Some(' ');
                (Char(c), KeyModifiers::NONE)
            }
            Shortcut::Command(cmd) => {
                self.open_editor(Mode::Command, cmd.to_owned());
                return Ok(());
            }
            Shortcut::StopAi => return self.stop_ai(),
        };
        self.key(screen, KeyEvent::new(code, modifiers))
    }
}

impl Areas {
    pub(in crate::ui) fn shortcuts(&mut self, line: Rect, text: &'static str) {
        use Shortcut::*;
        // Groups are separated by two or more spaces. Indentation and column
        // offsets are measured in display cells, not UTF-8 bytes.
        let mut x = line.x;
        let mut rest = text;
        while !rest.is_empty() {
            let item = rest.trim_start();
            x = x.saturating_add((rest.len() - item.len()) as u16);
            let end = item.find("  ").unwrap_or(item.len());
            let group = &item[..end];
            let width = group.width() as u16;
            if group.is_empty() || x >= line.right() {
                break;
            }
            let key = group.split_ascii_whitespace().next().unwrap_or_default();
            if x + key.width() as u16 > line.right() {
                break;
            }
            let mut add = |offset: u16, len: u16, action| {
                let left = x + offset;
                let width = len.min(line.right().saturating_sub(left));
                if width > 0 {
                    self.shortcuts
                        .push((Rect::new(left, line.y, width, 1), action));
                }
            };
            let pair = match key {
                "↑↓" | "↑" => Some((
                    Key(Up),
                    Key(Down),
                    if group.starts_with("↑ ") { 2 } else { 1 },
                )),
                "←→" | "←" => Some((
                    Key(Left),
                    Key(Right),
                    if group.starts_with("← ") { 2 } else { 1 },
                )),
                "Shift" => Some((Shift(Up), Shift(Down), 7)),
                "h/l" => Some((Key(Char('h')), Key(Char('l')), 2)),
                "<" => Some((Key(Char('<')), Key(Char('>')), 2)),
                "j/k" => Some((Key(Char('j')), Key(Char('k')), 2)),
                "0/$" => Some((Key(Char('0')), Key(Char('$')), 2)),
                "w/b" => Some((Key(Char('w')), Key(Char('b')), 2)),
                "PgUp/PgDn" | "PgUp/Dn" => Some((Key(PageUp), Key(PageDown), 5)),
                _ => None,
            };
            if let Some((a, b, split)) = pair {
                add(0, split, a);
                add(split, width.saturating_sub(split), b);
            } else {
                let shortcut = match key {
                    "Ctrl+P" => Some(Ctrl(Char('p'))),
                    "Ctrl+R" => Some(Ctrl(Char('r'))),
                    "Ctrl+A" => Some(Ctrl(Char('a'))),
                    "Ctrl+O" => Some(Ctrl(Char('o'))),
                    "Ctrl+S" => Some(Ctrl(Char('s'))),
                    "Ctrl+↑" => Some(Ctrl(Up)),
                    "Ctrl+↓" => Some(Ctrl(Down)),
                    "Ctrl+←" => Some(Ctrl(Left)),
                    "Ctrl+→" => Some(Ctrl(Right)),
                    "Space" => group.chars().nth(6).map(Leader),
                    "F2" => Some(Key(F(2))),
                    "F3" => Some(Key(F(3))),
                    "F4" => Some(Key(F(4))),
                    "F5" => Some(Key(F(5))),
                    "F6" => Some(Key(F(6))),
                    "F9" => Some(Key(F(9))),
                    "Tab" => Some(Key(Tab)),
                    "Del" => Some(Key(Delete)),
                    "Esc" => Some(Key(Esc)),
                    "Enter" => Some(Key(Enter)),
                    ":wt-add" => Some(Command("wt-add ")),
                    ":alias" => Some(Command("alias ")),
                    ":pin" => Some(Command("pin")),
                    ":stop-ai" => Some(StopAi),
                    "*" => None,
                    _ if key.len() == 1 => key.chars().next().map(|c| Key(Char(c))),
                    _ => None,
                };
                if let Some(k) = shortcut {
                    add(0, width, k);
                }
            }
            rest = &item[end..];
            x = x.saturating_add(width);
        }
    }
}
