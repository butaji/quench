use super::*;

#[test]
fn stale_handles_cannot_update_or_remove_reused_slots() {
    let mut roots = RootTable::default();
    let first = roots.insert(Value::number(1.0));
    assert!(roots.remove(first));
    let second = roots.insert(Value::number(2.0));
    assert_ne!(first, second);
    assert!(!roots.update(first, Value::number(3.0)));
    assert!(!roots.remove(first));
    assert!(roots.update(second, Value::number(4.0)));
    assert_eq!(roots.values().collect::<Vec<_>>(), [Value::number(4.0)]);
}

#[test]
fn released_roots_leave_only_live_values_to_scan() {
    let mut roots = RootTable::default();
    let burst: Vec<_> = (0..64)
        .map(|n| roots.insert(Value::number(f64::from(n))))
        .collect();
    let kept = burst[10];
    for &root in burst.iter().filter(|&&root| root != kept) {
        assert!(roots.remove(root));
    }
    assert_eq!(roots.slot_count(), 1);
    assert_eq!(roots.values().collect::<Vec<_>>(), [Value::number(10.0)]);
    assert!(roots.update(kept, Value::number(5.0)));
    assert_eq!(roots.get(kept), Some(Value::number(5.0)));
}

#[test]
fn clearing_the_heap_invalidates_pre_reset_handles() {
    let mut roots = RootTable::default();
    let old = roots.insert(Value::number(1.0));
    roots.clear();
    let new = roots.insert(Value::number(2.0));
    assert_ne!(old, new);
    assert!(!roots.update(old, Value::number(3.0)));
    assert!(roots.update(new, Value::number(4.0)));
}

#[test]
fn exhausted_generations_retire_root_slots_instead_of_wrapping() {
    let mut roots = RootTable::default();
    let first = roots.insert(Value::number(1.0));
    roots.slots[first.slot as usize].generation = u32::MAX;
    let last_generation = RootId {
        table: roots.id,
        slot: first.slot,
        generation: u32::MAX,
    };
    assert!(roots.remove(last_generation));

    let replacement = roots.insert(Value::number(2.0));
    assert_ne!(replacement.slot, last_generation.slot);
    assert_eq!(roots.get(last_generation), None);
    assert_eq!(roots.get(replacement), Some(Value::number(2.0)));
    assert!(!roots.free.contains(&last_generation.slot));
    assert_eq!(roots.slots[last_generation.slot as usize].live, Slot::FREE);
}

#[test]
fn scoped_roots_end_with_their_scope() {
    let mut roots = RootTable::default();
    let outer = roots.insert_scoped(Value::number(1.0));
    let height = roots.scoped_height();
    let inner = roots.insert_scoped(Value::number(2.0));
    assert_eq!(roots.get(inner), Some(Value::number(2.0)));
    assert_eq!(roots.values().count(), 2);
    roots.release_scope(height);
    assert_eq!(roots.get(inner), None);
    assert!(!roots.update(inner, Value::number(3.0)));
    let reused = roots.insert_scoped(Value::number(4.0));
    assert_eq!(reused.slot, inner.slot);
    assert_eq!(roots.get(inner), None);
    assert_eq!(roots.get(reused), Some(Value::number(4.0)));
    assert_eq!(roots.get(outer), Some(Value::number(1.0)));
}

#[test]
fn scoped_release_keeps_escaped_roots() {
    let mut roots = RootTable::default();
    let height = roots.scoped_height();
    let dropped = roots.insert_scoped(Value::number(1.0));
    let kept = roots.insert_scoped(Value::number(2.0));
    let last = roots.insert_scoped(Value::number(3.0));
    roots.release_scope_keeping(height, &[kept]);
    assert_eq!(roots.get(dropped), None);
    assert_eq!(roots.get(last), None);
    assert_eq!(roots.get(kept), Some(Value::number(2.0)));
    assert_eq!(roots.scoped_height(), height + 2);
    assert!(roots.remove(kept));
    assert_eq!(roots.scoped_height(), height);
}

#[test]
fn handles_are_owned_by_their_root_table() {
    let mut first = RootTable::default();
    let mut second = RootTable::default();
    let first_root = first.insert(Value::number(1.0));
    let second_root = second.insert(Value::number(2.0));

    assert_eq!(first_root.slot, second_root.slot);
    assert_eq!(first_root.generation, second_root.generation);
    assert_ne!(first_root, second_root);
    assert_eq!(second.get(first_root), None);
    assert!(!second.update(first_root, Value::number(3.0)));
    assert!(!second.remove(first_root));
    assert_eq!(second.get(second_root), Some(Value::number(2.0)));
}
