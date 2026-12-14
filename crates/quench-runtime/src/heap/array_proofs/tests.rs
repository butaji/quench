//! Tests of array storage proofs: copy-on-write, retirement and lane scopes.

use super::*;
use crate::heap::Object;
use crate::heap::mutation::Integrity;

fn share(heap: &mut Heap, base: Value) -> ArrayElements {
    let (elements, arena) = heap.array_elements_mut(base).unwrap();
    elements.retain(arena)
}

fn array(heap: &mut Heap) -> Value {
    heap.alloc_new_array(
        Object::new(Value::NULL),
        [Value::integer(1), Value::integer(2)],
    )
}

#[test]
fn a_reused_slot_cannot_carry_permission_or_origin_across_bases() {
    let mut heap = Heap::new();
    let zero = array(&mut heap);
    let elements =
        ArrayElements::from_fn_one_based(heap.element_arena_mut(), 3, |_| Value::integer(1));
    let one = heap.alloc_fresh_array(Value::NULL, elements);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    let alias = ARRAY_PROOF_SLOTS as u16;
    assert!(!proofs.holds(alias, zero));
    assert!(!proofs.declines(alias, zero));
    for base in [one, zero, one] {
        assert!(heap.prove_array_storage(&mut proofs, alias, base));
        let (address, len, writes, origin) = heap.array_storage_span(base).unwrap();
        assert_eq!(origin, i64::from(base == one));
        assert_eq!(writes, len);
        let span = Some((address, len, origin as u8));
        assert_eq!(proofs.span(0, base, true), span);
        assert_eq!(proofs.span(alias, base, false), span);
        let other = if base == one { zero } else { one };
        assert!(proofs.span(0, other, true).is_none());
        assert!(proofs.span(0, other, false).is_none());
    }
}

#[test]
fn a_decline_replaces_a_live_span_and_retires_with_it() {
    let mut heap = Heap::new();
    let base = array(&mut heap);
    let inline = heap
        .alloc_fresh_inline_array(
            Value::NULL,
            [Value::integer(1); crate::staged::object_encoding::INLINE_PROPERTY_COUNT],
            false,
        )
        .unwrap();
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    assert!(!heap.prove_array_storage(&mut proofs, 0, inline));
    assert!(proofs.declines(0, inline));
    assert!(!proofs.declines(0, base));
    assert!(!proofs.holds(0, base));
    assert!(!proofs.holds(0, inline));
    proofs.retire();
    assert!(!proofs.declines(0, inline));
    assert!(!proofs.holds(0, inline));
}

#[test]
fn proved_replacements_preserve_element_kinds_and_copy_on_write() {
    let mut heap = Heap::new();
    let base = array(&mut heap);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    for value in [Value::number(0.5), Value::NULL, Value::integer(3)] {
        assert!(proofs.replace(0, base, 0, value));
        assert_eq!(proofs.element(0, base, 0), Some(value));
        assert_eq!(
            heap.array_elements(base)
                .unwrap()
                .holds_only_int32(heap.element_arena()),
            value.as_int().is_some()
        );
    }
    let copy = share(&mut heap, base);
    assert!(!proofs.holds(0, base), "sharing retires the writable proof");
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    assert!(!proofs.replace(0, base, 0, Value::integer(4)));
    let (elements, arena) = heap.array_elements_mut(base).unwrap();
    elements.make_mut(arena).set(arena, 0, Value::number(1.5));
    assert_eq!(
        copy.get(heap.element_arena(), 0).unwrap(),
        Value::integer(3)
    );
    assert!(copy.holds_only_int32(heap.element_arena()));
    copy.release(heap.element_arena_mut());
    assert!(!proofs.holds(0, base));
}

#[test]
fn further_shared_owners_preserve_read_proofs_until_detachment() {
    let mut heap = Heap::new();
    let base = array(&mut heap);
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    let first = share(&mut heap, base);
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    let second = first.retain(heap.element_arena_mut());
    assert!(proofs.holds(0, base));
    assert_eq!(proofs.element(0, base, 0), Some(Value::integer(1)));
    assert!(!proofs.replace(0, base, 0, Value::integer(9)));
    first.release(heap.element_arena_mut());
    second.release(heap.element_arena_mut());
    // Becoming unique cannot upgrade an existing read-only proof to writable.
    assert!(!proofs.replace(0, base, 0, Value::integer(9)));
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    assert!(proofs.replace(0, base, 0, Value::integer(9)));
    let copy = share(&mut heap, base);
    assert!(!proofs.holds(0, base));
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    let (elements, arena) = heap.array_elements_mut(base).unwrap();
    elements.make_mut(arena).set(arena, 0, Value::integer(4));
    assert!(!proofs.holds(0, base));
    assert_eq!(
        copy.get(heap.element_arena(), 0).unwrap(),
        Value::integer(9)
    );
    copy.release(heap.element_arena_mut());
    assert_eq!(
        heap.array_elements(base)
            .unwrap()
            .get(heap.element_arena(), 0)
            .unwrap(),
        Value::integer(4)
    );
}

#[test]
fn proved_storage_retires_before_mutation_collection_and_nested_lanes() {
    let mut heap = Heap::new();
    let mut proofs = Box::new(ArrayStorageProofs::new());
    let _scope = LaneProofScope::enter();
    let mutations: [fn(&mut Heap, Value); 5] = [
        |heap, base| {
            let (elements, arena) = heap.array_elements_mut(base).unwrap();
            elements.make_mut(arena).truncate(arena, 0);
        },
        |heap, base| {
            heap.object_mutation(base)
                .unwrap()
                .set_integrity(Integrity::Frozen(true))
        },
        |heap, base| {
            let (object, _, extras, arena) = heap.object_arenas_mut(base).unwrap();
            object.mark_indexed_descriptors(extras, arena);
        },
        |heap, base| {
            let (object, _, extras, arena) = heap.object_arenas_mut(base).unwrap();
            object.set_arguments_map(extras, arena, 1);
        },
        |heap, base| heap.mark_prototype(base),
    ];
    for mutate in mutations {
        let base = array(&mut heap);
        assert!(heap.prove_array_storage(&mut proofs, 0, base));
        assert!(proofs.replace(0, base, 0, Value::integer(2)));
        mutate(&mut heap, base);
        assert!(!proofs.holds(0, base));
        assert!(!proofs.replace(0, base, 0, Value::integer(3)));
    }
    let base = array(&mut heap);
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    heap.collect([base]);
    assert!(!proofs.holds(0, base));
    assert!(heap.prove_array_storage(&mut proofs, 0, base));
    {
        let _nested = LaneProofScope::enter();
        assert!(!proofs.holds(0, base));
    }
    assert!(!proofs.holds(0, base));
}
