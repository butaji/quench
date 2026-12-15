//! Value vector tests: compaction and ranges.

use super::*;
use quench_edge::ShapeId;

#[test]
fn metadata_is_compact_and_ranges_preserve_values() {
    assert_eq!(size_of::<ValueVec>(), 8);
    let mut arena = ValueArena::default();
    let mut values = ValueVec::new();
    for value in 0..9 {
        arena.register_shape(ShapeId::from_raw(value + 1), value as usize + 1);
        arena.push(&mut values, Value::number(f64::from(value)), 0);
        values.set_shape(ShapeId::from_raw(value + 1));
    }
    assert_eq!(arena.get(values, 8).unwrap().as_number(), Some(8.0));
    assert_eq!(arena.vector_stats(values), (9, 10));
}

#[test]
fn size_classes_step_by_quarters_of_each_doubling() {
    let classes: Vec<_> = (0..=33).map(capacity_class).collect();
    assert_eq!(&classes[..=MIN_CAPACITY], &[MIN_CAPACITY; MIN_CAPACITY + 1]);
    assert_eq!(
        [
            classes[5],
            classes[6],
            classes[7],
            classes[9],
            classes[13],
            classes[17],
            classes[25],
            classes[33]
        ],
        [6, 6, 8, 10, 14, 20, 28, 40]
    );
    // Each class has its own free list, in increasing order.
    let buckets: Vec<_> = [4, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40]
        .into_iter()
        .map(ValueArena::bucket)
        .collect();
    assert_eq!(buckets, (0..12).collect::<Vec<_>>());
    // A bucket's capacity inverts its class, for every class a range can have.
    for capacity in (4..=1 << 12).filter(|&capacity| capacity_class(capacity) == capacity) {
        assert_eq!(
            ValueArena::bucket_capacity(ValueArena::bucket(capacity)),
            capacity
        );
    }
    // A range grows to the next class.
    assert_eq!(capacity_class(12 + 1), 14);
}

#[test]
fn duplicated_storage_survives_the_release_and_reuse_of_its_source() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 2);
    let mut source = arena.with_values(1, &[Value::number(1.0), Value::number(2.0)]);
    source.set_frozen(true);
    let copy = arena.duplicate(source);
    assert_ne!(copy.start(), source.start());
    assert!(copy.is_frozen());
    assert_eq!(copy.shape(), source.shape());
    arena.release(source);
    let reused = arena.with_values(1, &[Value::number(7.0), Value::number(8.0)]);
    assert_eq!(
        reused.start(),
        source.start(),
        "the released range is reused"
    );
    assert_eq!(arena.get(copy, 0).unwrap().as_number(), Some(1.0));
    assert_eq!(arena.get(copy, 1).unwrap().as_number(), Some(2.0));

    arena.migrate_to_dictionary_for_test(&mut source);
    arena.set(source, 0, Value::number(3.0));
    let dictionary_copy = arena.duplicate(source);
    assert_ne!(dictionary_copy.dictionary_id(), source.dictionary_id());
    arena.set(source, 0, Value::number(4.0));
    assert_eq!(
        arena.get(dictionary_copy, 0).unwrap().as_number(),
        Some(3.0)
    );
}

#[test]
fn compaction_is_due_once_released_ranges_hold_a_share_of_the_arena() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 2);
    let pair = [Value::number(1.0), Value::number(2.0)];
    let vectors: Vec<_> = (0..2 * COMPACTION_RELEASED_SHARE_DIVISOR)
        .map(|_| arena.with_values(1, &pair))
        .collect();
    assert!(!arena.compaction_due());
    arena.release(vectors[0]);
    assert!(
        !arena.compaction_due(),
        "one range of eight stays for reuse"
    );
    arena.release(vectors[1]);
    assert!(arena.compaction_due(), "a quarter of the arena is released");
    // Reusing a released range takes it off the free lists.
    arena.with_values(1, &pair);
    assert!(!arena.compaction_due());
    arena.finish_compaction(arena.stats().0);
    assert!(!arena.compaction_due());
}

#[test]
fn initialized_vector_uses_the_shape_length_and_preserves_values() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 3);
    let expected = [Value::heap(11), Value::heap(12), Value::heap(13)];

    let vector = arena.with_values(1, &expected);

    assert_eq!(arena.len(vector), expected.len());
    assert_eq!(
        (0..expected.len())
            .map(|slot| arena.get(vector, slot).unwrap())
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(vector.shape(), ShapeId::from_raw(1));
}

#[test]
fn arena_exhaustion_migrates_live_slots_to_dictionary_storage() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 2);
    let mut vector = arena.with_values(1, &[Value::number(11.0), Value::number(22.0)]);

    let start = vector.start();
    let range_count = arena.values.len();
    // A zero address limit exercises the same checked exhaustion branch
    // without allocating billions of arena entries in a unit test.
    arena.migrate_to_dictionary_for_test(&mut vector);
    let dictionary_id = vector.dictionary_id();

    assert!(vector.is_dictionary());
    assert_eq!(arena.get(vector, 0).unwrap().as_number(), Some(11.0));
    assert_eq!(arena.get(vector, 1).unwrap().as_number(), Some(22.0));
    arena.set(vector, 1, Value::number(33.0));
    assert_eq!(arena.get(vector, 1).unwrap().as_number(), Some(33.0));

    let mut references = Vec::new();
    arena.append_heap_references(vector, &mut references);
    assert!(references.is_empty(), "numbers are not heap references");
    assert_eq!(arena.values.len(), range_count);
    assert!((0..BUCKETS).any(|bucket| arena.free_starts(bucket).contains(&(start as u32))));

    arena.release(vector);
    assert!(arena.dictionaries.iter().all(Option::is_none));
    assert_eq!(arena.free_dictionaries, vec![dictionary_id]);
}

#[test]
fn dictionary_roots_skip_deleted_slots_after_arena_migration() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 2);
    let mut vector = arena.with_values(1, &[Value::heap(11), Value::heap(12)]);
    arena.set(vector, 1, Value::DELETED);

    arena.migrate_to_dictionary_for_test(&mut vector);

    let mut roots = Vec::new();
    arena.append_heap_references(vector, &mut roots);
    assert_eq!(roots, [Value::heap(11)]);
}

#[test]
fn compaction_narrows_a_run_of_narrow_values_and_a_widening_restores_it() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 5);
    let dead = arena.with_values(1, &[Value::NULL; 5]);
    let expected = [
        Value::number(7.0),
        Value::heap(17),
        Value::TRUE,
        Value::UNDEFINED,
        Value::number(-3.0),
    ];
    let mut live = arena.with_values(1, &expected);
    arena.release(dead);
    let capacity = arena.compact_vector(&mut live, 0, true);
    arena.finish_compaction(capacity);
    assert!(live.is_narrow());
    assert!(capacity < expected.len());
    for (slot, value) in expected.iter().enumerate() {
        assert_eq!(arena.get(live, slot).unwrap().to_bits(), value.to_bits());
    }
    unsafe { arena.narrow_set(live, 2, Value::FALSE.to_narrow().unwrap()) };
    assert_eq!(arena.get(live, 2).unwrap(), Value::FALSE);
    let mut roots = Vec::new();
    arena.append_heap_references(live, &mut roots);
    assert_eq!(roots, [Value::heap(17)]);
    let copy = arena.duplicate(live);
    assert!(!copy.is_narrow());
    let wide = arena.widen(live);
    assert!(!wide.is_narrow());
    for slot in 0..expected.len() {
        assert_eq!(arena.get(wide, slot), arena.get(copy, slot));
    }
    arena.set(wide, 4, Value::number(0.5));
    assert_eq!(
        arena.get(wide, 4).unwrap().to_bits(),
        Value::number(0.5).to_bits()
    );
}

#[test]
fn snapshot_preserves_offsets_free_ranges_and_value_bits_after_compaction() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 3);
    let dead = arena.with_values(1, &[Value::NULL; 3]);
    let expected = [
        Value::number(-0.0),
        Value::number(f64::NAN),
        Value::heap(17),
    ];
    let mut live = arena.with_values(1, &expected);
    arena.release(dead);
    let capacity = arena.compact_vector(&mut live, 0, false);
    arena.finish_compaction(capacity);
    let mut writer = crate::snapshot::Writer::new();
    arena.write_snapshot(&mut writer);
    let bytes = writer.finish();
    let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
    let mut restored = ValueArena::read_snapshot(&mut reader).unwrap();
    reader.finish().unwrap();
    for (slot, value) in expected.iter().enumerate() {
        assert_eq!(restored.get(live, slot).unwrap().to_bits(), value.to_bits());
    }
    let released = restored.with_values(1, &[Value::UNDEFINED; 3]);
    restored.release(released);
    let mut writer = crate::snapshot::Writer::new();
    restored.write_snapshot(&mut writer);
    let bytes = writer.finish();
    let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
    let mut restored = ValueArena::read_snapshot(&mut reader).unwrap();
    let replacement = restored.with_values(1, &[Value::TRUE; 3]);
    assert_eq!(replacement.start(), released.start());
    assert_eq!(restored.get(live, 2), Some(expected[2]));
}

#[test]
fn raw_arena_word_accesses_outside_staged_and_value_vec_only_shrink() {
    let allowed: std::collections::BTreeMap<_, _> =
        RAW_WORD_ACCESS_ALLOWED.iter().copied().collect();
    let found = raw_word_accesses();
    for (file, count) in &found {
        let limit = allowed.get(file.as_str()).copied().unwrap_or(0);
        assert!(
            *count <= limit,
            "{file} reads or writes arena words raw {count} times (allowed {limit}): \
            go through the arena's accessors, or `staged`"
        );
    }
    for (file, limit) in &allowed {
        let count = found.get(*file).copied().unwrap_or(0);
        assert!(
            count >= *limit,
            "{file} now makes {count} raw word accesses: lower its line in RAW_WORD_ACCESS_ALLOWED to {count}"
        );
    }
}

#[test]
fn ordinary_tail_grows_in_place_until_another_run_owns_the_end() {
    let mut arena = ValueArena::default();
    let mut vector = ValueVec::new();
    let full = capacity_class(65);
    for n in 1..=full as u32 {
        let shape = ShapeId::from_raw(n);
        arena.register_shape(shape, n as usize);
        arena.push(&mut vector, Value::integer(n as i32), 0);
        vector.set_shape(shape);
        assert_eq!(vector.start_offset(), 0);
        assert_eq!(arena.resident_words(), capacity_class(n as usize));
    }
    let neighbor = arena.with_values(ShapeId::from_raw(1), &[Value::TRUE]);
    let next = ShapeId::from_raw(full as u32 + 1);
    arena.register_shape(next, full + 1);
    arena.push(&mut vector, Value::integer(full as i32 + 1), 0);
    vector.set_shape(next);
    assert_ne!(vector.start_offset(), 0);
    assert_eq!(arena.get(neighbor, 0), Some(Value::TRUE));
    for i in 0..=full {
        assert_eq!(arena.get(vector, i), Some(Value::integer(i as i32 + 1)));
    }
}
