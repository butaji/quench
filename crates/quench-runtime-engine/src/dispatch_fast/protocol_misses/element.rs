//! Protocol misses of keyed reads and writes, deletes and named reads past their rows (`protocol_family::ELEMENT`).

use super::super::*;

/// The miss body of an element record whose site parameters are `parameters`.
pub(crate) const fn element_miss_of(parameters: u8) -> Handler {
    match parameters {
        GET_INDEX => super::super::indexed_rows::get_index_miss as Handler,
        GET_FIELD_NESTED => super::super::get_field_nested_in_place as Handler,
        GET_FIELD_GETTER => super::super::get_field_getter_miss as Handler,
        _ => general_step_in_lane,
    }
}

/// `GetIndex`'s miss (`indexed_rows::get_index_miss`).
pub(crate) const GET_INDEX: u8 = 0;
/// `SetIndex`'s miss (the general step).
pub(crate) const SET_INDEX: u8 = 1;
/// `Delete`'s miss (the general step).
pub(crate) const DELETE: u8 = 2;
/// `GetField` of a string primitive's miss (the general step).
pub(crate) const GET_FIELD_STRING: u8 = 3;
/// `GetField` of a nested base's miss (`get_field_nested_in_place`).
pub(crate) const GET_FIELD_NESTED: u8 = 4;
/// `GetField` at a getter site's miss (`get_field_getter_miss`): the getter's lane activation.
pub(crate) const GET_FIELD_GETTER: u8 = 5;
