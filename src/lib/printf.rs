//! The conversion specs of `string.format`, read as Lua 5.4's `lstrlib.c` reads them (`getformat`
//! and `checkformat`): the flags, width and precision each conversion accepts, and the number
//! conversions. Pure: no VM, so the rules are tested apart from the library.

use crate::num::{self, Num, Spec};

/// The longest spec `getformat` accepts before the conversion letter.
const MAX_SPEC_LEN: usize = 22;
/// A width or precision has at most this many digits.
const MAX_SPEC_DIGITS: usize = 2;
const FLAGS_FLOAT: &[u8] = b"-+ #0";
const FLAGS_SIGNED: &[u8] = b"-+ 0";
const FLAGS_UNSIGNED: &[u8] = b"-0";
const FLAGS_HEX: &[u8] = b"-#0";
const FLAGS_TEXT: &[u8] = b"-";
/// The floats that are integers in range: `[-2^63, 2^63)`.
const INT_RANGE: std::ops::Range<f64> = -9223372036854775808.0..9223372036854775808.0;
/// The bytes that may appear in a spec before its conversion letter.
const SPEC_BYTES: &[u8] = b"-+ #0123456789.";

/// What a conversion letter formats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Char,
    Int(u8),
    Float(u8),
    Str,
    Quoted,
}

/// One conversion of a format string: its kind, its letter and its parsed spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Directive {
    pub kind: Kind,
    pub spec: Spec,
}

/// The bytes of a conversion after its `%`: the spec's span and the letter, and how many bytes
/// the span covers (so the caller can skip past the whole conversion).
pub fn span(fmt: &[u8], at: usize) -> Result<(&[u8], u8, usize), String> {
    let len = fmt[at..].iter().take_while(|c| SPEC_BYTES.contains(c)).count();
    if len >= MAX_SPEC_LEN {
        return Err("invalid format string to 'format'".to_string());
    }
    let letter = fmt.get(at + len).copied().unwrap_or(0);
    Ok((&fmt[at..at + len], letter, len + 1))
}

/// The directive for `letter` with the spec bytes `raw`, or Lua's error for an invalid one.
pub fn directive(raw: &[u8], letter: u8) -> Result<Directive, String> {
    let kind = match letter {
        b'c' => Kind::Char,
        b'd' | b'i' | b'u' | b'o' | b'x' | b'X' => Kind::Int(letter),
        b'a' | b'A' | b'e' | b'E' | b'f' | b'g' | b'G' => Kind::Float(letter),
        b's' => Kind::Str,
        b'q' if raw.is_empty() => Kind::Quoted,
        b'q' => return Err("specifier '%q' cannot have modifiers".to_string()),
        _ => return Err(format!("invalid conversion '%{}{}' to 'format'", lossy(raw), shown(letter))),
    };
    let (flags, precision_ok) = match kind {
        Kind::Char => (FLAGS_TEXT, false),
        Kind::Int(b'd' | b'i') => (FLAGS_SIGNED, true),
        Kind::Int(b'u') => (FLAGS_UNSIGNED, true),
        Kind::Int(_) => (FLAGS_HEX, true),
        Kind::Float(_) => (FLAGS_FLOAT, true),
        Kind::Str => (FLAGS_TEXT, true),
        Kind::Quoted => (&b""[..], false),
    };
    let spec = read_spec(raw, flags, precision_ok)
        .ok_or_else(|| format!("invalid conversion specification: '%{}{}'", lossy(raw), shown(letter)))?;
    Ok(Directive { kind, spec })
}

/// A conversion letter as the error message shows it: nothing at the end of the format.
fn shown(letter: u8) -> String {
    if letter == 0 { String::new() } else { (letter as char).to_string() }
}

fn lossy(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}

/// `[flags][width][.precision]` with the allowed flags, each number at most two digits, and
/// nothing after them. A width may not start with `0` (that is a flag, or an error).
fn read_spec(raw: &[u8], flags: &[u8], precision_ok: bool) -> Option<Spec> {
    let mut spec = Spec::default();
    let mut i = 0;
    while i < raw.len() && flags.contains(&raw[i]) {
        set_flag(&mut spec, raw[i]);
        i += 1;
    }
    if raw.get(i) != Some(&b'0') {
        let (width, next) = read_digits(raw, i);
        spec.width = width;
        i = next;
        if raw.get(i) == Some(&b'.') && precision_ok {
            let (precision, next) = read_digits(raw, i + 1);
            spec.precision = Some(precision);
            i = next;
        }
    }
    (i == raw.len()).then_some(spec)
}

fn set_flag(spec: &mut Spec, flag: u8) {
    match flag {
        b'-' => spec.minus = true,
        b'+' => spec.plus = true,
        b' ' => spec.space = true,
        b'#' => spec.hash = true,
        _ => spec.zero = true,
    }
}

/// Up to `MAX_SPEC_DIGITS` decimal digits from `i`: their value, and the index after them.
fn read_digits(raw: &[u8], i: usize) -> (usize, usize) {
    let digits: usize = raw[i..].iter().take(MAX_SPEC_DIGITS).take_while(|c| c.is_ascii_digit()).count();
    let value = raw[i..i + digits].iter().fold(0, |v, &c| v * 10 + (c - b'0') as usize);
    (value, i + digits)
}

/// An integer with no integer representation is not an integer conversion's argument.
pub fn to_integer(n: Num) -> Option<i64> {
    match n {
        Num::Int(i) => Some(i),
        Num::Float(f) => (f.fract() == 0.0 && INT_RANGE.contains(&f)).then_some(f as i64),
    }
}

/// The text of a number conversion. `None` when an integer conversion gets a float with no
/// integer value. Conversions other than numbers are the caller's.
pub fn number(d: &Directive, n: Num) -> Option<Vec<u8>> {
    match d.kind {
        Kind::Int(letter) => Some(num::integer(to_integer(n)?, letter, &d.spec)),
        Kind::Float(letter) => {
            let f = match n {
                Num::Int(i) => i as f64,
                Num::Float(f) => f,
            };
            Some(num::float(f, letter, &d.spec))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
