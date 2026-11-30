//! Heap and collector tests: finalization registry.

use super::*;

#[test]
fn finalization_jobs_are_created_for_unmarked_targets() {
    let mut heap = Heap::new();
    let target = heap.alloc_object(plain_object());
    let target = heap.weak_handle(target).unwrap();
    let registry = heap.alloc(Cell::FinalizationRegistry {
        object: Box::new(plain_object()),
        callback: Value::number(1.0),
        entries: Box::new(FinalizationEntries(vec![FinalizationEntry {
            target,
            held: Value::number(2.0),
            token: None,
        }])),
    });
    let root = heap.root(registry);
    let jobs = heap.collect([]);
    assert_eq!(jobs, [(Value::number(1.0), Value::number(2.0))]);
    assert!(heap.release_root(root));
}

#[test]
fn unreachable_finalization_registry_does_not_enqueue_jobs() {
    let mut heap = Heap::new();
    let target = heap.alloc_object(plain_object());
    let target = heap.weak_handle(target).unwrap();
    heap.alloc(Cell::FinalizationRegistry {
        object: Box::new(plain_object()),
        callback: Value::number(1.0),
        entries: Box::new(FinalizationEntries(vec![FinalizationEntry {
            target,
            held: Value::number(2.0),
            token: None,
        }])),
    });

    assert!(heap.collect([]).is_empty());
}

#[test]
fn finalization_registry_clears_dead_tokens_before_slot_reuse() {
    let mut heap = Heap::new();
    let target = heap.alloc_object(plain_object());
    let token = heap.alloc_object(plain_object());
    let token_slot = token.heap_index().unwrap();
    let target_handle = heap.weak_handle(target).unwrap();
    let token_handle = heap.weak_handle(token).unwrap();
    let registry = heap.alloc(Cell::FinalizationRegistry {
        object: Box::new(plain_object()),
        callback: Value::UNDEFINED,
        entries: Box::new(FinalizationEntries(vec![FinalizationEntry {
            target: target_handle,
            held: Value::number(1.0),
            token: Some(token_handle),
        }])),
    });
    let target_root = heap.root(target);
    let registry_root = heap.root(registry);

    assert!(heap.collect([]).is_empty());
    let Some(Cell::FinalizationRegistry { entries, .. }) = heap.get(registry) else {
        panic!("registry remains live");
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].token, None);
    assert_eq!(heap.weak_value(target_handle), Some(target));

    let replacement = heap.alloc_object(plain_object());
    assert_eq!(replacement.heap_index(), Some(token_slot));
    let Some(Cell::FinalizationRegistry { entries, .. }) = heap.get(registry) else {
        panic!("registry remains live");
    };
    assert_eq!(entries[0].token, None);
    assert!(heap.release_root(target_root));
    assert!(heap.release_root(registry_root));
}
