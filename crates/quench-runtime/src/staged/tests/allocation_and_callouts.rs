//! Staged interpreter tests: allocation and callouts.

use super::*;
use crate::bytecode::{RegisterList, RegisterWindow};

#[test]
fn an_allocation_is_a_staged_operation_with_a_host_boundary() {
    // The interpreter stage has no allocator of its own: an allocation is the host callout
    // boundary, so the frame declines it and the lane's Emit stage provides the semantics.
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![0; 3],
        heap: None,
    };
    for operation in [Operation::Allocate {
        destination: 0,
        allocation: Allocation::Empty,
        proof: (),
    }] {
        assert!(matches!(
            step(&mut stage, &mut frame, operation),
            Step::Unresolved
        ));
    }
}

/// The first allocation rows under test: object literals, concatenation, closures, templates, and an
/// empty object, each with the integer it must define.
fn allocation_rows_objects_and_closures(window: RegisterWindow) -> Vec<(Allocation, i32)> {
    vec![
        (Allocation::ObjectLiteral { site: 4, window }, 2),
        (Allocation::Concat { window }, 2),
        (Allocation::Closure { function: 1 }, 0),
        (Allocation::Template { template: 0 }, 0),
        (Allocation::Empty, 0),
    ]
}

/// Array, regular-expression and array-literal rows under test, each with the integer it must define.
fn allocation_rows_arrays_and_regexps(window: RegisterWindow) -> Vec<(Allocation, i32)> {
    vec![
        (
            Allocation::Array {
                length: 3,
                numbers: false,
                one_based: false,
            },
            0,
        ),
        (
            Allocation::RegExp {
                site: 0,
                callee: None,
            },
            0,
        ),
        (
            Allocation::RegExp {
                site: 0,
                callee: Some(1),
            },
            1,
        ),
    ]
}

/// Constant-array, object-pair and register-array rows under test, each with the integer it must define.
fn allocation_rows_constant_and_pairs(window: RegisterWindow) -> Vec<(Allocation, i32)> {
    vec![
        (
            Allocation::ConstArray {
                constant: 0,
                count: 2,
            },
            0,
        ),
        (
            Allocation::ObjectPair {
                site: 1,
                first: 1,
                second: 2,
            },
            2,
        ),
        (
            Allocation::ArrayOf {
                elements: RegisterList::collect(2, |index| 2 - index as u16).expect("two fit"),
                one_based: false,
            },
            2,
        ),
    ]
}

#[test]
fn an_allocation_row_defines_its_destination_through_the_frame_or_declines() {
    let window = RegisterWindow { base: 1, count: 2 };
    let rows = allocation_rows_objects_and_closures(window)
        .into_iter()
        .chain(allocation_rows_arrays_and_regexps(window))
        .chain(allocation_rows_constant_and_pairs(window));
    let heap = Heap::new();
    let mut stage = Concrete::new(std::ptr::null());
    for (allocation, made) in rows {
        let operation = Operation::Allocate {
            destination: 0,
            allocation,
            proof: (),
        };
        let mut bare = ConcreteFrame {
            registers: vec![0; 3],
            heap: None,
        };
        assert!(
            matches!(step(&mut stage, &mut bare, operation), Step::Unresolved),
            "{allocation:?}"
        );
        assert_eq!(bare.registers[0], 0, "a declined row writes nothing");
        let mut held = ConcreteFrame {
            registers: vec![0; 3],
            heap: Some(&heap),
        };
        let Step::Value(word) = step(&mut stage, &mut held, operation) else {
            panic!("{allocation:?} allocates")
        };
        assert_eq!(
            Value::from_bits(word),
            Value::integer(made),
            "{allocation:?}"
        );
        assert_eq!(held.registers[0], word, "the row defines its destination");
    }
}

/// Only a closure writes the frame (its promotion), only concatenation may run guest code,
/// and every allocation row may allocate: the rows a specializer keeps facts across.
#[test]
fn allocation_rows_declare_their_effects() {
    let window = RegisterWindow { base: 0, count: 1 };
    let row = |allocation| {
        Operation::<u64, ()>::Allocate {
            destination: 0,
            allocation,
            proof: (),
        }
        .effects()
    };
    let (literal, closure) = (
        row(Allocation::ObjectLiteral { site: 0, window }),
        row(Allocation::Closure { function: 0 }),
    );
    assert!(literal.may_alloc && !literal.may_call_js && !literal.writes.contains(Region::Frame));
    let elements = row(Allocation::ArrayOf {
        elements: crate::bytecode::RegisterList::collect(1, |_| 0).expect("one fits"),
        one_based: false,
    });
    assert!(
        elements.may_alloc && !elements.may_call_js && !elements.writes.contains(Region::Frame),
        "its elements are stored fresh, with no barrier"
    );
    assert!(closure.may_alloc && closure.writes.contains(Region::Frame));
    assert!(
        row(Allocation::Concat { window }).may_call_js,
        "ToString of an object runs guest code"
    );
}

#[test]
fn the_element_store_helper_is_the_host_callout_boundary() {
    // The interpreter stage has no helper table: an element-store helper is the host callout
    // boundary, so the frame declines it and the lane's Emit stage provides the call.
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![0; 3],
        heap: None,
    };
    let step = step(
        &mut stage,
        &mut frame,
        Operation::IndexSetHelper {
            base: 0,
            key: 1,
            value: 2,
            proof: (),
        },
    );
    assert!(matches!(step, Step::Unresolved));
}

#[test]
fn a_global_name_read_is_the_host_callout_boundary() {
    // The interpreter reads globals through its own loop; the lane's helper call is the
    // callout boundary, so the frame declines it.
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![0],
        heap: None,
    };
    let step = step(
        &mut stage,
        &mut frame,
        Operation::LoadName {
            destination: 0,
            atom: 0,
            site: 0,
            receiver: None,
            proof: (),
        },
    );
    assert!(matches!(step, Step::Unresolved));
}

#[test]
fn the_field_store_helper_is_the_host_callout_boundary() {
    // The host's cached field-store hit is a callout: the interpreter stage declines it.
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![0; 2],
        heap: None,
    };
    let step = step(
        &mut stage,
        &mut frame,
        Operation::FieldStoreMiss {
            object: 0,
            atom: 0,
            site: 0,
            value: 1,
            proof: (),
        },
    );
    assert!(matches!(step, Step::Unresolved));
}

/// The host-owned operations the interpreter stage must decline, leaving them to the host.
fn host_callout_declines() -> [Operation<u64, ()>; 5] {
    [
        Operation::Allocate {
            destination: 0,
            allocation: Allocation::Empty,
            proof: (),
        },
        Operation::Allocate {
            destination: 0,
            allocation: Allocation::Closure { function: 0 },
            proof: (),
        },
        Operation::IndexSetHelper {
            base: 0,
            key: 1,
            value: 2,
            proof: (),
        },
        Operation::LoadName {
            destination: 0,
            atom: 0,
            site: 0,
            receiver: None,
            proof: (),
        },
        Operation::FieldStoreMiss {
            object: 0,
            atom: 0,
            site: 0,
            value: 1,
            proof: (),
        },
    ]
}

/// Checks that the interpreter stage declines `operation`, writing nothing.
fn assert_declined(
    stage: &mut Concrete,
    frame: &mut ConcreteFrame<'_>,
    operation: Operation<u64, ()>,
) {
    assert!(matches!(step(stage, frame, operation), Step::Unresolved));
}

#[test]
fn every_host_callout_operation_has_a_concrete_reading() {
    // P5's criterion: each host/VM callout is a staged operation the interpreter stage either
    // declines (leaving it to the host) or runs (the safepoint), never an unknown opcode.
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = ConcreteFrame {
        registers: vec![0; 4],
        heap: None,
    };
    for operation in host_callout_declines() {
        assert_declined(&mut stage, &mut frame, operation);
    }
    assert!(matches!(
        step(&mut stage, &mut frame, Operation::Safepoint { proof: () }),
        Step::Value(_)
    ));
}
