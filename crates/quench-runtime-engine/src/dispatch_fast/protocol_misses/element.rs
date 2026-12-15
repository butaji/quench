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
/// `GetIndex` of a `TYPED` row (`get_index_miss::<true>`): the same miss under `KeyRule::TypedValue`.
pub(crate) const GET_INDEX_TYPED: u8 = 6;
/// `SetIndex` of a `TYPED` row (`set_index_miss::<true>`).
pub(crate) const SET_INDEX_TYPED: u8 = 7;
/// `GetField` at a getter site's miss (`get_field_getter_miss`): the getter's forward or its frameless call in
/// the lane. The general step would call it through the VM's frame entry, a full activation per read.
pub(crate) const GET_FIELD_GETTER: u8 = 5;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::ELEMENT | parameters })`).
pub(crate) const fn element_miss_of(parameters: u8) -> LaneRow {
    match parameters {
        GET_INDEX => lane_row!(get_index_miss::<false>),
        SET_INDEX => lane_row!(set_index_miss::<false>),
        GET_INDEX_TYPED => lane_row!(get_index_miss::<true>),
        SET_INDEX_TYPED => lane_row!(set_index_miss::<true>),
        GET_FIELD_NESTED => lane_row!(get_field_nested_miss),
        GET_FIELD_GETTER => lane_row!(get_field_getter_miss),
        _ => lane_row!(general_step_in_lane),
    }
}
