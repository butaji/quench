//! Keyed base bodies: where a base body is published (its view's generic body or its keyed body for the argument facts its
//! callers prove), and the keyed callees and demands its plans made, which its caller's view adopts once it publishes.

use super::*;
use crate::compiled::base_region::arg_facts::ArgFacts;
use crate::compiled::base_region::keyed_calls::KeyedCalls;
use crate::compiled::entry_cell::EntryCell;
use crate::compiled_ext_traits::*;
use quench_runtime::jit_mode::Tier;
use quench_runtime::vm::engine_types::KeyedBody;
use quench_runtime::vm::tier_machine::{self, TierEvent, TierState};
use std::rc::Rc;

/// Where a published base body goes: the view's generic body, or its keyed body for the argument facts `key` its
/// callers prove (`LaneView::publish_keyed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Generic,
    Keyed(ArgFacts),
}

impl Slot {
    pub(super) fn of(key: ArgFacts) -> Self {
        if key == ArgFacts::UNKNOWN {
            Self::Generic
        } else {
            Self::Keyed(key)
        }
    }
}

/// Publishes `method` as the keyed body of `key` on `view`. The body is boxed before it publishes, since the retirement
/// hooks hold its cell's fields' addresses; the keyed body it replaces is withdrawn and kept (`keyed_retired`).
pub(super) fn publish_keyed(
    view: &crate::compiled::lane_interface::LaneView,
    key: ArgFacts,
    method: Rc<PublishedLaneMethod>,
) -> bool {
    let body = Box::new(KeyedBody {
        key,
        cell: EntryCell::new(),
        method: method.clone(),
    });
    if tier_machine::publish(&body.cell, TierState::Compiling, Tier::Base, &method).is_none() {
        return false;
    }
    if let Some(previous) = view.keyed.replace(Some(body)) {
        tier_machine::withdraw(&previous.cell, TierState::BJit, TierEvent::Demote);
        view.keyed_retired.borrow_mut().push(previous);
    }
    true
}

/// Adopts the keyed callees a published body's plans chose into its caller's view, which keeps them with the body, and
/// the demands those plans left: each demanded callee view records the caller, whose plan re-plans once its keyed body
/// publishes (`LaneView::demand_keyed`).
pub(super) fn adopt_keyed(caller: &crate::compiled::lane_interface::LaneView, keyed: KeyedCalls) {
    caller.keyed_calls.borrow_mut().extend(keyed.callees.into_inner());
    for (callee, key) in keyed.demands.into_inner() {
        // SAFETY: a demanded callee's view outlives the plan that named it (`DirectCallee::target`).
        unsafe { &*callee }.demand_keyed(key, std::ptr::from_ref(caller));
    }
}
