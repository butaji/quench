//! Protocol misses of native, applied, spread and array calls (`protocol_family::NATIVE_CALL`).

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// `native_call_miss`: a `Call` record whose callee is a native.
pub(crate) const NATIVE: u8 = 0;
/// A `CallArray` record (the general step).
pub(crate) const CALL_ARRAY: u8 = 1;
/// A `CallSpread` record (the general step).
pub(crate) const CALL_SPREAD: u8 = 2;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::NATIVE_CALL | parameters })`).
pub(crate) const fn native_call_miss_of(parameters: u8) -> Handler {
    match parameters {
        NATIVE => native_call_miss as Handler,
        _ => general_step_in_lane,
    }
}
