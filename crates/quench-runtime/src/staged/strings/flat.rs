//! The record shape of a flat string, shared by the runtime and the b-jit's flat-string reads.

use crate::staged::{ArenaStage, string_length};

/// A flat string's units as the words a row reads: the address of the first, how many there
/// are, and whether each is two bytes (one) or one (zero).
#[derive(Clone, Copy)]
pub struct FlatString<W> {
    pub units: W,
    pub length: W,
    pub wide: W,
}

/// The flat string `value` names among the string records: its units, length and width, read
/// from its record (`string_length::flat_record`), or `None` (leaving at `miss`) where that leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn flat_string<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<FlatString<S::Word>> {
    let (record, wide) = string_length::flat_record(stage, value, miss)?;
    let (units, length) = string_length::unit_words(stage, record, wide);
    let (one, zero) = (stage.constant(1), stage.constant(0));
    let wide = stage.select(wide, one, zero);
    Some(FlatString {
        units,
        length,
        wide,
    })
}
