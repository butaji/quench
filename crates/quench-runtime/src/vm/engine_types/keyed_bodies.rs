//! Keyed lane bodies: a function's body compiled for the argument facts its callers prove (`ArgFacts`), published
//! beside its generic body (`compiled::base_body::lane_methods::keyed`). A caller whose plan proves the key calls it by
//! its entry, so the entry drops the tests the key guarantees and nothing at run time checks the key.

use super::*;
use quench_facts::call_facts::ArgFacts;

/// A body compiled for one key, with its own entry cell published through the tier machine as the generic body's is.
/// Its entry drops the argument tests the key guarantees (`link::entry`).
pub struct KeyedBody {
    pub key: ArgFacts,
    pub cell: EntryCell,
    pub method: std::rc::Rc<PublishedLaneMethod>,
}

/// A caller's demand for the keyed body of `key` on a view: its plan called the view's function with arguments the key
/// describes, and found no such body. The caller re-plans once the keyed body publishes (`respecialize`).
#[derive(Clone, Copy)]
pub struct KeyedDemand {
    pub key: ArgFacts,
    pub caller: *const LaneView,
}

impl LaneView {
    /// Records `caller`'s demand for the keyed body of `key`, unless the demand is already held.
    pub fn demand_keyed(&self, key: ArgFacts, caller: *const LaneView) {
        let mut demands = self.keyed_demands.borrow_mut();
        if !demands
            .iter()
            .any(|demand| demand.key == key && std::ptr::eq(demand.caller, caller))
        {
            demands.push(KeyedDemand { key, caller });
        }
    }

    /// Takes the demands the view holds, for its next specialization to serve (`serve_keyed_demands`).
    pub fn take_keyed_demands(&self) -> Vec<KeyedDemand> {
        std::mem::take(&mut *self.keyed_demands.borrow_mut())
    }
}
