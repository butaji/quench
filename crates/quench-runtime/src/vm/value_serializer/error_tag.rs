//! `ErrorTag`: the sub-record tags of an error record.

pub(super) const EVAL_ERROR: u8 = b'E';
pub(super) const RANGE_ERROR: u8 = b'R';
pub(super) const REFERENCE_ERROR: u8 = b'F';
pub(super) const SYNTAX_ERROR: u8 = b'S';
pub(super) const TYPE_ERROR: u8 = b'T';
pub(super) const URI_ERROR: u8 = b'U';
pub(super) const MESSAGE: u8 = b'm';
pub(super) const CAUSE: u8 = b'c';
pub(super) const STACK: u8 = b's';
pub(super) const END: u8 = b'.';
