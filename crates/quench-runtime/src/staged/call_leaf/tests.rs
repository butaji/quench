use super::*;
use crate::staged::Concrete;

fn concrete() -> Concrete {
    Concrete::new(std::ptr::null())
}

#[test]
fn a_strict_receiver_always_binds_and_a_sloppy_primitive_never_does() {
    let mut heap = crate::heap::Heap::new();
    let object = heap.alloc_object(crate::heap::Object::new(Value::NULL));
    let binds = |receiver: Value, sloppy| {
        guard_receiver_binds(&mut concrete(), receiver.to_bits(), sloppy, ()).is_some()
    };
    for value in [object, Value::UNDEFINED, Value::NULL, Value::integer(1)] {
        assert!(binds(value, false), "{value:?}");
        assert_eq!(
            binds(value, true),
            value.is_undefined() || value.is_null() || value.is_direct_object_family(),
            "{value:?}"
        );
    }
}

/// The leaf record's address and the window's register 0, the words a capture leaf runs on.
fn leaf_addresses(
    record: &mut [u64; 6],
    window: &mut [u64; frame::CONTEXT_WORDS + 2],
) -> (u64, u64) {
    let leaf = record.as_mut_ptr() as u64;
    let registers = unsafe { window.as_mut_ptr().add(frame::CONTEXT_WORDS) } as u64;
    (leaf, registers)
}

/// Enters a capture leaf on `registers` with the record at `leaf`, passing two values.
fn enter_capture_leaf(leaf: u64, registers: u64) {
    let entry = LeafEntry {
        call: 11,
        caller_registers: 12,
        caller_base: 13,
        target: 14,
        argc: 2,
        form: CAPTURE_LEAF,
    };
    enter_leaf(
        &mut concrete(),
        leaf,
        registers,
        entry,
        LeafContext {
            this: 21,
            env: 22,
            capture: 23,
        },
    );
}

#[test]
fn a_leaf_enters_into_its_record_and_the_window_context() {
    let mut record = [0_u64; 6];
    let mut window = [0_u64; frame::CONTEXT_WORDS + 2];
    let (leaf, registers) = leaf_addresses(&mut record, &mut window);
    enter_capture_leaf(leaf, registers);
    assert_eq!(&record[..4], &[11, 12, 13, 14]);
    assert_eq!(record[4] & 0xFF_FFFF, 2 | (u64::from(CAPTURE_LEAF) << 16));
    let context = |word: usize| window[frame::CONTEXT_WORDS - word];
    assert_eq!(
        (
            context(frame::CONTEXT_THIS),
            context(frame::CONTEXT_ENV),
            context(frame::CONTEXT_CAPTURE)
        ),
        (0, 22, 23)
    );
}

/// A leaf entered, materialized and completed through its record.
#[test]
fn a_leaf_materializes_and_completes_through_its_record() {
    let mut record = [0_u64; 6];
    let mut window = [0_u64; frame::CONTEXT_WORDS + 2];
    let (leaf, registers) = leaf_addresses(&mut record, &mut window);
    enter_capture_leaf(leaf, registers);
    let context = |word: usize| window[frame::CONTEXT_WORDS - word];
    materialize_leaf_context(&mut concrete(), registers, CAPTURE_LEAF, Some(31), 32, 33);
    assert_eq!(
        (context(frame::CONTEXT_THIS), context(frame::CONTEXT_ENV)),
        (31, 22),
        "a capture leaf's environment is its own already"
    );
    let caller = complete_leaf(&mut concrete(), leaf, ()).expect("the leaf runs");
    assert_eq!((caller.call, caller.registers, caller.base), (11, 12, 13));
    assert_eq!(record[0], 0);
    assert!(
        complete_leaf(&mut concrete(), leaf, ()).is_none(),
        "no leaf runs once completed"
    );
}
