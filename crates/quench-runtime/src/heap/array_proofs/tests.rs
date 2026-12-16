//! Tests of array storage proofs: copy-on-write, retirement and lane scopes.

use super::*;
use crate::heap::mutation::Integrity;
use crate::heap::{ArrayObject, Object};

fn array(heap: &mut Heap) -> Value {
    let elements = ArrayElements::from_slice(
        &mut heap.element_arena,
        &[Value::integer(1), Value::integer(2)],
    );
    heap.alloc_new_array(Object::new(Value::NULL), elements)
}

/// The array at `base` with the arenas its elements are written through, split apart.
fn parts(
    heap: &mut Heap,
    base: Value,
) -> (&mut ArrayObject, &mut ExtrasArena, &mut ElementArena) {
    let record = base.direct_array_index().expect("a direct array");
    let extras = &mut heap.extras_arena;
    let arena = &mut heap.element_arena;
    // SAFETY: the record is live and the borrow is exclusive: `heap` is borrowed mutably.
    let array = unsafe { heap.array_records.get_live_mut_unbarriered(record) };
    (array, extras, arena)
}

/// A new owner of the elements of the array at `base`, as a clone of its backing was.
fn share(heap: &mut Heap, base: Value) -> ArrayElements {
    let run = heap
        .array(base)
        .unwrap()
        .elements(&heap.extras_arena)
        .run();
    ArrayElements::from_raw(u64::from(run.raw())).retain(&mut heap.element_arena)
}

/// The first array `alloc` makes in `base`'s proof slot.
fn in_slot_of(heap: &mut Heap, base: Value, alloc: impl Fn(&mut Heap) -> Value) -> Value {
    loop {
        let value = alloc(heap);
        if ArrayStorageProofs::slot(value) == ArrayStorageProofs::slot(base) {
            return value;
        }
    }
}

#[test]
fn a_slot_cannot_carry_permission_or_origin_across_bases() {
    let mut heap = Heap::new();
    let zero = array(&mut heap);
    let one_elements = ArrayElements::from_fn_one_based(&mut heap.element_arena, 3, |_| {
        Value::integer(1)
    });
    let one = heap.alloc_fresh_array(Value::NULL, one_elements);
    // Arrays allocated in a row take distinct slots; the next one in `zero`'s slot shares it.
    assert_ne!(ArrayStorageProofs::slot(zero), ArrayStorageProofs::slot(one));
    let one = in_slot_of(&mut heap, zero, |heap| {
        let elements = ArrayElements::from_fn_one_based(&mut heap.element_arena, 3, |_| Value::integer(1));
        heap.alloc_fresh_array(Value::NULL, elements)
    });
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(!proofs.holds(zero));
    assert!(!proofs.declines(zero));
    for base in [one, zero, one] {
        assert!(heap.prove_array_storage(&mut proofs, base));
        let (address, len, writes, origin) = heap.array_storage_span(base).unwrap();
        assert_eq!(origin, i64::from(base == one));
        assert_eq!(writes, len);
        let span = Some((address, len, origin as u8));
        assert_eq!(proofs.span(base, true), span);
        assert_eq!(proofs.span(base, false), span);
        let other = if base == one { zero } else { one };
        assert!(proofs.span(other, true).is_none());
        assert!(proofs.span(other, false).is_none());
    }
}

#[test]
fn a_decline_replaces_a_live_span_and_retires_with_it() {
    let mut heap = Heap::new();
    let base = array(&mut heap);
    let inline = in_slot_of(&mut heap, base, |heap| {
        heap.alloc_fresh_inline_array(
            Value::NULL,
            [Value::integer(1); crate::staged::object_encoding::INLINE_PROPERTY_COUNT],
            false,
        )
        .unwrap()
    });
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, base));
    assert!(!heap.prove_array_storage(&mut proofs, inline));
    proofs.forget_prefix(inline);
    assert!(proofs.declines(inline));
    assert!(!proofs.declines(base));
    assert!(!proofs.holds(base));
    assert!(!proofs.holds(inline));
    proofs.retire();
    assert!(!proofs.declines(inline));
    assert!(!proofs.holds(inline));
}

#[test]
fn a_prefix_miss_rebinds_only_its_slot() {
    let mut heap = Heap::new();
    let base = array(&mut heap);
    let other = array(&mut heap);
    assert_ne!(ArrayStorageProofs::slot(base), ArrayStorageProofs::slot(other));
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, base));
    assert!(heap.prove_array_storage(&mut proofs, other));
    let (_, length, _) = proofs.span(base, false).unwrap();
    proofs.forget_prefix(base);
    assert!(!proofs.holds(base));
    assert!(proofs.holds(other));
    // A forgotten bound comes back only while the backing keeps its length (a sparse key's miss).
    assert!(proofs.forgot(base));
    assert!(!proofs.forgot(other));
    assert!(!proofs.restore(base, length + 1));
    assert!(proofs.restore(base, length));
    assert!(proofs.holds(base));
    assert!(proofs.holds(other));
    assert!(heap.prove_array_storage(&mut proofs, base));
    assert_eq!(proofs.element(base, 1), Some(Value::integer(2)));
    // A retirement drops the forgotten bound too.
    proofs.forget_prefix(base);
    proofs.retire();
    assert!(!proofs.forgot(base));
}

#[test]
fn proved_replacements_preserve_element_kinds_and_copy_on_write() {
    let mut heap = Heap::new();
    let base = array(&mut heap);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, base));
    for value in [Value::number(0.5), Value::NULL, Value::integer(3)] {
        assert!(proofs.replace(&mut heap, base, 0, value));
        assert_eq!(proofs.element(base, 0), Some(value));
        assert_eq!(
            heap.array(base)
                .unwrap()
                .elements(&heap.extras_arena)
                .holds_only_int32(&heap.element_arena),
            value.as_int().is_some()
        );
    }
    let copy = share(&mut heap, base);
    assert!(!proofs.holds(base), "sharing retires the writable proof");
    assert!(heap.prove_array_storage(&mut proofs, base));
    assert!(!proofs.replace(&mut heap, base, 0, Value::integer(4)));
    let (array, extras, arena) = parts(&mut heap, base);
    array.mutation(extras, arena).write_element(0, Value::number(1.5));
    assert_eq!(copy.get(&heap.element_arena, 0), Some(Value::integer(3)));
    assert!(copy.holds_only_int32(&heap.element_arena));
    assert!(!proofs.holds(base));
}

#[test]
fn further_shared_owners_preserve_read_proofs_until_detachment() {
    let mut heap = Heap::new();
    let base = array(&mut heap);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    let first = share(&mut heap, base);
    assert!(heap.prove_array_storage(&mut proofs, base));
    let second = first.retain(&mut heap.element_arena);
    assert!(proofs.holds(base));
    assert_eq!(proofs.element(base, 0), Some(Value::integer(1)));
    assert!(!proofs.replace(&mut heap, base, 0, Value::integer(9)));
    first.release(&mut heap.element_arena);
    second.release(&mut heap.element_arena);
    // Becoming unique cannot upgrade an existing read-only proof to writable.
    assert!(!proofs.replace(&mut heap, base, 0, Value::integer(9)));
    assert!(heap.prove_array_storage(&mut proofs, base));
    assert!(proofs.replace(&mut heap, base, 0, Value::integer(9)));
    let copy = share(&mut heap, base);
    assert!(!proofs.holds(base));
    assert!(heap.prove_array_storage(&mut proofs, base));
    let (array, extras, arena) = parts(&mut heap, base);
    array.mutation(extras, arena).write_element(0, Value::integer(4));
    assert!(!proofs.holds(base));
    assert_eq!(copy.get(&heap.element_arena, 0), Some(Value::integer(9)));
    assert_eq!(
        heap.array(base)
            .unwrap()
            .elements(&heap.extras_arena)
            .get(&heap.element_arena, 0),
        Some(Value::integer(4))
    );
}

#[test]
fn proved_storage_retires_before_mutation_collection_and_nested_lanes() {
    let mut heap = Heap::new();
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    type Mutation = fn(&mut ArrayObject, &mut ExtrasArena, &mut ElementArena);
    let mutations: [Mutation; 5] = [
        |array, extras, arena| array.mutation(extras, arena).truncate_elements(0),
        |array, extras, arena| array.mutation(extras, arena).set_integrity(Integrity::Frozen(true)),
        |array, extras, arena| array.mark_indexed_descriptors(extras, arena),
        |array, extras, arena| array.set_arguments_map(extras, arena, 1),
        |array, extras, arena| array.mark_as_prototype(extras, arena),
    ];
    for mutate in mutations {
        let base = array(&mut heap);
        assert!(heap.prove_array_storage(&mut proofs, base));
        assert!(proofs.replace(&mut heap, base, 0, Value::integer(2)));
        let (array, extras, arena) = parts(&mut heap, base);
        mutate(array, extras, arena);
        assert!(!proofs.holds(base));
        assert!(!proofs.replace(&mut heap, base, 0, Value::integer(3)));
    }
    let base = array(&mut heap);
    assert!(heap.prove_array_storage(&mut proofs, base));
    heap.collect([base]);
    assert!(!proofs.holds(base));
    assert!(heap.prove_array_storage(&mut proofs, base));
    {
        let _nested = LaneProofScope::enter();
        assert!(!proofs.holds(base));
    }
    assert!(!proofs.holds(base));
}
