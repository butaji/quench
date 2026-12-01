#[test]
fn slot_observations_share_owners_and_widen_semantically() {
    let mut arena = ValueArena::default();
    assert!(!arena.note_slot_value(u32::MAX, usize::MAX, Value::NULL));
    arena.track();
    arena.register_derived_shape(1, 1, None);
    arena.register_derived_shape(2, 2, Some((1, 1)));
    assert_eq!(arena.slot_owner(1, 0), arena.slot_owner(2, 0));
    assert!(arena.note_slot_value(1, 0, Value::NULL));
    assert!(arena.note_slot_value(2, 0, Value::direct_object(7)));
    assert_eq!(arena.slot_observation(1, 0), SlotType::DirectObjectOrNull);
    assert!(!arena.note_slot_value(2, 0, Value::direct_object(8)));
    assert!(arena.note_slot_value(2, 1, Value::number(0.5)));
    assert_eq!(arena.slot_observation(2, 1), SlotType::Number);
    assert!(arena.note_slot_value(1, 0, Value::UNDEFINED));
    assert_eq!(
        arena.slot_observation(2, 0),
        SlotType::DirectObjectOrNullish
    );
    assert!(arena.note_slot_value(2, 0, Value::integer(1)));
    assert_eq!(arena.slot_observation(1, 0), SlotType::Tagged);
    assert_eq!(arena.slot_observation(2, 1), SlotType::Number);
    arena.track();
    assert_eq!(arena.slot_observation(2, 0), SlotType::None);
    assert_eq!(arena.slot_observation(2, 1), SlotType::None);
}
use super::*;

#[test]
fn metadata_is_compact_and_ranges_preserve_values() {
    assert_eq!(size_of::<ValueVec>(), 8);
    let mut arena = ValueArena::default();
    let mut values = ValueVec::new();
    for value in 0..9 {
        arena.register_shape(value + 1, value as usize + 1);
        arena.push(&mut values, Value::number(f64::from(value)), value + 1, 0);
        values.set_auxiliary(value + 1);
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
fn young_runs_reclaim_the_dead_at_once_and_move_survivors_below_the_floor() {
    let mut arena = ValueArena::default();
    arena.register_shape(1, 3);
    let values = |n: f64| {
        [
            Value::number(n),
            Value::number(n + 0.5),
            Value::number(n + 0.25),
            Value::UNDEFINED,
        ]
    };
    let young = |arena: &mut ValueArena, n: f64| ValueVec {
        start: arena.young_run_padded(&values(n), 3, 1).unwrap(),
        auxiliary: 1,
    };
    let ordinary = arena.with_values(1, &values(9.0)[..3]);
    let mut runs: Vec<ValueVec> = (0..8).map(|n| young(&mut arena, f64::from(n))).collect();
    assert!(runs.iter().all(|run| arena.holds_young_run(*run)));
    assert!(!arena.holds_young_run(ordinary));
    let floor = runs[0].start();
    assert_eq!(floor, MIN_CAPACITY, "the nursery starts at the arena's end");
    // A dead young run releases nothing.
    arena.release(runs[1]);
    assert_eq!(arena.stats().2, 0);
    // Survivors 3 and 6 move down to the floor in start order; the rest is reclaimed.
    for index in [3, 6] {
        arena.evacuate_young(&mut runs[index], false);
    }
    arena.finish_young_cycle();
    assert_eq!(
        (runs[3].start(), runs[6].start()),
        (floor, floor + MIN_CAPACITY)
    );
    for index in [3, 6] {
        assert!(!arena.holds_young_run(runs[index]));
        assert_eq!(
            arena.get(runs[index], 2).unwrap().as_number(),
            Some(index as f64 + 0.25)
        );
    }
    reclaimed_ranges_are_reused(&mut arena, floor, runs[3]);
}

#[test]
fn duplicated_storage_survives_the_release_and_reuse_of_its_source() {
    let mut arena = ValueArena::default();
    arena.register_shape(1, 2);
    let mut source = arena.with_values(1, &[Value::number(1.0), Value::number(2.0)]);
    source.set_frozen(true);
    let copy = arena.duplicate(source);
    assert_ne!(copy.start(), source.start());
    assert!(copy.is_frozen());
    assert_eq!(copy.auxiliary(), source.auxiliary());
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
    arena.register_shape(1, 2);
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
    arena.register_shape(1, 3);
    let expected = [Value::heap(11), Value::heap(12), Value::heap(13)];

    let vector = arena.with_values(1, &expected);

    assert_eq!(arena.len(vector), expected.len());
    assert_eq!(
        (0..expected.len())
            .map(|slot| arena.get(vector, slot).unwrap())
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(vector.auxiliary(), 1);
}

#[test]
fn arena_exhaustion_migrates_live_slots_to_dictionary_storage() {
    let mut arena = ValueArena::default();
    arena.register_shape(1, 2);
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
    assert!(arena.dictionaries.is_empty());
    assert_eq!(arena.free_dictionaries, vec![dictionary_id]);
}

#[test]
fn dictionary_roots_skip_deleted_slots_after_arena_migration() {
    let mut arena = ValueArena::default();
    arena.register_shape(1, 2);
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
    arena.register_shape(1, 5);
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
fn only_a_widening_for_a_value_keeps_the_shape_wide() {
    let mut arena = ValueArena::default();
    arena.register_shape(1, 8);
    let values = [
        Value::integer(1),
        Value::heap(17),
        Value::TRUE,
        Value::NULL,
        Value::integer(-3),
        Value::FALSE,
        Value::integer(9),
        Value::NULL,
    ];
    let run = arena.with_values(1, &values);
    let narrow = arena
        .narrow_into_released(run)
        .expect("narrow values narrow");
    // An added property widens structurally: the shape still narrows.
    let wide = arena.widen(narrow);
    let narrow = arena
        .narrow_into_released(wide)
        .expect("a structural widening leaves the shape narrowable");
    let wide = arena.widen_for_value(narrow);
    assert!(arena.narrow_into_released(wide).is_none());
}

#[test]
fn snapshot_preserves_offsets_free_ranges_and_value_bits_after_compaction() {
    let mut arena = ValueArena::default();
    arena.register_shape(1, 3);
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

/// The calls that reach arena words without a decode: a flat read or write at a run's start, the
/// arena's base address, or the address of a slot. Outside `staged` and `value_vec`, each is a
/// second reader of the encoding `encode_slot` and `decode_slot` own.
const RAW_WORD_ACCESS: &[&str] = &[
    "get_flat_at(",
    "set_flat_at(",
    "set_flat_unchecked(",
    "flat_mut_ptr_unchecked(",
    "values_base(",
    "native_values(",
    "native_property_values(",
    "arena_values_base(",
];

/// Raw arena word accesses per production file outside `staged` and `value_vec`. The counts only
/// go down; a new access belongs in `staged` or `value_vec`, or goes through `decode_slot`.
const RAW_WORD_ACCESS_ALLOWED: &[(&str, usize)] = &[
    ("heap.rs", 5),
    ("heap/access.rs", 2),
    ("heap/store_gate.rs", 3),
    ("vm/dispatch_fast.rs", 1),
    ("vm/loop_tier.rs", 1),
    ("vm/object.rs", 4),
    ("vm/primitive_bench.rs", 1),
];

/// Whether `file` (relative to `src`) holds only tests: a `tests` or `*_tests` module file or directory.
fn holds_only_tests(file: &str) -> bool {
    file.split('/')
        .map(|part| part.strip_suffix(".rs").unwrap_or(part))
        .any(|part| part == "tests" || part.ends_with("_tests"))
}

/// The raw word accesses of every production file outside `staged` and `value_vec`.
fn raw_word_accesses() -> std::collections::BTreeMap<String, usize> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![root.clone()];
    let mut found = std::collections::BTreeMap::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let file = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if !file.ends_with(".rs")
                || file.starts_with("staged/")
                || file.starts_with("value_vec")
                || holds_only_tests(&file)
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let code = source.split("\n#[cfg(test)]\nmod ").next().unwrap();
            let code = code.split("#[cfg(test)]\nmod ").next().unwrap();
            let count: usize = RAW_WORD_ACCESS
                .iter()
                .map(|call| code.matches(call).count())
                .sum();
            if count != 0 {
                found.insert(file, count);
            }
        }
    }
    found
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
            go through `decode_slot` and `encode_slot`, or `staged`"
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

/// Every value a slot of owner type `ty` holds, per type: encoding then decoding returns the value.
#[test]
fn a_slot_word_decodes_to_the_value_it_encodes() {
    let numbers = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        2_147_483_647.0,
        2_147_483_648.0,
        -2_147_483_648.0,
        -2_147_483_649.0,
        1e300,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::MIN_POSITIVE,
        4_503_599_627_370_496.0,
    ];
    let integers = [0, 1, -1, i32::MAX, i32::MIN, 1 << 30];
    for ty in SlotType::ALL.iter().copied() {
        let values = numbers
            .map(Value::number)
            .into_iter()
            .chain(integers.map(Value::integer))
            .chain([
                Value::NULL,
                Value::UNDEFINED,
                Value::TRUE,
                Value::direct_object(3),
                Value::direct_string(3),
                Value::DELETED,
            ]);
        for value in values.filter(|value| {
            crate::typed_ir::Type::immediate(*value).is_subtype(ty.ty()) || ty == SlotType::Tagged
        }) {
            assert_eq!(
                decode_slot(ty, encode_slot(ty, value)),
                value,
                "{ty:?} {value:?}"
            );
        }
    }
    // A NaN carrying a payload is no word a Number slot holds: the canonical NaN is.
    assert!(
        encode_slot(
            SlotType::Number,
            Value::number(f64::from_bits(0xfff8_dead_beef_0001))
        )
        .as_number()
        .is_some_and(f64::is_nan)
    );
}

/// A Number slot holds the IEEE double of its Number, an integer as the integral double.
#[test]
fn a_number_slot_holds_raw_doubles_that_keep_their_identity_when_read() {
    let word = encode_slot(SlotType::Number, Value::integer(7));
    assert_eq!(word.to_bits(), 7.0_f64.to_bits());
    assert_eq!(decode_slot(SlotType::Number, word), Value::integer(7));
    assert_ne!(Value::number(-0.0).to_bits(), Value::integer(0).to_bits());
    assert_eq!(
        decode_slot(
            SlotType::Number,
            encode_slot(SlotType::Number, Value::number(-0.0))
        )
        .to_bits(),
        (-0.0_f64).to_bits()
    );
    // 2^31 is no int32: it stays a double through the round trip, and an integral double that is
    // one comes back as the int32 every other Number slot holds, so `===` and index tests agree.
    assert_eq!(
        decode_slot(SlotType::Number, Value::number(2_147_483_648.0)).as_int(),
        None
    );
    assert_eq!(
        decode_slot(SlotType::Number, Value::number(3.0)).as_int(),
        Some(3)
    );
    assert_eq!(
        decode_slot(SlotType::Number, Value::from_bits(3.0_f64.to_bits())).as_int(),
        Some(3)
    );
}

#[test]
fn reserved_young_runs_grow_in_place_until_their_reservation_or_cycle_ends() {
    let mut arena = ValueArena::default();
    for length in 1..=11 {
        arena.register_shape(length, length as usize);
    }
    // No nursery yet: a reservation never grows the arena.
    assert_eq!(arena.young_reserved_run(10), None);
    let _first = arena
        .young_run_padded(
            &[
                Value::number(0.5),
                Value::UNDEFINED,
                Value::UNDEFINED,
                Value::UNDEFINED,
            ],
            1,
            1,
        )
        .unwrap();
    let start = arena.young_reserved_run(10).unwrap();
    let mut run = ValueVec {
        start,
        auxiliary: 0,
    };
    // A run taken after it: growth cannot bump the nursery's top in place.
    let _next = arena
        .young_run_padded(
            &[
                Value::number(1.5),
                Value::UNDEFINED,
                Value::UNDEFINED,
                Value::UNDEFINED,
            ],
            1,
            1,
        )
        .unwrap();
    for slot in 0..10 {
        assert!(arena.reserved_room(run, slot + 1));
        arena.push(&mut run, Value::number(slot as f64), slot as u32 + 1, 0);
        run.set_auxiliary(slot as u32 + 1);
        assert_eq!(
            run.start(),
            start as usize,
            "the run grows within its reservation"
        );
    }
    assert!(!arena.reserved_room(run, 11));
    // Every other reader takes the capacity of the length: 10 values fill their class.
    assert_eq!(arena.vector_stats(run), (10, 10));
    for slot in 0..10 {
        assert_eq!(arena.get(run, slot).unwrap().as_number(), Some(slot as f64));
    }
    // Past the reservation the run moves, as any growth does.
    arena.push(&mut run, Value::number(10.0), 11, 0);
    run.set_auxiliary(11);
    assert_ne!(run.start(), start as usize);
    assert_eq!(arena.get(run, 10).unwrap().as_number(), Some(10.0));
    assert_eq!(arena.get(run, 3).unwrap().as_number(), Some(3.0));
    end_of_cycle_expires_reservations(&mut arena);
}

/// The end of a young cycle ends every reservation: once the next cycle's runs cover a
/// reserved start again, it has no room past its class.
fn end_of_cycle_expires_reservations(arena: &mut ValueArena) {
    let again = arena.young_reserved_run(10).unwrap();
    assert!(arena.reserved_room(
        ValueVec {
            start: again,
            auxiliary: 0
        },
        10
    ));
    arena.finish_young_cycle();
    while arena.young_runs().top <= again as usize {
        arena
            .young_run_padded(
                &[
                    Value::number(2.5),
                    Value::UNDEFINED,
                    Value::UNDEFINED,
                    Value::UNDEFINED,
                ],
                1,
                1,
            )
            .unwrap();
    }
    assert!(arena.holds_young_run(ValueVec {
        start: again,
        auxiliary: 0
    }));
    assert!(!arena.reserved_room(
        ValueVec {
            start: again,
            auxiliary: 0
        },
        5
    ));
}

/// The four words of a young run whose first number is `n`.
fn young_values(n: f64) -> [Value; 4] {
    [
        Value::number(n),
        Value::number(n + 0.5),
        Value::number(n + 0.25),
        Value::UNDEFINED,
    ]
}

/// A young run of `young_values(n)` padded to the nursery's class, owned by one survivor slot.
fn young_run(arena: &mut ValueArena, n: f64) -> ValueVec {
    ValueVec {
        start: arena.young_run_padded(&young_values(n), 3, 1).unwrap(),
        auxiliary: 1,
    }
}

/// The next cycle's runs reuse the reclaimed range above the survivors; a survivor takes a released run
/// of its class before the floor; a range that no longer ends the arena serves young runs up to its end.
fn reclaimed_ranges_are_reused(arena: &mut ValueArena, floor: usize, released: ValueVec) {
    // The next cycle's runs reuse the reclaimed range above the survivors.
    assert_eq!(
        young_run(&mut arena, 20.0).start(),
        floor + 2 * MIN_CAPACITY
    );
    // A survivor takes a released run of its class before the floor.
    arena.release(released);
    let mut survivor = young_run(&mut arena, 30.0);
    arena.evacuate_young(&mut survivor, false);
    assert_eq!(survivor.start(), floor);
    assert_eq!(arena.get(survivor, 1).unwrap().as_number(), Some(30.5));
    // A range that no longer ends the arena serves young runs up to its end, then ordinary
    // runs take over; one a compaction emptied starts again at the arena's end.
    let _ = arena.with_values(1, &[Value::number(1.0); 5][..3]);
    arena.finish_young_cycle();
    let kept = young_run(&mut arena, 50.0);
    assert!(arena.holds_young_run(kept), "the range stays");
    let overflows = (0..NURSERY_GROWTH).any(|n| {
        let run = young_run(&mut arena, n as f64);
        !arena.holds_young_run(run)
    });
    assert!(
        overflows,
        "a range that cannot grow overflows into ordinary runs"
    );
    let length = arena.stats().0;
    arena.finish_compaction(length);
    assert_eq!(young_run(&mut arena, 60.0).start(), length);
}
