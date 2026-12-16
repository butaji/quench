//! The fill rows of `padStart` and `padEnd` and of `repeat` (`pad_into_row`, `repeat_into_row`),
//! which copy their units once and double the copies through `double_through`.
use super::super::code_units::code_unit;
use super::*;

/// `count` units of a pattern already at the start of the `length` units at `out` (`count`
/// at most `length`, above zero) doubled through the rest: each copy takes the units written so
/// far, or the cut still left, so a run of n units takes about log2(n / count) copies.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn double_through<S: Stage>(
    stage: &mut S,
    wide: bool,
    out: S::Word,
    length: S::Word,
    count: S::Word,
) {
    let unit_bytes = if wide { WIDE_UNIT_BYTES } else { 1 };
    let more = stage.ult(count, length);
    stage.choose(
        more,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let [_] = stage.loop_words(
                [count],
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage, [written]| {
                    let left = stage.sub(length, written);
                    let short = stage.ult(left, written);
                    let step = stage.select(short, left, written);
                    let offset = stage.mul_imm(written, unit_bytes);
                    let at = stage.add(out, offset);
                    stage.copy_span(wide, at, out, step);
                    let next = stage.add(written, step);
                    (stage.ult(next, length), [next])
                },
            );
            stage.constant(0)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
    );
}

/// `padStart` or `padEnd`: the `text_length` units at `text` and repeats of the `fill_length`
/// (non-empty) units at `fill` written to the `length` units at `out` (`length` above
/// `text_length`), the filler at the end when `at_end`, else at the start. All are of one width.
/// A one-unit filler is a fill; a longer one is copied once, or its cut, then doubled. The one
/// body of both builtins for every tier, over the span primitives.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn pad_into_row<S: Stage>(
    stage: &mut S,
    wide: bool,
    out: S::Word,
    length: S::Word,
    text: S::Word,
    text_length: S::Word,
    fill: S::Word,
    fill_length: S::Word,
    at_end: bool,
) {
    let unit_bytes = if wide { WIDE_UNIT_BYTES } else { 1 };
    let pad_length = stage.sub(length, text_length);
    let (text_out, pad_out) =
        pad_placement(stage, out, unit_bytes, text_length, pad_length, at_end);
    stage.copy_span(wide, text_out, text, text_length);
    write_filler(stage, wide, pad_out, fill, fill_length, pad_length);
}

/// The words the text and the padding start at: the text first and the padding after it when
/// `at_end`, else the padding first.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn pad_placement<S: Stage>(
    stage: &mut S,
    out: S::Word,
    unit_bytes: u64,
    text_length: S::Word,
    pad_length: S::Word,
    at_end: bool,
) -> (S::Word, S::Word) {
    if at_end {
        let after = stage.mul_imm(text_length, unit_bytes);
        (out, stage.add(out, after))
    } else {
        let after = stage.mul_imm(pad_length, unit_bytes);
        (stage.add(out, after), out)
    }
}

/// The `pad_length` units at `pad_out`: a one-unit filler fills them, a longer one is copied once
/// (or its cut) and doubled.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn write_filler<S: Stage>(
    stage: &mut S,
    wide: bool,
    pad_out: S::Word,
    fill: S::Word,
    fill_length: S::Word,
    pad_length: S::Word,
) {
    let single = stage.eq_imm(fill_length, 1u64);
    stage.choose(
        single,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let zero = stage.constant(0);
            let unit = code_unit(stage, wide, fill, zero);
            stage.fill_span(wide, pad_out, unit, pad_length);
            stage.constant(0)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let short = stage.ult(pad_length, fill_length);
            let first = stage.select(short, pad_length, fill_length);
            stage.copy_span(wide, pad_out, fill, first);
            double_through(stage, wide, pad_out, pad_length, first);
            stage.constant(0)
        },
    );
}

/// `repeat`: the `unit_length` (non-empty) bytes at `unit` copied through the `length` bytes at
/// `out`, a whole multiple of them: one copy, then doubled. The one body of the builtin for every tier.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn repeat_into_row<S: Stage>(
    stage: &mut S,
    out: S::Word,
    length: S::Word,
    unit: S::Word,
    unit_length: S::Word,
) {
    let some = stage.ne_imm(length, 0u64);
    stage.choose(
        some,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            stage.copy_span(false, out, unit, unit_length);
            double_through(stage, false, out, length, unit_length);
            stage.constant(0)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
    );
}
