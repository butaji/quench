use crate::bytecode::{Atom, Register};
use super::*;
use crate::Value;
use crate::staged::test_frame::{Hooks, Ret, TestFrame};
use crate::staged::{Bound, Callee, Concrete, Edge, Identity, Receiver};
use crate::staged::test_frame::RETURNED;
mod direct_calls;
mod native_and_bound_calls;

const RECEIVER: Receiver = Receiver::Register(Register::from_raw(1));

pub(super) const IDENTITY: u64 = 0x1000;
pub(super) const GLOBAL: u64 = 0x2000;

/// A frame over plain memory whose call callouts are on: a register file, one stack of words, the
/// activation's `this` and method records, and a callee that returns what the call entered it with.
pub(super) fn invoke_frame(entry: CallEntry) -> TestFrame<'static> {
    TestFrame::with(
        vec![0; 8],
        Hooks {
            calls: true,
            entry: Some(entry),
            ret: Ret::Leaves(Edge::Target),
            fixed_branch: Some(Edge::Following),
            ..Default::default()
        },
    )
}

pub(super) fn plan(kind: CalleeKind, sloppy: Option<u64>) -> CallEntry {
    CallEntry::Direct(DirectPlan {
        kind,
        identity: Identity::Guarded(IDENTITY),
        sloppy,
        registers: 3,
        returned: RETURNED,
        bound: None,
    })
}

pub(super) fn site(receiver: Receiver) -> Invocation {
    Invocation {
        callee: Callee::Register(Register::from_raw(0)),
        receiver,
        arguments: Arguments::Window { first: Register::from_raw(2), count: 2 },
        result: Register::from_raw(7),
        returns: false,
        forwards: false,
    }
}

pub(super) fn call(probe: &mut TestFrame<'_>, site: Invocation) -> Option<u64> {
    match invoke(&mut Concrete::new(std::ptr::null()), probe, (), site) {
        Step::Value(word) => Some(word),
        _ => None,
    }
}

fn folded(sloppy: Option<u64>) -> CallEntry {
    CallEntry::Direct(DirectPlan {
        kind: CalleeKind::Script,
        identity: Identity::Folded(IDENTITY),
        sloppy,
        registers: 3,
        returned: RETURNED,
        bound: None,
    })
}

pub fn listed(receiver: Receiver) -> Invocation {
    Invocation {
        callee: Callee::Method { atom: Atom::from_raw(8), site: 2 },
        receiver,
        arguments: Arguments::List(RegisterList { start: 1, count: 2 }),
        ..site(receiver)
    }
}

const NATIVE: NativeId = NativeId {
    index: 5,
    beside: false,
};

fn native(beside: bool, bound: Option<Bound>) -> CallEntry {
    CallEntry::Direct(DirectPlan {
        kind: CalleeKind::Native(NativeId { beside, ..NATIVE }),
        identity: Identity::Guarded(IDENTITY),
        sloppy: None,
        registers: 0,
        returned: RETURNED,
        bound,
    })
}
