//! Keypress decoding: the decoded key, the escape-sequence table and the CSI modifiers.

use quench_runtime::units::DECIMAL_RADIX;

/// A decoded key, as the `keypress` event reports it.
pub(super) struct Key {
    pub(super) name: Option<String>,
    pub(super) ctrl: bool,
    pub(super) meta: bool,
    pub(super) shift: bool,
    pub(super) code: Option<String>,
}

/// What a prefix of pending characters decodes to.
pub(super) enum Decoded {
    /// The prefix is the start of an escape sequence.
    Incomplete,
    /// A key spanning the first `length` characters, and whether it was escaped.
    Key {
        key: Key,
        length: usize,
        escaped: bool,
    },
}

/// The names of the escape sequences, by code, with any modifier they imply.
const ESCAPE_CODES: &[(&str, &str, Modifier)] = &[
    ("[P", "f1", Modifier::None),
    ("[Q", "f2", Modifier::None),
    ("[R", "f3", Modifier::None),
    ("[S", "f4", Modifier::None),
    ("OP", "f1", Modifier::None),
    ("OQ", "f2", Modifier::None),
    ("OR", "f3", Modifier::None),
    ("OS", "f4", Modifier::None),
    ("[11~", "f1", Modifier::None),
    ("[12~", "f2", Modifier::None),
    ("[13~", "f3", Modifier::None),
    ("[14~", "f4", Modifier::None),
    ("[200~", "paste-start", Modifier::None),
    ("[201~", "paste-end", Modifier::None),
    ("[[A", "f1", Modifier::None),
    ("[[B", "f2", Modifier::None),
    ("[[C", "f3", Modifier::None),
    ("[[D", "f4", Modifier::None),
    ("[[E", "f5", Modifier::None),
    ("[15~", "f5", Modifier::None),
    ("[17~", "f6", Modifier::None),
    ("[18~", "f7", Modifier::None),
    ("[19~", "f8", Modifier::None),
    ("[20~", "f9", Modifier::None),
    ("[21~", "f10", Modifier::None),
    ("[23~", "f11", Modifier::None),
    ("[24~", "f12", Modifier::None),
    ("[A", "up", Modifier::None),
    ("[B", "down", Modifier::None),
    ("[C", "right", Modifier::None),
    ("[D", "left", Modifier::None),
    ("[E", "clear", Modifier::None),
    ("[F", "end", Modifier::None),
    ("[H", "home", Modifier::None),
    ("OA", "up", Modifier::None),
    ("OB", "down", Modifier::None),
    ("OC", "right", Modifier::None),
    ("OD", "left", Modifier::None),
    ("OE", "clear", Modifier::None),
    ("OF", "end", Modifier::None),
    ("OH", "home", Modifier::None),
    ("[1~", "home", Modifier::None),
    ("[2~", "insert", Modifier::None),
    ("[3~", "delete", Modifier::None),
    ("[4~", "end", Modifier::None),
    ("[5~", "pageup", Modifier::None),
    ("[6~", "pagedown", Modifier::None),
    ("[[5~", "pageup", Modifier::None),
    ("[[6~", "pagedown", Modifier::None),
    ("[7~", "home", Modifier::None),
    ("[8~", "end", Modifier::None),
    ("[a", "up", Modifier::Shift),
    ("[b", "down", Modifier::Shift),
    ("[c", "right", Modifier::Shift),
    ("[d", "left", Modifier::Shift),
    ("[e", "clear", Modifier::Shift),
    ("[2$", "insert", Modifier::Shift),
    ("[3$", "delete", Modifier::Shift),
    ("[5$", "pageup", Modifier::Shift),
    ("[6$", "pagedown", Modifier::Shift),
    ("[7$", "home", Modifier::Shift),
    ("[8$", "end", Modifier::Shift),
    ("Oa", "up", Modifier::Ctrl),
    ("Ob", "down", Modifier::Ctrl),
    ("Oc", "right", Modifier::Ctrl),
    ("Od", "left", Modifier::Ctrl),
    ("Oe", "clear", Modifier::Ctrl),
    ("[2^", "insert", Modifier::Ctrl),
    ("[3^", "delete", Modifier::Ctrl),
    ("[5^", "pageup", Modifier::Ctrl),
    ("[6^", "pagedown", Modifier::Ctrl),
    ("[7^", "home", Modifier::Ctrl),
    ("[8^", "end", Modifier::Ctrl),
    ("[Z", "tab", Modifier::Shift),
];

#[derive(Clone, Copy)]
enum Modifier {
    None,
    Shift,
    Ctrl,
}

/// The modifier bits of an xterm sequence: `1 + shift + 2 alt + 4 ctrl + 8 meta`.
const MODIFIER_SHIFT: u32 = 1;
const MODIFIER_META: u32 = 2 | 8;
const MODIFIER_CTRL: u32 = 4;
/// The last control character that is a Ctrl+letter (`\x1a`, Ctrl+Z).
const LAST_CONTROL_LETTER: char = '\x1a';
const BACKSPACE: char = '\x7f';

/// The digits a CSI code spells before its final character, in the `~`, `^` and `$` forms.
const MAX_CODE_DIGITS: usize = 2;
/// The digits a CSI parameter may spell before its final character.
const MAX_PARAMETER_DIGITS: usize = 3;

/// The modifier a CSI parameter digit implies: the digit less one, zero without a digit.
fn modifier_value(digit: Option<&char>) -> u32 {
    digit
        .and_then(|d| d.to_digit(DECIMAL_RADIX))
        .unwrap_or(1)
        .saturating_sub(1)
}

fn all_digits(part: &[char]) -> bool {
    !part.is_empty() && part.iter().all(char::is_ascii_digit)
}

/// `(\d\d?)(;\d)?([~^$])`: a code of one or two digits, with an optional single-digit modifier.
fn tilde_command(number: &[char], last: char) -> Option<(String, u32)> {
    let (number, modifier) = match number.iter().position(|ch| *ch == ';') {
        Some(split) => (&number[..split], Some(&number[split + 1..])),
        None => (number, None),
    };
    let modifier_ok = modifier.is_none_or(|m| m.len() == 1 && all_digits(m));
    if (1..=MAX_CODE_DIGITS).contains(&number.len()) && all_digits(number) && modifier_ok {
        let code: String = number.iter().chain(std::iter::once(&last)).collect();
        let digit = modifier.and_then(|m| m.first());
        return Some((code, modifier_value(digit)));
    }
    None
}

/// `((\d;)?(\d))?([A-Za-z])`: a letter code, with an optional single-digit modifier.
fn letter_command(number: &[char], last: char) -> Option<(String, u32)> {
    let modifier = match number {
        [] => None,
        [digit] if digit.is_ascii_digit() => Some(digit),
        [first, ';', digit] if first.is_ascii_digit() && digit.is_ascii_digit() => Some(digit),
        _ => return None,
    };
    Some((last.to_string(), modifier_value(modifier)))
}

/// `/^(?:(\d\d?)(?:;(\d))?([~^$])|(\d{3}~))$/` then `/^((\d;)?(\d))?([A-Za-z])$/`: the
/// code suffix and modifier a CSI command spells.
fn csi_command(command: &[char]) -> (String, u32) {
    let parsed = match command.split_last() {
        Some((last, number)) if matches!(last, '~' | '^' | '$') => tilde_command(number, *last),
        Some((last, number)) if last.is_ascii_alphabetic() => letter_command(number, *last),
        _ => None,
    };
    parsed.unwrap_or_else(|| (command.iter().collect(), 0))
}

/// The character at `index` of `pending`, if the input has one there.
fn char_at(pending: &[char], index: usize) -> Option<char> {
    pending.get(index).copied()
}

/// Decode the first key of `pending`, as `emitKeys` reads characters one by one.
pub(super) fn decode(pending: &[char]) -> Decoded {
    decode_key(pending).unwrap_or(Decoded::Incomplete)
}

/// `decode`, or `None` when `pending` is still the start of a key.
fn decode_key(pending: &[char]) -> Option<Decoded> {
    let (mut index, ch, escaped) = escape_prefix(pending)?;
    let key = if escaped && (ch == 'O' || ch == '[') {
        let (code, modifier, end) = escape_sequence(pending, index, ch)?;
        index = end;
        escaped_key(code, modifier)
    } else {
        plain_key(ch, escaped)
    };
    Some(Decoded::Key {
        key,
        length: index + 1,
        escaped,
    })
}

/// The index of the character that follows the `ESC` prefix, that character, and whether
/// an `ESC` was there.
fn escape_prefix(pending: &[char]) -> Option<(usize, char, bool)> {
    let mut index = 0;
    let mut ch = char_at(pending, index)?;
    let escaped = ch == '\x1b';
    if escaped {
        index += 1;
        ch = char_at(pending, index)?;
        if ch == '\x1b' {
            index += 1;
            ch = char_at(pending, index)?;
        }
    }
    Some((index, ch, escaped))
}

/// The code, implied modifier and last index of the sequence introduced at `index` by `ch`:
/// `O` for SS3, `[` for CSI.
fn escape_sequence(pending: &[char], index: usize, ch: char) -> Option<(String, u32, usize)> {
    if ch == 'O' {
        ss3_sequence(pending, index)
    } else {
        csi_sequence(pending, index)
    }
}

fn ss3_sequence(pending: &[char], index: usize) -> Option<(String, u32, usize)> {
    let mut index = index + 1;
    let mut ch = char_at(pending, index)?;
    let mut modifier = 0;
    if let Some(digit) = ch.to_digit(DECIMAL_RADIX) {
        modifier = digit.saturating_sub(1);
        index += 1;
        ch = char_at(pending, index)?;
    }
    Some((format!("O{ch}"), modifier, index))
}

fn csi_sequence(pending: &[char], index: usize) -> Option<(String, u32, usize)> {
    let mut code = String::from('[');
    let mut index = index + 1;
    let mut ch = char_at(pending, index)?;
    if ch == '[' {
        code.push(ch);
        index += 1;
        ch = char_at(pending, index)?;
    }
    let start = index;
    for _ in 0..MAX_PARAMETER_DIGITS {
        if !ch.is_ascii_digit() {
            break;
        }
        index += 1;
        ch = char_at(pending, index)?;
    }
    if ch == ';' {
        index += 1;
        ch = char_at(pending, index)?;
        if ch.is_ascii_digit() {
            index += 1;
            char_at(pending, index)?;
        }
    }
    let (suffix, modifier) = csi_command(&pending[start..=index]);
    code.push_str(&suffix);
    Some((code, modifier, index))
}

/// The key an escape sequence spells, with the modifiers its code and bits imply.
fn escaped_key(code: String, modifier: u32) -> Key {
    let mut key = Key {
        name: None,
        ctrl: modifier & MODIFIER_CTRL != 0,
        meta: modifier & MODIFIER_META != 0,
        shift: modifier & MODIFIER_SHIFT != 0,
        code: None,
    };
    match ESCAPE_CODES
        .iter()
        .find(|(candidate, ..)| *candidate == code)
    {
        Some(&(_, name, implied)) => {
            key.name = Some(name.to_owned());
            match implied {
                Modifier::None => {}
                Modifier::Shift => key.shift = true,
                Modifier::Ctrl => key.ctrl = true,
            }
        }
        None => key.name = Some("undefined".to_owned()),
    }
    key.code = Some(code);
    key
}

/// The name of a character that has one of its own.
fn key_name(ch: char) -> Option<&'static str> {
    match ch {
        '\r' => Some("return"),
        '\n' => Some("enter"),
        '\t' => Some("tab"),
        '\x08' | BACKSPACE => Some("backspace"),
        '\x1b' => Some("escape"),
        ' ' => Some("space"),
        _ => None,
    }
}

/// The key a character spells, `escaped` when an `ESC` came before it.
fn plain_key(ch: char, escaped: bool) -> Key {
    let mut key = Key {
        name: None,
        ctrl: false,
        meta: false,
        shift: false,
        code: None,
    };
    if let Some(name) = key_name(ch) {
        key.name = Some(name.to_owned());
        key.meta = escaped;
    } else if !escaped && ch <= LAST_CONTROL_LETTER {
        key.name = char::from_u32(u32::from(ch) + u32::from('a') - 1).map(String::from);
        key.ctrl = true;
    } else if ch.is_ascii_alphanumeric() {
        key.name = Some(ch.to_ascii_lowercase().to_string());
        key.shift = ch.is_ascii_uppercase();
        key.meta = escaped;
    } else if escaped {
        key.meta = true;
    }
    key
}
