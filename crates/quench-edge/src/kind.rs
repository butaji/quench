//! The one test of a value word's kind: a lookup of the kind's row in the encoding's `KINDS` table. Every
//! predicate of this crate is this test on some row, so each kind's bits are written once, as data.

pub use crate::encoding::Kind;

/// Whether `raw` is of `kind`: its shifted field, less the row's `lo`, is within the row's span (or past it, for
/// an `outside` row). The staged emitter (`staged::value::is_kind`) emits the same three operations.
#[inline(always)]
pub(crate) fn is_kind(raw: u64, kind: Kind) -> bool {
    let row = kind.test();
    ((raw >> row.shift).wrapping_sub(row.lo) <= row.span) != row.outside
}
