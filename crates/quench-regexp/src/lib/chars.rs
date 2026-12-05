//! Character predicates over code points and units: word characters, line terminators and canonical forms.
use super::*;

pub(super) fn equal(left: u32, right: u32, ignore_case: bool, unicode: bool) -> bool {
    if ignore_case {
        canonical(left, unicode) == canonical(right, unicode)
    } else {
        left == right
    }
}

/// For each canonicalization mode, the code points whose canonical form is another code point,
/// as `(form, member)` pairs ordered by form: the inverse of `canonical`, which
/// case-insensitive class ranges need. The build computes both from `canonical` itself
/// (`build.rs`): scanning every code point had cost each process about 14M instructions at
/// its first case-insensitive class.
pub(super) fn canonical_preimages(unicode: bool) -> &'static [(u32, u32)] {
    if unicode {
        &CANONICAL_PREIMAGES_UNICODE
    } else {
        &CANONICAL_PREIMAGES_BMP
    }
}

/// The code points other than `key` itself whose canonical form is `key`.
pub(super) fn canonical_preimages_of(key: u32, unicode: bool) -> impl Iterator<Item = u32> {
    let table = canonical_preimages(unicode);
    let first = table.partition_point(|(form, _)| *form < key);
    table[first..]
        .iter()
        .take_while(move |(form, _)| *form == key)
        .map(|(_, member)| *member)
}

/// The units `\w` matches, as inclusive ranges.
/// The units `\w` also matches under unicode case folding: long s and the Kelvin sign.
pub(super) const fn in_units(value: u32, ranges: &[(u32, u32)]) -> bool {
    let mut index = 0;
    while index < ranges.len() {
        if ranges[index].0 <= value && value <= ranges[index].1 {
            return true;
        }
        index += 1;
    }
    false
}

pub(super) const fn is_word(value: u32) -> bool {
    in_units(value, &WORD_UNITS)
}

pub(super) const fn is_word_mode(value: u32, ignore_case: bool) -> bool {
    is_word(value) || (ignore_case && in_units(value, &FOLDED_WORD_UNITS))
}

pub(super) fn is_line_terminator(value: u32) -> bool {
    in_units(value, &LINE_TERMINATORS)
}
