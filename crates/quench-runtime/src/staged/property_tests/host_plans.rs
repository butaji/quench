//! Staged property tests: host plans.

use crate::bytecode::Atom;
use super::*;
use crate::bytecode::{Op, WideInstruction};

/// The field callouts a host plan answers, each with the host call it logs.
fn field_callouts() -> [(Operation<u64, ()>, &'static str); 3] {
    let lookup = FieldLookup::Atom {
        atom: Atom::from_raw(1),
        base: FieldBase::register(1),
        cache_site: 2,
    };
    [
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
                atom: Atom::from_raw(1),
                site: 2,
            },
            "field_get_host",
        ),
        (
            Operation::FieldAdd {
                object: 0,
                atom: Atom::from_raw(1),
                site: 2,
                value: 5,
            },
            "field_add",
        ),
    ]
}

/// The key callouts a host plan answers: strict and sloppy delete, and an indexed read.
fn key_callouts() -> [(Operation<u64, ()>, &'static str); 3] {
    [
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
    ]
}

#[test]
fn host_plans_and_callouts_reach_the_frame_and_a_declining_frame_leaves() {
    for (operation, name) in field_callouts().into_iter().chain(key_callouts()) {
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

/// Decodes a property instruction with the staged decoder's empty context.
fn decode_property(instruction: WideInstruction) -> Option<Operation<u64, ()>> {
    Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::EMPTY)
}

#[test]
fn the_property_instructions_decode_to_their_operations() {
    let get = decode_property(WideInstruction::new(Op::GetField, Register::from_raw(1), Register::from_raw(2), Register::from_raw(3), 4))
        .expect("a register-based read decodes");
    assert!(
        matches!(get, Operation::GetField { base, lookup: FieldLookup::Atom { atom: Atom::from_raw(4), cache_site: 3, .. }, .. } if base == FieldBase::register(2))
    );
    let set =
        decode_property(WideInstruction::new(Op::SetField, Register::from_raw(1), Register::from_raw(2), Register::from_raw(3), 9)).expect("a store decodes");
    assert!(matches!(
        set,
        Operation::SetField {
            value: 1,
            base: Some(2),
            atom: Atom::from_raw(9),
            site: 3,
            ..
        }
    ));
    let this = decode_property(WideInstruction::new(Op::SetThisField, Register::from_raw(1), Register::from_raw(0), Register::from_raw(3), 9))
        .expect("a store to this decodes");
    assert!(matches!(this, Operation::SetField { base: None, .. }));
}

#[test]
fn the_delete_and_in_instructions_decode_to_their_operations() {
    let delete =
        decode_property(WideInstruction::new(Op::Delete, Register::from_raw(1), Register::from_raw(2), Register::from_raw(3), 1)).expect("delete decodes");
    assert!(matches!(
        delete,
        Operation::Delete {
            destination: 1,
            base: 2,
            key: 3,
            strict: true
        }
    ));
    let has = decode_property(WideInstruction::new(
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
