use super::*;
use crate::heap::ArrayElements;

fn array(heap: &mut Heap, words: &[Value]) -> Value {
    let elements = ArrayElements::from_slice(&mut heap.element_arena, words);
    heap.alloc_fresh_array(Value::NULL, elements)
}

fn check(heap: &Heap, array: Value, expected: &[Value], packed: bool) {
    let list = ArrayValues::bind(heap, array).unwrap();
    assert_eq!(list.packed().is_some(), packed);
    assert!(list.iter().eq(expected.iter().copied()));
    assert_eq!(list.arguments().as_slice(), expected);
}

#[test]
fn argument_copy_preserves_identity_and_ends_the_heap_borrow() {
    let mut heap = Heap::new();
    let child = array(&mut heap, &[]);
    let words = [child, Value::NULL, Value::UNDEFINED, child];
    let source = array(&mut heap, &words);
    check(&heap, source, &words, true);
    let args = ArrayValues::bind(&heap, source).unwrap().arguments();
    heap.sparse_set(source, 20, Value::TRUE);
    assert_eq!(args.as_slice(), words);
    let mut sparse = [Value::UNDEFINED; 21];
    sparse[..words.len()].copy_from_slice(&words);
    sparse[20] = Value::TRUE;
    check(&heap, source, &sparse, false);
}

#[test]
fn holes_and_inline_elements_follow_the_same_index_order() {
    let mut heap = Heap::new();
    let holes = array(
        &mut heap,
        &[Value::DELETED, Value::integer(4), Value::DELETED],
    );
    check(
        &heap,
        holes,
        &[Value::UNDEFINED, Value::integer(4), Value::UNDEFINED],
        false,
    );
    let words = [Value::integer(7); crate::staged::object_encoding::INLINE_PROPERTY_COUNT];
    let inline = heap
        .alloc_fresh_inline_array(Value::NULL, words, true)
        .unwrap();
    check(&heap, inline, &words, false);
    assert!(ArrayValues::bind(&heap, Value::NULL).is_none());
}
