//! Staged property tests: host plans.

use super::*;

#[test]
fn host_plans_and_callouts_reach_the_frame_and_a_declining_frame_leaves() {
    let lookup = FieldLookup::Atom {
        atom: 1,
        base: FieldBase::register(1),
        cache_site: 2,
    };
    let cases: [(Operation<u64, ()>, &str); 6] = [
        (
            Operation::GetField {
                base: FieldBase::register(1),
                lookup,
                destination: 0,
            },
            "field_get_host",
        ),
        (
            Operation::FieldGetHost {
                object: 0,
                atom: 1,
                site: 2,
            },
            "field_get_host",
        ),
        (
            Operation::FieldAdd {
                object: 0,
                atom: 1,
                site: 2,
                value: 5,
            },
            "field_add",
        ),
        (
            Operation::Delete {
                destination: 0,
                base: 1,
                key: 2,
                strict: true,
            },
            "delete_strict",
        ),
        (
            Operation::Delete {
                destination: 0,
                base: 1,
                key: 2,
                strict: false,
            },
            "delete",
        ),
        (
            Operation::IndexGetHost { base: 0, key: 1 },
            "index_get_host",
        ),
    ];
    for (operation, name) in cases {
        let (word, log) = run(true, operation);
        assert!(word.is_some(), "{name} answers");
        assert_eq!(log, [name]);
        assert_eq!(
            run(false, operation).0,
            None,
            "{name} declined leaves to the host path"
        );
    }
}

#[test]
fn the_property_instructions_decode_to_their_operations() {
    use crate::bytecode::{Op, WideInstruction};
    let decode = |instruction| {
        Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::EMPTY)
    };
    let get = decode(WideInstruction::new(Op::GetField, 1, 2, 3, 4))
        .expect("a register-based read decodes");
    assert!(
        matches!(get, Operation::GetField { base, lookup: FieldLookup::Atom { atom: 4, cache_site: 3, .. }, .. } if base == FieldBase::register(2))
    );
    let set = decode(WideInstruction::new(Op::SetField, 1, 2, 3, 9)).expect("a store decodes");
    assert!(matches!(
        set,
        Operation::SetField {
            value: 1,
            base: Some(2),
            atom: 9,
            site: 3,
            ..
        }
    ));
    let this = decode(WideInstruction::new(Op::SetThisField, 1, 0, 3, 9))
        .expect("a store to this decodes");
    assert!(matches!(this, Operation::SetField { base: None, .. }));
    let delete = decode(WideInstruction::new(Op::Delete, 1, 2, 3, 1)).expect("delete decodes");
    assert!(matches!(
        delete,
        Operation::Delete {
            destination: 1,
            base: 2,
            key: 3,
            strict: true
        }
    ));
    let has = decode(WideInstruction::new(
        Op::Binary,
        1,
        Operand(2).0,
        Operand(3).0,
        crate::vm::operations::binary_operator::In,
    ))
    .expect("`in` of registers decodes");
    assert!(
        matches!(has, Operation::Binary { left, right, .. } if left == Operand::register(2) && right == Operand::register(3)),
        "`in` is the VM's Binary call-out row"
    );
}

#[test]
fn bound_and_entry_plans_reach_their_frame_callouts_and_a_bound_join_completes_what_no_arm_takes() {
    let mut heap = heap_of(1);
    let (object, shape) = object_of(&mut heap, &[Value::integer(7)]);
    let (other, _) = object_of(&mut heap, &[]);
    assert_eq!(
        store(&mut heap, StorePlan::Bound, object, Value::integer(1)).1,
        ["field_store_bound"]
    );
    assert_eq!(
        store(&mut heap, StorePlan::Entry, object, Value::integer(1)).1,
        ["entry_slot_store"]
    );
    let arms: &'static [StoreArm] = Box::leak(Box::new([StoreArm {
        shape,
        slot: 0,
        holds: None,
        raw_double: false,
        unformed: false,
        layout: false,
    }]));
    let plan = StorePlan::of(arms, StoreJoin::Bound);
    assert_eq!(
        store(&mut heap, plan, object, Value::integer(2)).1,
        Vec::<&str>::new(),
        "the arm takes its shape"
    );
    assert_eq!(
        store(&mut heap, plan, other, Value::integer(2)).1,
        ["field_store_bound"],
        "the join the plan names"
    );
}
