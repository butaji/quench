//! The typed outcome of a call resolution, and `finish_row!`, the one place that acts on it.
//!
//! Each call-miss handler (`script_call_prove_miss`, `script_call_full_miss`,
//! `script_call_settles_miss`, `script_call_leaf_prove_miss`, `script_call_cross_miss`,
//! `native_call_miss`, `script_construct_miss`) is a resolution and a finish:
//!
//! ```text
//! script_handler! { fn script_call_full_miss<>(cx, r, ip, i, view) {
//!     finish_row!(cx, r, ip, i, Carried::script_in(cx, view),
//!                  resolve_script_call_full_miss(cx, r, ip, i, view));
//! } }
//! ```
//!
//! A resolution performs, in the handler's own order, the effects that precede the transfer it
//! decides: target links, entry proofs, the `requicken` of an activation path that enters in place,
//! and that activation itself. It transfers no control. Every transfer is a `RowOutcome`, which
//! `finish_row!` performs as the handler's last step.

use super::*;
use super::proof::Why;

mod construct;
mod cross_and_native;
mod returns;
mod operators;
mod loops;
mod script_calls;

pub(crate) use construct::resolve_script_construct_miss;
pub(crate) use returns::resolve_returning_miss;
pub(crate) use cross_and_native::{resolve_host_leaf_call, resolve_native_call_miss, resolve_script_call_cross_miss};
pub(crate) use operators::resolve_operator_row_full;
pub(crate) use loops::resolve_loop_jump_miss;
pub(crate) use script_calls::{
    resolve_script_call_full_miss, resolve_script_call_leaf_prove_miss,
    resolve_script_call_prove_miss, resolve_script_call_settles_miss,
};

/// Where a requicken's record goes once its new row is set: to the sibling row.
#[derive(Clone, Copy)]
pub(crate) enum Then {
    Sibling(LaneRow),
}

/// What a handler's resolution decided. `finish_row!` performs it.
pub(crate) enum RowOutcome {
    /// Dispatch `LaneRow` as a sibling, carrying the view the handler names.
    Sibling(LaneRow),
    /// Set the record to the row by the rule, then continue as `Then` says.
    Requicken(LaneRow, Why, Then),
    /// Return this record from the handler: a frame call's record (`script_call_frame_in_lane`),
    /// or the frame that returns a construction (`frame_return`).
    Frame(Ip),
    /// Leave the lane for this reason (`exit`).
    Exit(LaneExit),
    /// The call's value: written to the record's result register and continued, or, where the
    /// call returns, the completion of its caller (`lane_return_value!`).
    Next(Value),
    /// The resumption an activation or a native's completion made (`resume!`).
    Resume(Resumed),
    /// Continue at this record of these registers with this carried state (`next!`).
    Continue(Registers, Ip, Carried),
}

/// The handler's final step: performs `$outcome` for the record `$ip` of registers `$r`, instruction
/// `$i`, completing a returning record as leaf form `$leaf` (`NOT_LEAF` when left out). `$carried` is the view a sibling or a `Next` carries, as the handler names it
/// (`Carried::script_in(cx, view)` or `Carried::script(cx)`). Expands to a `return`, so it ends the handler.
macro_rules! finish_row {
    ($cx:ident, $r:ident, $ip:ident, $i:ident, $carried:expr, $outcome:expr) => {
        finish_row!($cx, $r, $ip, $i, $carried, $outcome, NOT_LEAF)
    };
    ($cx:ident, $r:ident, $ip:ident, $i:ident, $carried:expr, $outcome:expr, $leaf:expr) => {
        match $outcome {
            $crate::dispatch_fast::row_outcome::RowOutcome::Sibling(row) => sibling!(row.dispatch(), $r, $ip, $carried),
            $crate::dispatch_fast::row_outcome::RowOutcome::Requicken(row, why, then) => {
                requicken($cx, $ip, row, why);
                match then {
                    $crate::dispatch_fast::row_outcome::Then::Sibling(after) => sibling!(after.dispatch(), $r, $ip, $carried),
                }
            }
            $crate::dispatch_fast::row_outcome::RowOutcome::Frame(frame) => return frame,
            $crate::dispatch_fast::row_outcome::RowOutcome::Exit(reason) => return exit($cx, reason),
            $crate::dispatch_fast::row_outcome::RowOutcome::Next(value) => {
                if !$i.returns_from_frame() {
                    $r.set(quench_runtime::bytecode::Register::from_raw($i.a), value);
                    next!($cx, $r, following($ip), $carried);
                }
                lane_return_value!($cx, $ip, value, $leaf)
            }
            $crate::dispatch_fast::row_outcome::RowOutcome::Resume(resumed) => resume!($cx, resumed),
            $crate::dispatch_fast::row_outcome::RowOutcome::Continue(registers, at, carried) => next!($cx, registers, at, carried),
        }
    };
}
