//! The keyed direct callees a body's plans choose. A call whose proofs guarantee an argument key calls the callee's keyed
//! body (`LaneView::keyed`) by its entry, through a `DirectCallee` of its own; where no keyed body is published yet, the
//! call keeps the generic callee and records the demand for the keyed body (`LaneView::demand_keyed`).

use super::super::{DirectCallee, LaneMethod, PublishedLaneMethod};
use crate::compiled::lane_method_facts::*;
use super::arg_facts::ArgFacts;
use super::call_plan::DirectFacts;
use crate::compiled::lane_interface::LaneView;
use std::cell::RefCell;
use std::rc::Rc;

/// What a body's plans chose beyond its generic callees: the keyed direct callees its rows call by entries, and the
/// demands (callee view, key) its generic callees left unserved. Both are read once the body publishes.
#[derive(Default)]
pub struct KeyedCalls {
    pub callees: RefCell<Vec<Box<DirectCallee>>>,
    pub demands: RefCell<Vec<(*const LaneView, ArgFacts)>>,
}

/// The callees a call with argument key `key` plans its direct rows on: each generic callee `generic` replaced by the
/// callee's keyed body where one is published for `key`, else the generic one, with the demand recorded.
pub fn choose(keyed: &KeyedCalls, generic: &[DirectFacts], key: ArgFacts) -> Vec<DirectFacts> {
    if key == ArgFacts::UNKNOWN {
        return generic.to_vec();
    }
    generic
        .iter()
        .map(|facts| keyed_facts(keyed, facts, key).unwrap_or(*facts))
        .collect()
}

/// The keyed published body of `view` for `key`: its cell's address, method and body, where its body calls only
/// natively (the same condition a generic callee's pinned body meets).
fn keyed_parts(view: &LaneView, key: ArgFacts) -> Option<(usize, Rc<PublishedLaneMethod>, Rc<LaneMethod>)> {
    let keyed = view.keyed.borrow();
    let body = keyed.as_deref().filter(|body| body.key == key)?;
    let lane = body.method.lease().filter(|lane| lane.calls_only_natively())?;
    Some((std::ptr::from_ref(&body.cell).addr(), body.method.clone(), lane))
}

/// The facts of the keyed direct callee of `facts` for `key`, its `DirectCallee` owned by `keyed`; the generic `facts`'
/// callee is recorded as demanding its keyed body where none is published.
fn keyed_facts(keyed: &KeyedCalls, facts: &DirectFacts, key: ArgFacts) -> Option<DirectFacts> {
    if facts.descriptor == 0 {
        return None;
    }
    // SAFETY: a nonzero descriptor is the address of the generic `DirectCallee` the body owns (`DirectFacts::of`), which
    // lives as long as the plans that read it.
    let generic = unsafe { &*(facts.descriptor as *const DirectCallee) };
    let view = generic.target.view;
    // SAFETY: a target's view outlives its program (`admitted_callee`).
    let Some((cell, method, body)) = keyed_parts(unsafe { &*view }, key) else {
        keyed.demands.borrow_mut().push((view, key));
        return None;
    };
    let callee = Box::new(DirectCallee {
        method: Some(method),
        body: Some(body),
        cell,
        ..generic.clone()
    });
    // SAFETY: the box's contents keep their address for as long as it is owned, and the body owns it (`KeyedCalls::callees`).
    let planned = unsafe { DirectFacts::of(&callee, facts.held) };
    keyed.callees.borrow_mut().push(callee);
    Some(planned)
}
