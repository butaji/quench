//! The words of a grown array's record, one home for the code the build emits (`heap`, `emit`) and the support
//! object's push and growth (`replay_support::arena`, compiled in by path): its length, its values' address, their
//! capacity.

/// The word of a grown array's record that holds its length, an int32.
pub(crate) const GROWN_LENGTH: usize = 0;
/// The word that holds the address of its values.
pub(crate) const GROWN_VALUES: usize = 1;
/// The word that holds its values' capacity.
pub(crate) const GROWN_CAPACITY: usize = 2;
/// The words of its record: its length, its values' address, their capacity.
pub(crate) const GROWN_WORDS: usize = 3;
