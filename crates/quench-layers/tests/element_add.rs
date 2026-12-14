//! A dense addition needs a proof that no inherited property intercepts the store.
extern crate quench_layers;

use quench_runtime::Value;
use quench_runtime::library_surface::Heap;
use quench_runtime::staged::{Concrete, elements};
use quench_runtime::vm::Vm;

fn fill(heap: &mut Heap, array: Value, index: i32) -> Option<()> {
    let records = heap.array_record_base()? as u64;
    let words = (
        array.to_bits(),
        Value::integer(index).to_bits(),
        Value::TRUE.to_bits(),
    );
    elements::store_added(
        &mut Concrete::for_elements(heap.element_arena()),
        records,
        0,
        words,
        (),
    )
}

#[test]
fn null_prototype_proves_an_own_hole_without_a_chain_token() {
    let mut heap = Heap::new();
    let array = heap.alloc_new_array(Vm::empty_object(Value::NULL), [Value::DELETED]);
    assert_eq!(fill(&mut heap, array, 0), Some(()));
    assert_eq!(
        heap.array_elements(array)
            .unwrap()
            .get(heap.element_arena(), 0),
        Some(Value::TRUE)
    );
    assert_eq!(fill(&mut heap, array, 0), None, "already present");
    assert_eq!(fill(&mut heap, array, 1), None, "no capacity");
}

#[test]
fn an_unproved_prototype_leaves_the_hole_untouched() {
    let mut heap = Heap::new();
    let proto = heap.alloc_object(Vm::empty_object(Value::NULL));
    let array = heap.alloc_new_array(Vm::empty_object(proto), [Value::DELETED]);
    assert_eq!(fill(&mut heap, array, 0), None);
    assert_eq!(
        heap.array_elements(array)
            .unwrap()
            .get(heap.element_arena(), 0),
        Some(Value::DELETED)
    );
}
