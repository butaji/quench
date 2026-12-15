//! Shared backings: a copy-on-write copy is its own, and a unique backing grows in place.

use super::*;

#[test]
fn shared_backings_copy_on_write() {
    let mut arena = ElementArena::default();
    let mut first =
        ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::integer(2)]);
    let mut second = first.retain(&mut arena);
    assert_eq!(first.run(), second.run());
    assert_eq!(first.owner_count(&arena), 2);
    second.make_mut(&mut arena).push(&mut arena, Value::integer(3));
    assert_ne!(first.run(), second.run());
    assert_eq!(first.to_vec(&arena), vec![Value::integer(1), Value::integer(2)]);
    assert_eq!(
        second.to_vec(&arena),
        vec![Value::integer(1), Value::integer(2), Value::integer(3)]
    );
    first.make_mut(&mut arena).set(&mut arena, 0, Value::integer(9));
    assert_eq!(first.get(&arena, 0), Some(Value::integer(9)));
}

#[test]
fn empty_arrays_allocate_nothing() {
    let arena = ElementArena::default();
    let empty = ArrayElements::new();
    assert_eq!(empty.capacity(&arena), 0);
}

#[test]
fn unique_backings_grow_and_shrink_in_place() {
    let mut arena = ElementArena::default();
    let mut grown = ArrayElements::new();
    let values: Vec<Value> = (0..10).map(Value::integer).collect();
    let unique = grown.make_mut(&mut arena);
    unique.extend_from_slice(&mut arena, &values);
    assert_eq!(unique.remove(&mut arena, 0), Value::integer(0));
    unique.splice(&mut arena, 1..3, &[Value::TRUE]);
    unique.truncate(&mut arena, 4);
    assert_eq!(
        grown.to_vec(&arena),
        vec![
            Value::integer(1),
            Value::TRUE,
            Value::integer(4),
            Value::integer(5)
        ]
    );
    let unique = grown.make_mut(&mut arena);
    assert_eq!(unique.pop(&mut arena), Some(Value::integer(5)));
    unique.resize(&mut arena, 6, Value::NULL);
    assert_eq!(grown.to_vec(&arena)[3..], [Value::NULL; 3]);
}

#[test]
fn widening_preserves_a_shared_narrow_runs_origin_and_count() {
    let mut arena = ElementArena::default();
    let pattern = [Value::integer(-1), Value::FALSE, Value::TRUE, Value::NULL];
    let mut source = ArrayElements::from_fn_one_based(&mut arena, 256, |i| pattern[i % 4]);
    assert!(source.narrow_in_place(&mut arena) > 0);
    let mut copy = source.retain(&mut arena);
    copy.widen(&mut arena);
    assert!(source.is_narrow(&arena));
    assert!(!copy.is_encoded(&arena));
    assert!(copy.is_one_based(&arena));
    assert_eq!(copy.others_count(&arena), 192);
    assert_eq!(copy.to_vec(&arena), source.to_vec(&arena));
    copy.make_mut(&mut arena).set(&mut arena, 1, Value::integer(0));
    assert_eq!(copy.others_count(&arena), 191);
    assert_eq!(source.get(&arena, 1), Some(Value::FALSE));
}
