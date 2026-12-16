//! The whitespace that `trim` strips: the ECMAScript WhiteSpace and LineTerminator units
//! (`is_trim_space`), and the strip of either end of a string's units (`trim_bounds`).
use super::super::code_units::code_unit;
use super::*;

/// U+0009..U+000D, tab through carriage return: the first run of whitespace units.
const CONTROL_RUN_FIRST: u64 = 0x09;
const CONTROL_RUN_LENGTH: u64 = 5;
/// U+0020 and U+00A0.
const SPACE_UNIT: u64 = 0x20;
const NO_BREAK_SPACE_UNIT: u64 = 0xA0;
/// U+2000..=U+200A, the typographic spaces.
const TYPOGRAPHIC_SPACES_FIRST: u64 = 0x2000;
const TYPOGRAPHIC_SPACES_LENGTH: u64 = 11;
/// U+2028 and U+2029, the line and paragraph separators.
const SEPARATORS_FIRST: u64 = 0x2028;
const SEPARATORS_LENGTH: u64 = 2;
/// The other wide whitespace units: U+1680, U+202F, U+205F, U+3000 and U+FEFF.
const WIDE_SPACE_UNITS: [u64; 5] = [0x1680, 0x202F, 0x205F, 0x3000, 0xFEFF];

/// Whether the code unit `unit` is ECMAScript WhiteSpace or LineTerminator (what `trim` strips):
/// U+0009..U+000D, U+0020, U+00A0, and, of a wide string, U+1680, U+2000..U+200A, U+2028, U+2029,
/// U+202F, U+205F, U+3000 and U+FEFF. A narrow unit is at most U+00FF, so it tests the first three.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn is_trim_space<S: Stage>(stage: &mut S, width: UnitWidth, unit: S::Word) -> S::Cond {
    let in_range = |stage: &mut S, first: u64, count: u64| {
        let offset = stage.add_imm(unit, first.wrapping_neg());
        let bound = stage.constant(count);
        stage.ult(offset, bound)
    };
    let controls = in_range(stage, CONTROL_RUN_FIRST, CONTROL_RUN_LENGTH);
    let space = stage.eq_imm(unit, SPACE_UNIT);
    let no_break = stage.eq_imm(unit, NO_BREAK_SPACE_UNIT);
    let narrow = stage.any(controls, space);
    let narrow = stage.any(narrow, no_break);
    if width == UnitWidth::Narrow {
        return narrow;
    }
    let mut found = narrow;
    let spaces = in_range(stage, TYPOGRAPHIC_SPACES_FIRST, TYPOGRAPHIC_SPACES_LENGTH);
    found = stage.any(found, spaces);
    let separators = in_range(stage, SEPARATORS_FIRST, SEPARATORS_LENGTH);
    found = stage.any(found, separators);
    for single in WIDE_SPACE_UNITS {
        let same = stage.eq_imm(unit, single);
        found = stage.any(found, same);
    }
    found
}

/// The units `trim` keeps of the flat string of `width` at `units`, `length` long: the start and end
/// left once the whitespace (`is_trim_space`) at the chosen ends is stripped. `trimStart` keeps the
/// end, `trimEnd` the start. The one body of `trim`, `trimStart` and `trimEnd` for every tier.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn trim_bounds<S: Stage>(
    stage: &mut S,
    width: UnitWidth,
    units: S::Word,
    length: S::Word,
    (from_start, from_end): (bool, bool),
) -> (S::Word, S::Word) {
    let zero = stage.constant(0);
    let start = if from_start {
        leading_space_end(stage, width, units, length, zero)
    } else {
        zero
    };
    let end = if from_end {
        trailing_space_end(stage, width, units, length, start)
    } else {
        length
    };
    (start, end)
}

/// The index that the whitespace at the start of the `length` units at `units` ends at: the scan
/// steps past each whitespace unit from `zero`.
fn leading_space_end<S: Stage>(
    stage: &mut S,
    width: UnitWidth,
    units: S::Word,
    length: S::Word,
    zero: S::Word,
) -> S::Word {
    let [start] = stage.loop_words(
        [zero],
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, [index]| {
            let inside = stage.ult(index, length);
            let space = stage.choose(
                inside,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| {
                    let unit = code_unit(stage, width == UnitWidth::Wide, units, index);
                    let space = is_trim_space(stage, width, unit);
                    let (one, none) = (stage.constant(1), stage.constant(0));
                    stage.select(space, one, none)
                },
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| stage.constant(0),
            );
            let more = stage.ne_imm(space, 0u64);
            (more, [stage.add(index, space)])
        },
    );
    start
}

/// The index that the whitespace at the end of the `length` units at `units` starts at, scanning
/// down from `length` and not past `start`.
fn trailing_space_end<S: Stage>(
    stage: &mut S,
    width: UnitWidth,
    units: S::Word,
    length: S::Word,
    start: S::Word,
) -> S::Word {
    let [end] = stage.loop_words(
        [length],
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, [end]| {
            let inside = stage.ult(start, end);
            let space = stage.choose(
                inside,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| {
                    let last = stage.add_imm(end, u64::MAX);
                    let unit = code_unit(stage, width == UnitWidth::Wide, units, last);
                    let space = is_trim_space(stage, width, unit);
                    let (one, none) = (stage.constant(1), stage.constant(0));
                    stage.select(space, one, none)
                },
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| stage.constant(0),
            );
            let more = stage.ne_imm(space, 0u64);
            (more, [stage.sub(end, space)])
        },
    );
    end
}
