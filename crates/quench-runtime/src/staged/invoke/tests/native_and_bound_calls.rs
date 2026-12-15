//! Staged invocation tests: native and bound calls.

use crate::bytecode::Atom;
use super::*;

#[test]
fn a_native_is_entered_with_the_callers_window_after_the_lane_links_unless_it_runs_beside() {
    for beside in [false, true] {
        let mut probe = invoke_frame(native(beside, None));
        probe.registers[..4].copy_from_slice(&[IDENTITY, Value::integer(1).to_bits(), 10, 20]);
        assert_eq!(
            call(&mut probe, site(Receiver::Register(1))),
            Some(Value::integer(55).to_bits()),
            "the native's value"
        );
        assert_eq!(
            probe.natives,
            [(
                NativeId { beside, ..NATIVE },
                Value::integer(1).to_bits(),
                vec![10, 20]
            )],
            "the window as it lies"
        );
        assert_eq!(
            (probe.linked, probe.settled, probe.helper),
            (!beside, Some(Value::integer(55).to_bits()), None)
        );
    }
}

#[test]
fn a_natives_listed_arguments_and_bound_prefix_are_gathered_into_the_room() {
    let bound = Bound {
        this: Value::integer(9).to_bits(),
        arguments: WordList { start: 0, count: 1 },
    };
    let mut probe = invoke_frame(native(true, Some(bound)));
    (probe.hooks.constants, probe.hooks.call_records, probe.hooks.method) = (vec![7], Some(vec![9, 6, 3]), Some(IDENTITY));
    probe.registers[..7].copy_from_slice(&[0, Value::integer(1).to_bits(), 0, 20, 0, 0, 30]);
    let site = Invocation {
        callee: Callee::Method { atom: Atom::from_raw(8), site: 2 },
        arguments: Arguments::List(RegisterList { start: 1, count: 2 }),
        ..site(Receiver::Register(1))
    };
    assert_eq!(call(&mut probe, site), Some(Value::integer(55).to_bits()));
    assert_eq!(
        probe.natives,
        [(
            NativeId {
                beside: true,
                ..NATIVE
            },
            Value::integer(9).to_bits(),
            vec![7, 30, 20]
        )],
        "the bound this and the prefix, then registers 6 and 3"
    );
}

#[test]
fn a_bound_function_enters_its_target_with_its_this_and_its_arguments_before_the_calls() {
    let bound = Bound {
        this: Value::UNDEFINED.to_bits(),
        arguments: WordList { start: 0, count: 2 },
    };
    let target = DirectPlan {
        kind: CalleeKind::Script,
        identity: Identity::Folded(IDENTITY),
        sloppy: Some(GLOBAL),
        registers: 5,
        returned: RETURNED,
        bound: Some(bound),
    };
    let mut probe = invoke_frame(CallEntry::Direct(target));
    probe.hooks.constants = vec![4, 5];
    probe.registers[..4].copy_from_slice(&[0, 0, 10, 20]);
    assert_eq!(
        call(&mut probe, site(Receiver::Register(1))),
        Some(GLOBAL),
        "the target is sloppy, so the bound undefined is the global"
    );
    assert_eq!(
        probe.stack[..5],
        [4, 5, 10, 20, Value::UNDEFINED.to_bits()],
        "the prefix, the arguments, then undefined"
    );
    let mut construct = invoke_frame(CallEntry::Direct(DirectPlan {
        kind: CalleeKind::Class,
        ..target
    }));
    assert_eq!(
        call(&mut construct, site(Receiver::Allocated)),
        Some(0),
        "a construction through a bound function is the VM's"
    );
    assert_eq!(construct.helper, Some(1));
}
