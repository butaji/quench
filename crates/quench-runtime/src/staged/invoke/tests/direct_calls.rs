//! Staged invocation tests: direct calls.

use super::*;

#[test]
fn a_frame_without_a_direct_entry_takes_the_vm_call() {
    let mut probe = invoke_frame(CallEntry::Helper);
    assert_eq!(call(&mut probe, site(Receiver::Register(1))), Some(0));
    assert_eq!(
        (probe.helper, probe.settled, probe.entered.len()),
        (Some(1), None, 0)
    );
}

#[test]
fn a_direct_call_admits_binds_fills_enters_and_settles_in_order() {
    let mut probe = invoke_frame(plan(CalleeKind::Script, Some(GLOBAL)));
    let receiver = Value::UNDEFINED.to_bits();
    probe.registers[..5].copy_from_slice(&[IDENTITY, receiver, 10, 20, 0]);
    assert_eq!(
        call(&mut probe, site(Receiver::Register(1))),
        Some(GLOBAL),
        "a sloppy callee binds the global for undefined"
    );
    assert_eq!(
        probe.entered,
        [10, 20, Value::UNDEFINED.to_bits()],
        "the window takes the arguments then undefined"
    );
    assert_eq!((probe.settled, probe.helper), (Some(GLOBAL), None));
}

#[test]
fn a_construction_yields_the_receiver_its_plan_allocated() {
    let mut probe = invoke_frame(plan(CalleeKind::Class, None));
    probe.registers[..4].copy_from_slice(&[IDENTITY, 0, 5, 6]);
    assert_eq!(
        call(&mut probe, site(Receiver::Allocated)),
        Some(Value::integer(77).to_bits())
    );
    assert_eq!(probe.entered[..2], [5, 6]);
}

#[test]
fn a_callee_that_is_not_the_bound_one_takes_the_vm_call() {
    let mut probe = invoke_frame(plan(CalleeKind::Script, None));
    probe.registers[0] = IDENTITY + 1;
    assert_eq!(call(&mut probe, site(Receiver::Register(1))), Some(0));
    assert_eq!(
        (probe.helper, probe.entered.len()),
        (Some(1), 0),
        "nothing entered"
    );
}

#[test]
fn a_sloppy_callee_leaves_a_primitive_receiver_to_the_host() {
    let mut probe = invoke_frame(plan(CalleeKind::Script, Some(GLOBAL)));
    probe.registers[..2].copy_from_slice(&[IDENTITY, Value::integer(5).to_bits()]);
    assert_eq!(call(&mut probe, site(Receiver::Register(1))), Some(0));
    assert_eq!(probe.helper, Some(1));
}

/// A forwarding call and a returning one differ from a call in what their tier does with the
/// result, not in the rows: the same window is entered and the same value completes.
#[test]
fn a_forwarding_or_returning_call_runs_the_rows_of_a_call() {
    for form in [
        Invocation {
            forwards: true,
            ..site(Receiver::Register(1))
        },
        Invocation {
            returns: true,
            ..site(Receiver::Register(1))
        },
    ] {
        let mut probe = invoke_frame(plan(CalleeKind::Script, None));
        probe.registers[..5].copy_from_slice(&[IDENTITY, Value::integer(1).to_bits(), 10, 20, 0]);
        assert_eq!(
            call(&mut probe, form),
            Some(Value::integer(1).to_bits()),
            "{form:?}"
        );
        assert_eq!(probe.entered[..2], [10, 20]);
        assert_eq!(probe.settled, Some(Value::integer(1).to_bits()));
    }
}

#[test]
fn a_return_completes_with_the_register_value() {
    let mut probe = invoke_frame(CallEntry::Helper);
    probe.registers[3] = 42;
    let step = ret(&mut Concrete::new(std::ptr::null()), &mut probe, 3);
    assert!(matches!(step, Step::Control(Edge::Target)));
    assert_eq!(probe.returned, Some(42));
}

#[test]
fn a_known_call_reads_and_checks_no_callee_and_binds_undefined() {
    let mut probe = invoke_frame(folded(Some(GLOBAL)));
    probe.registers[..4].copy_from_slice(&[0xdead, 0, 10, 20]);
    let known = Invocation {
        callee: Callee::Known(3),
        receiver: Receiver::Undefined,
        ..site(Receiver::Undefined)
    };
    assert_eq!(
        call(&mut probe, known),
        Some(GLOBAL),
        "a sloppy callee binds the global for the known call's undefined"
    );
    assert_eq!(probe.entered[..2], [10, 20]);
    assert_eq!(probe.helper, None, "no identity guard, so none can fail");
}

#[test]
fn a_callee_folded_under_a_dependency_is_not_read_per_call() {
    let mut probe = invoke_frame(folded(None));
    probe.registers[..4].copy_from_slice(&[IDENTITY + 1, Value::integer(1).to_bits(), 10, 20]);
    assert_eq!(
        call(&mut probe, site(Receiver::Register(1))),
        Some(Value::integer(1).to_bits())
    );
    assert_eq!(
        (probe.entered[..2].to_vec(), probe.helper),
        (vec![10, 20], None)
    );
}

#[test]
fn a_method_call_loads_its_method_from_the_receiver_and_passes_its_listed_registers() {
    let mut probe = invoke_frame(plan(CalleeKind::Script, None));
    probe.hooks.method = Some(IDENTITY);
    probe.hooks.call_records = Some(vec![9, 6, 3]);
    probe.registers[..7].copy_from_slice(&[0, Value::integer(1).to_bits(), 0, 0, 0, 0, 30]);
    probe.registers[3] = 20;
    assert_eq!(
        call(&mut probe, listed(Receiver::Register(1))),
        Some(Value::integer(1).to_bits()),
        "the receiver is this"
    );
    assert_eq!(probe.loaded, Some((Value::integer(1).to_bits(), 8, 2)));
    assert_eq!(
        probe.entered,
        [30, 20, Value::UNDEFINED.to_bits()],
        "registers 6 and 3, not consecutive"
    );
}

#[test]
fn a_method_that_is_not_the_planned_one_or_a_list_the_frame_lacks_takes_the_vm_call() {
    let mut probe = invoke_frame(plan(CalleeKind::Script, None));
    probe.hooks.method = Some(IDENTITY + 1);
    probe.hooks.call_records = Some(vec![9, 6, 3]);
    assert_eq!(call(&mut probe, listed(Receiver::Register(1))), Some(0));
    assert_eq!((probe.helper, probe.entered.len()), (Some(1), 0));
    let mut bare = invoke_frame(plan(CalleeKind::Script, None));
    bare.hooks.method = Some(IDENTITY);
    assert_eq!(
        call(&mut bare, listed(Receiver::Register(1))),
        Some(0),
        "no call records"
    );
    assert_eq!(bare.helper, Some(1));
}

#[test]
fn a_this_method_call_binds_this_or_the_field_its_path_reads() {
    let this = Value::integer(5).to_bits();
    let mut probe = invoke_frame(plan(CalleeKind::Script, None));
    (probe.hooks.method, probe.hooks.call_records, probe.hooks.this, probe.hooks.field) =
        (Some(IDENTITY), Some(vec![0, 6, 3]), Some(this), Some(77));
    assert_eq!(
        call(&mut probe, listed(Receiver::This { path: None })),
        Some(this)
    );
    assert_eq!(probe.loaded.map(|loaded| loaded.0), Some(this));
    assert_eq!(
        call(
            &mut probe,
            listed(Receiver::This {
                path: Some((11, 6))
            })
        ),
        Some(77),
        "the field of this is the receiver"
    );
    assert_eq!(probe.loaded.map(|loaded| loaded.0), Some(77));
    probe.hooks.this = Some(Value::DELETED.to_bits());
    probe.helper = None;
    assert_eq!(
        call(&mut probe, listed(Receiver::This { path: None })),
        Some(0),
        "an unbound this leaves"
    );
    assert_eq!(probe.helper, Some(1));
}

#[test]
fn a_native_that_left_or_a_construction_of_one_takes_the_vm_call() {
    let mut probe = invoke_frame(native(false, None));
    probe.registers[..2].copy_from_slice(&[IDENTITY, Value::integer(1).to_bits()]);
    probe.hooks.native_status = Some(RETURNED + 1);
    assert_eq!(call(&mut probe, site(Receiver::Register(1))), Some(0));
    assert_eq!(
        (probe.settled, probe.helper),
        (None, Some(1)),
        "a status other than returned defines no result"
    );
    let mut construct = invoke_frame(native(false, None));
    construct.registers[0] = IDENTITY;
    assert_eq!(call(&mut construct, site(Receiver::Allocated)), Some(0));
    assert_eq!(
        (construct.natives.len(), construct.helper),
        (0, Some(1)),
        "a construction is the VM's"
    );
}

#[test]
fn a_call_planned_inline_keeps_its_direct_entry_where_the_unit_did_not_splice_it() {
    let plan = DirectPlan {
        kind: CalleeKind::Script,
        identity: Identity::Folded(IDENTITY),
        sloppy: None,
        registers: 3,
        returned: RETURNED,
        bound: None,
    };
    let mut declined = invoke_frame(CallEntry::Inline(plan));
    declined.registers[..4].copy_from_slice(&[0, Value::integer(1).to_bits(), 10, 20]);
    assert_eq!(
        call(&mut declined, site(Receiver::Register(1))),
        Some(Value::integer(1).to_bits())
    );
    assert_eq!(declined.entered[..2], [10, 20]);
}
