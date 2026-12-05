//! The receivers of a loop's inlined calls the loop itself writes, read right before the
//! callee's read (`inline_region`).

use super::{FieldPath, FieldReceiver, Register, RegisterSet, WideInstruction};
#[allow(unused_imports)]
use crate::ext_traits::*;
use std::collections::BTreeMap;

/// The registers whose every definition in `instructions` reads one depth-0 capture slot,
/// none live at the header: each holds that slot's value at every read, rooted at the slot
/// (`FieldReceiver::Capture`). A region stores no capture, so the value is its entry's.
pub(crate) fn captured(
    instructions: &[WideInstruction],
    header_live: RegisterSet,
) -> BTreeMap<Register, FieldPath> {
    let mut slots = BTreeMap::<Register, Option<u16>>::new();
    for instruction in instructions {
        let Some(register) = instruction.defined_register() else {
            continue;
        };
        let slot = depth_zero_capture_slot(instruction);
        slots
            .entry(register)
            .and_modify(|held| {
                if *held != slot {
                    *held = None
                }
            })
            .or_insert(slot);
    }
    slots
        .into_iter()
        .filter(|(register, _)| {
            !quench_runtime::compile::liveness::register_in(header_live, usize::from(*register))
        })
        .filter_map(|(register, slot)| {
            Some((
                register,
                FieldPath {
                    root: FieldReceiver::Capture(slot?),
                    steps: Vec::new(),
                },
            ))
        })
        .collect()
}

/// The capture slot of `instruction` when it loads or stores a depth-0 capture into a result
/// with no flags; `None` for any other instruction.
fn depth_zero_capture_slot(instruction: &WideInstruction) -> Option<u16> {
    let captures = matches!(
        crate::compiled::decoded(instruction),
        Some(
            quench_runtime::staged::Operation::LoadCapture { .. }
                | quench_runtime::staged::Operation::StoreCapture { .. }
        )
    );
    (captures && instruction.capture_depth() == 0 && instruction.result_flags() == 0)
        .then(|| instruction.capture_slot())
}

#[quench_macros::ext(FieldReceiverOps1)]
impl FieldReceiver {}
