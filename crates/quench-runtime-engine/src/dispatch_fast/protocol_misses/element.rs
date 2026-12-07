//! Protocol misses of keyed reads and writes, deletes and named reads past their rows (`protocol_family::ELEMENT`).

use super::super::*;

/// `GetIndex`'s miss (`get_index_miss_in_lane`).
pub(crate) const GET_INDEX: u8 = 0;
/// `SetIndex`'s miss (the general step).
pub(crate) const SET_INDEX: u8 = 1;
/// `Delete`'s miss (the general step).
pub(crate) const DELETE: u8 = 2;
/// `GetField` of a string primitive's miss (the general step).
pub(crate) const GET_FIELD_STRING: u8 = 3;
/// `GetField` of a nested base's miss (`get_field_nested_miss`).
pub(crate) const GET_FIELD_NESTED: u8 = 4;
/// `GetField` at a getter site's miss (`get_field_getter_miss`).
pub(crate) const GET_FIELD_GETTER: u8 = 5;

/// The body that completes an element record its row leaves unresolved (`protocol_miss`), as each
/// miss above names it; the others take the general step.
pub(crate) const fn element_miss_of(parameters: u8) -> Handler {
    match parameters {
        GET_INDEX => get_index_miss_in_lane as Handler,
        GET_FIELD_NESTED => get_field_nested_miss,
        GET_FIELD_GETTER => get_field_getter_miss,
        _ => general_step_in_lane,
    }
}
