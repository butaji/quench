//! Protocol misses of keyed reads and writes, deletes and named reads past their rows (`protocol_family::ELEMENT`).

use super::super::*;

miss_table! { fn element_miss_of {
    /// `GetIndex`'s miss (`get_index_miss`): the site's host read past the row's dense arm.
    GET_INDEX = 0 => lane_row!(get_index_miss::<false>),
    /// `SetIndex`'s miss (`set_index_miss`): the site's host store past the row's dense arm.
    SET_INDEX = 1 => lane_row!(set_index_miss::<false>),
    /// `Delete`'s miss (the general step).
    DELETE = 2 => lane_row!(general_step_in_lane),
    /// `GetField` of a string primitive's miss (the general step).
    GET_FIELD_STRING = 3 => lane_row!(general_step_in_lane),
    /// `GetField` of a nested base's miss (`get_field_nested_miss`): the hops' entries, which refresh the hint.
    GET_FIELD_NESTED = 4 => lane_row!(get_field_nested_miss),
    /// `GetField` at a getter site's miss (`get_field_getter_miss`): the getter's forward or its frameless call in
    /// the lane. The general step would call it through the VM's frame entry, a full activation per read.
    GET_FIELD_GETTER = 5 => lane_row!(get_field_getter_miss),
    /// `GetIndex` of a `TYPED` row (`get_index_miss::<true>`): the same miss under `KeyRule::TypedValue`.
    GET_INDEX_TYPED = 6 => lane_row!(get_index_miss::<true>),
    /// `SetIndex` of a `TYPED` row (`set_index_miss::<true>`).
    SET_INDEX_TYPED = 7 => lane_row!(set_index_miss::<true>),
} }
