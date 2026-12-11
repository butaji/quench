//! Protocol misses of keyed reads and writes, deletes and named reads past their rows (`protocol_family::ELEMENT`).

use super::super::*;

/// `GetIndex`'s miss (`get_index_miss`): the site's host read past the row's dense arm.
pub(crate) const GET_INDEX: u8 = 0;
/// `SetIndex`'s miss (`set_index_miss`): the site's host store past the row's dense arm.
pub(crate) const SET_INDEX: u8 = 1;
/// `Delete`'s miss (the general step).
pub(crate) const DELETE: u8 = 2;
/// `GetField` of a string primitive's miss (the general step).
pub(crate) const GET_FIELD_STRING: u8 = 3;
/// `GetField` of a nested base's miss (`get_field_nested_miss`): the hops' entries, which refresh the hint.
pub(crate) const GET_FIELD_NESTED: u8 = 4;
/// `GetField` at a getter site's miss (`get_field_getter_miss`): the getter's forward or its frameless call in
/// the lane. The general step would call it through the VM's frame entry, a full activation per read.
pub(crate) const GET_FIELD_GETTER: u8 = 5;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::ELEMENT | parameters })`).
pub(crate) const fn element_miss_of(parameters: u8) -> Handler {
    match parameters {
        GET_INDEX => get_index_miss as Handler,
        SET_INDEX => set_index_miss as Handler,
        GET_FIELD_NESTED => get_field_nested_miss as Handler,
        GET_FIELD_GETTER => get_field_getter_miss as Handler,
        _ => general_step_in_lane,
    }
}
