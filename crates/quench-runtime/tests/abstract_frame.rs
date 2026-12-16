//! A page is a storage detail. Its join must agree with independent slot joins.
use quench_runtime::bytecode::Register;
use quench_runtime::staged::{
    abstract_frame::{AbstractFrame, Slot},
    abstract_stage::Abstract,
};
use quench_runtime::typed_ir::IntRange;
use std::ptr;

#[test]
fn sparse_and_dense_joins_match_independent_slots() {
    let one = Slot::of_ints(IntRange::singleton(1));
    let two = Slot::of_ints(IntRange::singleton(2));
    for count in [0, 1, 7, 8, 9, 17, 65] {
        for stride in [1, 3, 16] {
            let mut stage = Abstract::open(false);
            let mut oracle = Abstract::open(false);
            let mut frame = AbstractFrame::new(count, one);
            for i in 0..count {
                frame.slots[i] = [Slot::UNSET, one, Slot::ANY][i % 3];
            }
            let before = frame.clone();
            let mut incoming = frame.clone();
            incoming.this = two;
            for i in (0..count).step_by(stride) {
                incoming.slots[i] = two;
            }
            assert!(frame.join(&mut stage, &incoming));
            assert_eq!(frame.this, one.join(&mut oracle, two));
            for i in 0..count {
                let expected = before.slots[i].join(&mut oracle, incoming.slots[i]);
                assert_eq!(frame.slots[i], expected);
            }
            let stable = frame.clone();
            assert!(!frame.join(&mut stage, &incoming));
            for i in 0..count {
                assert!(ptr::eq(&frame.slots[i], &stable.slots[i]));
            }
        }
    }
}

#[test]
fn repeated_edge_proof_keeps_the_shared_slot() {
    let mut frame = AbstractFrame::new(1, Slot::ANY);
    frame.slots[0] = Slot::ANY;
    let register = Register::from_raw(0);
    let one = Slot::of_ints(IntRange::singleton(1));
    frame.narrow(register, one.ty);
    let before = frame.clone();
    frame.narrow(register, one.ty);
    assert_eq!(frame.slots[0].ty, one.ty);
    assert!(ptr::eq(&frame.slots[0], &before.slots[0]));
}

#[test]
fn equal_integer_words_preserve_their_numeric_representation() {
    let mut stage = Abstract::open(false);
    for value in [i32::MIN, -1, 0, 1, i32::MAX] {
        let fact = Slot::of_ints(IntRange::singleton(value));
        assert_eq!(fact.join(&mut stage, fact), fact);
        let mut frame = AbstractFrame::new(0, fact);
        assert!(!frame.join(&mut stage, &frame.clone()));
        assert_eq!(frame.this, fact);
    }
}

#[test]
fn register_snapshots_detach_only_the_changed_page() {
    let one = Slot::of_ints(IntRange::singleton(1));
    let two = Slot::of_ints(IntRange::singleton(2));
    for count in [0, 1, 7, 8, 9, 16, 17, 23, 24, 25, 31, 32, 33, 63, 64, 65, 257] {
        let mut frame = AbstractFrame::new(count, Slot::ANY);
        frame.slots.fill(one);
        let original = frame.slots.clone();
        assert_eq!(original.len(), count);
        assert_eq!(original.iter().count(), count);
        assert!(original.get(count).is_none());
        assert!(original.get(usize::MAX).is_none());
        for at in 0..count {
            let mut next = original.clone();
            next[at] = two;
            assert_eq!(original[at], one);
            assert_eq!(next[at], two);
            for i in 0..count {
                if i != at {
                    assert_eq!(next[i], one);
                }
                if i / 8 != at / 8 {
                    assert!(ptr::eq(&next[i], &original[i]));
                }
            }
            next[at] = one;
            assert_eq!(next, original);
        }
        frame.slots.fill(Slot::UNSET);
        assert_eq!(frame.slots, AbstractFrame::new(count, Slot::ANY).slots);
        assert!(original.iter().all(|slot| *slot == one));
    }
}
