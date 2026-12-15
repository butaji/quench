//! The lane frame's scoped name, capture, environment and Wasm memory steps of the `Frame` trait, as inherent helpers.

use quench_runtime::staged::Arenas;
use super::*;

/// The completion of a `Return` record in each leaf form, by the form's index.
const RETURN_IN_LANE: [fn(*mut LaneContext, Registers, Value) -> Option<Resumed>;
    crate::dispatch_fast::protocol_misses::returns::LEAF_FORMS as usize] = [
    return_record_in_lane::<0>,
    return_record_in_lane::<1>,
    return_record_in_lane::<2>,
    return_record_in_lane::<3>,
    return_record_in_lane::<4>,
];

impl<const ACC: u8> LaneFrame<ACC> {
}
