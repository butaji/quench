//! Protocol misses of leaf, Math and builtin native calls (`protocol_family::LEAF_CALL`).
//!
//! The parameters (low byte of `protocol_row`'s `MISS`) are a kind in the top two bits and a
//! payload in the rest: a leaf call's payload is its leaf form (`leaf << 3`) and argument count,
//! a builtin or Math call's is its row, a Reflect.get call's is none.

use super::super::leaf_calls::script_call_leaf_prove_miss;
use super::super::native_calls::{builtin_miss_of, math_miss_of, reflect_get_miss};
use super::super::*;
use super::script_call::{ARGC_2, ARGC_3, ARGC_4};
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The kind of a parameter byte: a leaf call (`leaf_parameters`).
const KIND_MASK: u8 = 0xc0;
const LEAF_KIND: u8 = 0;
/// A builtin native call of `builtin_miss_of`'s row.
pub(crate) const BUILTIN_KIND: u8 = 1 << 6;
/// A Math call of `math_miss_of`'s row.
pub(crate) const MATH_KIND: u8 = 2 << 6;
/// A `Reflect.get` call (`reflect_get_miss`).
pub(crate) const REFLECT_GET_KIND: u8 = 3 << 6;
const PAYLOAD_MASK: u8 = !KIND_MASK;
/// The bits of a leaf payload below its form: the argument count's (`leaf_parameters`).
const LEAF_SHIFT: u32 = 3;
const ARGC_MASK: u8 = 7;

/// The parameters of a leaf call of `leaf` form (`PLAIN_LEAF`..`THIS_LEAF`) and argument count
/// `argc` (at most `FIXED_ARGUMENT_COPIES`).
pub(crate) const fn leaf_parameters(leaf: u8, argc: u8) -> u8 {
    LEAF_KIND | (leaf << LEAF_SHIFT) | argc
}

/// The leaf form and argument count of a leaf call's `parameters` (`leaf_parameters`); `None` for
/// another kind. The lane frame's leaf call (`LaneFrame::call_entry`) reads its form from here.
pub(crate) const fn leaf_of(parameters: u8) -> Option<(u8, u16)> {
    if parameters & KIND_MASK != LEAF_KIND {
        return None;
    }
    let payload = parameters & PAYLOAD_MASK;
    Some((payload >> LEAF_SHIFT, (payload & ARGC_MASK) as u16))
}

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::LEAF_CALL | parameters })`).
pub(crate) const fn leaf_call_miss_of(parameters: u8) -> LaneRow {
    let payload = parameters & PAYLOAD_MASK;
    match parameters & KIND_MASK {
        BUILTIN_KIND => builtin_miss_of(payload),
        MATH_KIND => math_miss_of(payload),
        REFLECT_GET_KIND => lane_row!(reflect_get_miss),
        _ => leaf_miss_of_form(payload),
    }
}

/// The leaf call body of a leaf-form payload (`leaf_parameters`).
const fn leaf_miss_of_form(payload: u8) -> LaneRow {
    let argc = payload & ARGC_MASK;
    match payload >> LEAF_SHIFT {
        PLAIN_LEAF => leaf_argc_miss_of::<PLAIN_LEAF>(argc),
        CAPTURE_LEAF => leaf_argc_miss_of::<CAPTURE_LEAF>(argc),
        CONTEXT_LEAF => leaf_argc_miss_of::<CONTEXT_LEAF>(argc),
        THIS_LEAF => leaf_argc_miss_of::<THIS_LEAF>(argc),
        _ => lane_row!(script_call_full_miss),
    }
}

/// The leaf call body of form `LEAF` at argument count `argc`, where the counts the rows name
/// (0, 1, `ARGC_2`..`ARGC_4`) each take their own instance and any other count is the full miss.
const fn leaf_argc_miss_of<const LEAF: u8>(argc: u8) -> LaneRow {
    match argc {
        0 => lane_row!(script_call_leaf_prove_miss::<LEAF, 0>; LEAF, 0),
        1 => lane_row!(script_call_leaf_prove_miss::<LEAF, 1>; LEAF, 1),
        ARGC_2 => lane_row!(script_call_leaf_prove_miss::<LEAF, { ARGC_2 as u16 }>; LEAF, ARGC_2 as u16),
        ARGC_3 => lane_row!(script_call_leaf_prove_miss::<LEAF, { ARGC_3 as u16 }>; LEAF, ARGC_3 as u16),
        ARGC_4 => lane_row!(script_call_leaf_prove_miss::<LEAF, { ARGC_4 as u16 }>; LEAF, ARGC_4 as u16),
        _ => lane_row!(script_call_full_miss),
    }
}
