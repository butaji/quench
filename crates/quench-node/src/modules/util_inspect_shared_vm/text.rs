//! Text of inspected values: UTF-16 lengths, `strEscape` quoting and escaping, colour removal,
//! and the plural and padding words the formatter writes with.

use quench_runtime::units::{CARRIAGE_RETURN, LINE_FEED};

/// The first unit of a high (lead) surrogate.
const LEAD_SURROGATE_FIRST: u16 = 0xd800;
/// The last unit of a high (lead) surrogate.
const LEAD_SURROGATE_LAST: u16 = 0xdbff;
/// The first unit of a low (trail) surrogate.
const TRAIL_SURROGATE_FIRST: u16 = 0xdc00;
/// The last unit of a low (trail) surrogate.
const TRAIL_SURROGATE_LAST: u16 = 0xdfff;
/// The units of a surrogate pair, which together spell one code point.
const UTF16_PAIR_UNITS: usize = 2;

/// The UTF-16 length JavaScript reports for `text`.
pub(crate) fn js_length(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `strEscape`'s quoting: pick a delimiter, escape controls and lone surrogates, keep pairs.
pub(crate) fn quote_units(units: &[u16]) -> Vec<u16> {
    let contains = |unit: u8| units.contains(&u16::from(unit));
    let template_opener = [u16::from(b'$'), u16::from(b'{')];
    let delimiter = if !contains(b'\'') {
        b'\''
    } else if !contains(b'"') {
        b'"'
    } else if !contains(b'`')
        && !units
            .windows(template_opener.len())
            .any(|pair| pair == template_opener)
    {
        b'`'
    } else {
        b'\''
    };
    let mut output = vec![u16::from(delimiter)];
    output.extend(escape_units(units, delimiter == b'\''));
    output.push(u16::from(delimiter));
    output
}

/// `strEscapeSequencesReplacer`'s `meta` table: controls, backslash, optionally the single
/// quote, and lone surrogates become escapes.
pub(crate) fn escape_units(units: &[u16], escape_single_quote: bool) -> Vec<u16> {
    let mut output = Vec::with_capacity(units.len());
    let mut index = 0;
    while index < units.len() {
        let unit = units[index];
        if is_surrogate_pair_at(units, index) {
            output.extend_from_slice(&units[index..index + UTF16_PAIR_UNITS]);
            index += UTF16_PAIR_UNITS;
            continue;
        }
        match unit_escape(unit, escape_single_quote) {
            Some(escape) => output.extend(escape.encode_utf16()),
            None => output.push(unit),
        }
        index += 1;
    }
    output
}

/// Whether the unit at `index` opens a well-formed pair: a lead surrogate, then a trail one.
fn is_surrogate_pair_at(units: &[u16], index: usize) -> bool {
    (LEAD_SURROGATE_FIRST..=LEAD_SURROGATE_LAST).contains(&units[index])
        && units
            .get(index + 1)
            .is_some_and(|next| (TRAIL_SURROGATE_FIRST..=TRAIL_SURROGATE_LAST).contains(next))
}

/// The escape one unit is written as, `None` when it is written as it is.
fn unit_escape(unit: u16, escape_single_quote: bool) -> Option<String> {
    const BACKSPACE: u16 = 8;
    const TAB: u16 = 9;
    const FORM_FEED: u16 = 12;
    const C0_END: u16 = 31;
    const DELETE: u16 = 127;
    const C1_END: u16 = 159;
    const NAMED_ESCAPES: [(u16, &str); 5] = [
        (BACKSPACE, "\\b"),
        (TAB, "\\t"),
        (LINE_FEED, "\\n"),
        (FORM_FEED, "\\f"),
        (CARRIAGE_RETURN, "\\r"),
    ];
    if let Some((_, escape)) = NAMED_ESCAPES.iter().find(|(named, _)| *named == unit) {
        return Some((*escape).to_owned());
    }
    match unit {
        _ if unit == u16::from(b'\\') => Some("\\\\".to_owned()),
        _ if unit == u16::from(b'\'') && escape_single_quote => Some("\\'".to_owned()),
        0..=C0_END | DELETE..=C1_END => Some(format!("\\x{unit:02X}")),
        LEAD_SURROGATE_FIRST..=TRAIL_SURROGATE_LAST => Some(format!("\\u{unit:04x}")),
        _ => None,
    }
}

/// `quote`: the text as a JavaScript string literal.
pub(super) fn quote(text: &[u16]) -> String {
    String::from_utf16_lossy(&quote_units(text))
}

/// `removeColors`: the text without its SGR sequences.
pub(super) fn remove_colors(text: &str) -> String {
    super::super::util_strip::strip_vt_control_characters(text)
}

/// The plural ending for `count` (`s` above one).
pub(super) fn plural(count: usize) -> &'static str {
    if count > 1 {
        "s"
    } else {
        ""
    }
}

/// `... N more items`, when `remaining` entries were left out.
pub(super) fn push_remaining(output: &mut Vec<String>, remaining: usize) {
    if remaining > 0 {
        output.push(format!("... {remaining} more item{}", plural(remaining)));
    }
}

/// `text` padded with spaces to `width` columns, on the start or the end.
pub(super) fn pad(text: &str, width: usize, start: bool) -> String {
    let fill = " ".repeat(width.saturating_sub(js_length(text)));
    if start {
        fill + text
    } else {
        format!("{text}{fill}")
    }
}
