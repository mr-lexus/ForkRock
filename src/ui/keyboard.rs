use super::*;

// Terminal events carry characters, not hardware scan codes. Only remap
// unambiguous Russian letters, never punctuation shared by both layouts.
fn qwerty(c: char) -> char {
    const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбюЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ";
    const EN: &[u8] = b"`qwertyuiop[]asdfghjkl;'zxcvbnm,.~QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>";
    if c.is_ascii() {
        return c;
    }
    RU.chars()
        .position(|ch| ch == c)
        .map_or(c, |n| EN[n] as char)
}

pub(super) fn control_key(key: KeyEvent) -> KeyCode {
    match key.code {
        KeyCode::Char(c) if key.modifiers == KeyModifiers::CONTROL => KeyCode::Char(qwerty(c)),
        code => code,
    }
}

impl App {
    pub(super) fn shortcut(&self, key: KeyEvent) -> KeyCode {
        let KeyCode::Char(c) = key.code else {
            return key.code;
        };
        // Confirmations have their own deliberately restricted allowlist.
        if self.confirm.is_some() {
            return key.code;
        }
        if self.editor.is_some()
            || self.menu.is_some()
            || self.picker.is_some()
            || !(key.modifiers - KeyModifiers::SHIFT).is_empty()
        {
            return control_key(key);
        }
        let physical = qwerty(c);
        if self.prefix.is_none() && self.resolver.is_none() {
            for bindings in [&self.profile.keys, &self.preferences.global.keys] {
                if bindings.is_empty() {
                    continue;
                }
                if let Some(action) = bindings
                    .get(&c.to_string())
                    .or_else(|| bindings.get(&physical.to_string()))
                    .and_then(|s| s.chars().next())
                {
                    return KeyCode::Char(qwerty(action));
                }
            }
        }
        KeyCode::Char(physical)
    }
}

#[test]
fn russian_keys_preserve_case_and_ambiguous_punctuation() {
    let pairs = "йцукенгшщзхъфывапролджэячсмитьбю"
        .chars()
        .map(qwerty)
        .collect::<String>();
    assert_eq!(pairs, "qwertyuiop[]asdfghjkl;'zxcvbnm,.");
    assert_eq!(
        "ЁОФДНЖБЮ".chars().map(qwerty).collect::<String>(),
        "~JALY:<>"
    );
    for ch in ['.', '/', ':', 'q', 'S', '日', '🦀'] {
        assert_eq!(qwerty(ch), ch);
    }
}
