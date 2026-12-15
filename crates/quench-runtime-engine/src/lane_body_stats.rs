//! A lane view's lane-body counters, kept under `QUENCH_TRACE=js-jit`.

use crate::ext_traits::*;

pub(crate) use quench_runtime::vm::engine_types::LaneBodyStats;

/// Why a lane body's call or construction helper answered `LANE_CALL_MISSED`, which leaves the
/// body at the call: one variant per refusal site in `body_call_helper`, `body_construct_helper` and
/// `body_native_call_in_lane`, named `site:reason` (`MISS_NAMES`).
pub(crate) use quench_runtime::vm::engine_types::{MISS_NAMES, Miss};

/// Counts a miss for `reason` in the VM's tier events and answers the helper's miss.
#[cold]
#[unsafe(export_name = "quench_lane_miss")]
pub(crate) fn miss(vm: &quench_runtime::vm::Vm, reason: Miss) -> u64 {
    vm.programs.tier_events().record_miss(reason);
    decline(MISS_NAMES[reason as usize]);
    crate::compiled::LANE_CALL_MISSED
}
const _: [fn(&quench_runtime::vm::Vm, Miss) -> u64; 2] = [miss, crate::compiled::lane_interface::miss];

thread_local! { static DECLINE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") }; }

/// Names why the decision in progress declines a body, which the view's `LaneBody::Declined`
/// keeps for the diagnostics report (`QUENCH_LANE_STATE`).
pub(crate) fn decline(reason: &'static str) {
    DECLINE.with(|cell| {
        if cell.get().is_empty() {
            cell.set(reason)
        }
    });
}

/// The last `decline` reason, cleared.
pub(crate) fn take_decline() -> &'static str {
    DECLINE.with(|cell| cell.replace(""))
}

