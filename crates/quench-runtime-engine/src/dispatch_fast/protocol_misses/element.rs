//! Protocol misses of keyed reads and writes, deletes and named reads past their rows (`protocol_family::ELEMENT`).

/// `GetIndex`'s miss (the general step).
pub(crate) const GET_INDEX: u8 = 0;
/// `SetIndex`'s miss (the general step).
pub(crate) const SET_INDEX: u8 = 1;
/// `Delete`'s miss (the general step).
pub(crate) const DELETE: u8 = 2;
/// `GetField` of a string primitive's miss (the general step).
pub(crate) const GET_FIELD_STRING: u8 = 3;
/// `GetField` of a nested base's miss (`get_field_nested_miss`).
pub(crate) const GET_FIELD_NESTED: u8 = 4;
/// `GetField` at a getter site's miss (the general step).
pub(crate) const GET_FIELD_GETTER: u8 = 5;
