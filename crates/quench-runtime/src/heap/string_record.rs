//! String records. A flat string's record holds its text as a `StringText` (its run in the string
//! arenas, `string_arena`), and a rope's record holds its two halves' record ids instead. A string
//! of parts holds the kind `KIND_PARTS`, and its `Parts` sit in the side table (`string_parts`)
//! until a first read writes them out. A string of pieces holds `KIND_PIECES` and its `Pieces`
//! sit in the same table; a read leaves it as it is (`string_pieces`). The record is the layout native code reads
//! (`staged::string_layout`): 24 bytes, with the ASCII flag beside the text. A snapshot keeps the
//! whole record space as an image (`records::image`), so the record is `Relocatable`.
use super::side_arena::Relocatable;

pub(crate) use crate::staged::string_layout::StringRecordHead as StringRecord;

// SAFETY: a string record is its `StringText` and an ASCII byte, with explicit zeroed padding: integers
// and bytes only, no address, and every bit pattern is a valid record.
unsafe impl Relocatable for StringRecord {}
