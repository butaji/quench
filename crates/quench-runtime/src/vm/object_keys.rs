use quench_rows::{ShapeId, SlotIndex};

use super::*;
use quench_edge::ShapeId;

/// Keys an object lists, held inline up to a count most objects stay within, so listing
/// them allocates no buffer beside the array that takes them.
pub(super) type EnumerableKeys<T> = smallvec::SmallVec<[T; INLINE_ENUMERABLE_KEYS]>;
/// Object literals and class instances mostly hold up to eight properties.
const INLINE_ENUMERABLE_KEYS: usize = 8;
mod memo_table;
pub(super) use memo_table::{ShapeKeyTable, ShapeKeys};
mod kind;
pub use kind::EnumerableOwnPropertyKind;
mod plain;
mod names;
mod memo;
mod key_values;
mod general;

