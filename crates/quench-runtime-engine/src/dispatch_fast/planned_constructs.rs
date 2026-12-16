//! dispatch_fast: planned constructions, the staged construction (`step_planned_construct_of`) a
//! callee's plan makes without resolving its call target: a quick plan, any plan, or a returned one.
#![allow(unused_imports)]
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_construct::{ConstructGate, PlannedConstruct};

/// The construction at a site into a register (`planned_construct_miss`), at its quick plan
/// (`planned_inline_quick_in_lane`) or, admitted already, at any plan (`planned_construct_full_in_lane`).
/// Its completion stores the receiver.
pub(super) struct LanePlannedConstruct<const FULL: bool> {
    pub(super) cx: *mut LaneContext,
    pub(super) r: Registers,
    pub(super) i: *const LaneInstruction,
}

/// A returned construction (`planned_construct_returned_miss`): the receiver completes the activation
/// that returns it, where the frame's own construct finishes (`finishes_construction_in_lane`).
pub(super) struct LaneReturnedConstruct {
    pub(super) cx: *mut LaneContext,
    pub(super) r: Registers,
    pub(super) ip: Ip,
}

/// The lane's construct admission (`ConstructGate`): its run's script calls and constructions, and no
/// construction pending.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn lane_construct_gate(cx: *mut LaneContext) -> ConstructGate<u64> {
    // SAFETY: the running lane's context.
    let (calls, constructs) = unsafe { (hosts_script_calls_in_lane(cx), (*cx).script_constructs) };
    let pending = unsafe { vm(cx) }.call.construct_target.is_some();
    ConstructGate {
        calls: u64::from(calls),
        constructs: u64::from(constructs),
        pending: u64::from(pending),
    }
}

impl<const FULL: bool> PlannedConstruct<Concrete<Arenas>> for LanePlannedConstruct<FULL> {
    type Out = ();
    type Declined = ();

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn gate(&mut self, _stage: &mut Concrete<Arenas>) -> Option<ConstructGate<u64>> {
        (!FULL).then(|| lane_construct_gate(self.cx))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn receiver(&mut self, _stage: &mut Concrete<Arenas>) -> Result<u64, ()> {
        let (vm, i) = (unsafe { vm(self.cx) }, unsafe { &*self.i });
        let planned = if FULL {
            planned_construction_in_lane(vm, self.r.get(Register::from_raw(i.b)), self.r, i)
        } else {
            planned_inline_quick_in_lane(vm, self.r.get(Register::from_raw(i.b)), self.r, i)
        };
        planned.map(Value::to_bits).ok_or(())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn finish(&mut self, _stage: &mut Concrete<Arenas>, this: u64) {
        // Allocating the receiver can make a collection due.
        note_allocation(unsafe { vm(self.cx) });
        self.r.set(Register::from_raw(unsafe { (*self.i).a }), Value::from_bits(this));
    }
}

impl PlannedConstruct<Concrete<Arenas>> for LaneReturnedConstruct {
    type Out = Resumed;
    type Declined = ();

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn gate(&mut self, _stage: &mut Concrete<Arenas>) -> Option<ConstructGate<u64>> {
        Some(lane_construct_gate(self.cx))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn receiver(&mut self, _stage: &mut Concrete<Arenas>) -> Result<u64, ()> {
        // SAFETY: `ip` is a record of the running view.
        let i = unsafe { &*self.ip };
        let vm = unsafe { vm(self.cx) };
        let planned = finishes_construction_in_lane(self.cx, i)
            .then(|| planned_construction_in_lane(vm, self.r.get(Register::from_raw(i.b)), self.r, i));
        planned.flatten().map(Value::to_bits).ok_or(())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn finish(&mut self, _stage: &mut Concrete<Arenas>, this: u64) -> Resumed {
        // Allocating the receiver can make a collection due.
        note_allocation(unsafe { vm(self.cx) });
        return_constructed_in_lane(self.cx, self.ip, Value::from_bits(this))
    }
}
