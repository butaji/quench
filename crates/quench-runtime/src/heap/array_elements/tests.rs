use super::*;

#[test]
fn array_counter_unknown_is_sticky() {
    for (added, removed) in [
        (0, 0),
        (1, 0),
        (0, 1),
        (1, 1),
        (OTHERS_UNKNOWN - 1, OTHERS_UNKNOWN - 1),
    ] {
        assert_eq!(recounted(OTHERS_UNKNOWN, added, removed), OTHERS_UNKNOWN);
    }
}

#[test]
fn array_counter_exact_updates_do_not_saturate_intermediate_sums() {
    for (before, added, removed) in [
        (0, 3, 0),
        (5, 1, 3),
        (OTHERS_UNKNOWN - 2, 3, 2),
        (OTHERS_UNKNOWN - 1, OTHERS_UNKNOWN - 1, OTHERS_UNKNOWN - 1),
    ] {
        let expected =
            u32::try_from(u64::from(before) - u64::from(removed) + u64::from(added)).unwrap();
        assert_eq!(recounted(before, added, removed), expected);
    }
}

#[test]
fn array_counter_unknown_survives_proved_replacements() {
    let mut arena = ElementArena::default();
    let mut elements =
        ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::number(0.5)]);
    elements
        .make_mut(&mut arena)
        .set_others(&mut arena, OTHERS_UNKNOWN);
    for value in [Value::number(1.5), Value::integer(2)] {
        assert!(elements.replace_in_place(&mut arena, 1, value));
        assert_eq!(elements.get(&arena, 1), Some(value));
        assert_eq!(elements.view(&arena).others(), OTHERS_UNKNOWN);
        assert!(!elements.holds_only_int32(&arena));
    }
}

#[test]
fn array_counter_unknown_survives_unique_mutations() {
    type Mutation = fn(&mut UniqueElements, &mut ElementArena);
    let mutations: [(&str, Mutation); 4] = [
        ("set", |elements, arena| elements.set(arena, 0, Value::integer(3))),
        ("fill", |elements, arena| elements.fill(arena, 0..2, Value::integer(0))),
        ("copy", |elements, arena| {
            elements.copy_from(arena, 0, &[Value::integer(0), Value::number(2.5)])
        }),
        ("truncate", |elements, arena| elements.truncate(arena, 0)),
    ];
    for (name, mutate) in mutations {
        let mut arena = ElementArena::default();
        let mut elements =
            ArrayElements::from_slice(&mut arena, &[Value::number(0.5), Value::number(1.5)]);
        let unique = elements.make_mut(&mut arena);
        unique.set_others(&mut arena, OTHERS_UNKNOWN);
        mutate(unique, &mut arena);
        assert_eq!(elements.view(&arena).others(), OTHERS_UNKNOWN, "{name}");
    }
}

#[test]
fn in_place_replacements_keep_the_others_count_exact() {
    // An array storage proof's store writes through the backing, as an in-place replacement
    // does: the count stays the one authority.
    let mut arena = ElementArena::default();
    let mut elements = ArrayElements::from_fn(&mut arena, 2, |slot| Value::integer(slot as i32 + 1));
    assert!(elements.replace_in_place(&mut arena, 0, Value::number(0.5)));
    assert!(!elements.holds_only_int32(&arena));
    elements
        .make_mut(&mut arena)
        .set(&mut arena, 0, Value::integer(3));
    assert!(elements.holds_only_int32(&arena));
    elements
        .make_mut(&mut arena)
        .set(&mut arena, 1, Value::NULL);
    assert!(!elements.holds_only_int32(&arena));
    let shared = elements.retain(&mut arena);
    assert!(!elements.replace_in_place(&mut arena, 1, Value::integer(4)));
    assert!(elements.unique_values(&mut arena).is_none());
    assert_eq!(shared.get(&arena, 1), Some(Value::NULL));
}

#[test]
/// Arrays of only int32 values hold only int32; any other value in them does not.
fn assert_int32_kind_of_fresh_arrays() {
    let mut arena = ElementArena::default();
    let ints = |arena: &mut ElementArena| {
        ArrayElements::from_slice(arena, &[Value::integer(1), Value::integer(2)])
    };
    let ints_value = ints(&mut arena);
    assert!(ints_value.holds_only_int32(&arena));
    let mixed = ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::number(0.5)]);
    assert!(!mixed.holds_only_int32(&arena));
    let uniform = ArrayElements::from_fn(&mut arena, 3, |_| Value::integer(0));
    assert!(uniform.holds_only_int32(&arena));
    let with_null = ArrayElements::from_fn(&mut arena, 3, |slot| {
        if slot == 2 {
            Value::NULL
        } else {
            Value::integer(0)
        }
    });
    assert!(!with_null.holds_only_int32(&arena));
}

#[test]
fn every_write_keeps_the_others_count_exact() {
    let mut arena = ElementArena::default();
    let ints = |arena: &mut ElementArena| {
        ArrayElements::from_slice(arena, &[Value::integer(1), Value::integer(2)])
    };
    assert_int32_kind_of_fresh_arrays();
    let demotions = demotions();
    for (write, demote) in demotions {
        let mut elements = ints(&mut arena);
        demote(elements.make_mut(&mut arena), &mut arena);
        assert!(!elements.holds_only_int32(&arena), "{write}");
    }
    let mut grown = ints(&mut arena);
    for value in 3..64 {
        grown
            .make_mut(&mut arena)
            .push(&mut arena, Value::integer(value));
    }
    grown
        .make_mut(&mut arena)
        .set(&mut arena, 5, Value::integer(-5));
    assert!(
        grown.holds_only_int32(&arena),
        "int32 writes and growth keep the kind"
    );
    let mut shared = ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::NULL]);
    let mut copy = shared.retain(&mut arena);
    copy.make_mut(&mut arena)
        .set(&mut arena, 1, Value::integer(2));
    assert_eq!(
        (
            shared.holds_only_int32(&arena),
            copy.holds_only_int32(&arena)
        ),
        (false, true),
        "a detached copy counts its own writes"
    );
    shared.make_mut(&mut arena).truncate(&mut arena, 1);
    assert!(
        shared.holds_only_int32(&arena),
        "removing the last other value restores Int32"
    );
    let holey = ints(&mut arena);
    assert_holey_demotions(&mut arena, holey);
    assert!(ArrayElements::new().holds_only_int32(&arena));
}

/// The write each demotion case uses, and the demotion it makes.
fn demotions() -> [(&'static str, fn(&mut UniqueElements, &mut ElementArena)); 6] {
    [
        ("set", |elements, arena| elements.set(arena, 0, Value::DELETED)),
        ("push", |elements, arena| elements.push(arena, Value::number(0.5))),
        ("resize", |elements, arena| elements.resize(arena, 4, Value::UNDEFINED)),
        ("fill", |elements, arena| elements.fill(arena, 0..1, Value::TRUE)),
        ("copy_from", |elements, arena| {
            elements.copy_from(arena, 1, &[Value::NULL])
        }),
        ("splice", |elements, arena| {
            elements.splice(arena, 0..1, &[Value::FALSE])
        }),
    ]
}

/// A holey int32 array stops holding only int32 values once a hole or non-int32 value is written, and holds them again once removed.
fn assert_holey_demotions(arena: &mut ElementArena, mut holey: ArrayElements) {
    holey.make_mut(arena).resize(arena, 4, Value::DELETED);
    assert!(!holey.holds_only_int32(arena));
    for index in [3, 2] {
        holey.make_mut(arena).set(arena, index, Value::integer(0));
    }
    assert!(
        holey.holds_only_int32(arena),
        "filling every hole with int32s restores Int32"
    );
    holey.make_mut(arena).set(arena, 0, Value::number(0.5));
    holey.make_mut(arena).pop(arena);
    assert!(!holey.holds_only_int32(arena));
    holey.make_mut(arena).remove(arena, 0);
    assert!(holey.holds_only_int32(arena));
}

#[test]
fn front_removals_move_the_header_and_growth_reclaims_the_dropped_room() {
    let mut arena = ElementArena::default();
    let mut queue = ArrayElements::from_fn(&mut arena, 64, |index| Value::integer(index as i32));
    let bytes = queue.allocated_bytes(&arena);
    for expected in 0..40 {
        assert_eq!(
            queue.make_mut(&mut arena).remove(&mut arena, 0),
            Value::integer(expected)
        );
    }
    assert_eq!(
        (
            queue.len(&arena),
            queue.capacity(&arena),
            queue.allocated_bytes(&arena)
        ),
        (24, 24, bytes)
    );
    queue.make_mut(&mut arena).push(&mut arena, Value::NULL);
    assert_eq!(
        (
            queue.len(&arena),
            queue.capacity(&arena),
            queue.allocated_bytes(&arena)
        ),
        (25, 64, bytes),
        "a mostly dropped backing compacts in place"
    );
    assert_eq!(
        (
            queue.get(&arena, 0),
            queue.get(&arena, 23),
            queue.get(&arena, 24)
        ),
        (
            Some(Value::integer(40)),
            Some(Value::integer(63)),
            Some(Value::NULL)
        )
    );
    assert!(!queue.holds_only_int32(&arena));
}

#[test]
fn front_insertions_take_front_room_and_regrow_with_more() {
    let mut arena = ElementArena::default();
    let mut deque = ArrayElements::from_fn(&mut arena, 32, |index| Value::integer(index as i32));
    for value in 1..=40 {
        deque
            .make_mut(&mut arena)
            .splice(&mut arena, 0..0, &[Value::integer(-value)]);
    }
    deque.make_mut(&mut arena).remove(&mut arena, 0);
    deque
        .make_mut(&mut arena)
        .splice(&mut arena, 0..0, &[Value::NULL, Value::integer(-40)]);
    deque.make_mut(&mut arena).push(&mut arena, Value::integer(32));
    let expected: Vec<Value> = std::iter::once(Value::NULL)
        .chain((-40..=32).map(Value::integer))
        .collect();
    assert_eq!(deque.to_vec(&arena), expected);
    assert!(!deque.holds_only_int32(&arena));
}

#[test]
fn young_runs_admit_reads_and_copy_out_on_write_or_survival() {
    let mut arena = ElementArena::default();
    let values = [Value::integer(1), Value::DELETED, Value::integer(3)];
    let young = |arena: &mut ElementArena| ArrayElements::young(arena, 3, |index| values[index]);
    let mut written = young(&mut arena);
    assert!(written.is_young(&arena) && !written.holds_only_int32(&arena));
    assert_eq!(
        (
            written.to_vec(&arena),
            written.owner_count(&arena),
            written.capacity(&arena)
        ),
        (values.to_vec(), 0, 3)
    );
    assert!(written.unique_values(&mut arena).is_none());
    assert!(!written.replace_in_place(&mut arena, 0, Value::integer(9)));
    written
        .make_mut(&mut arena)
        .set(&mut arena, 1, Value::integer(2));
    assert!(!written.is_young(&arena) && written.holds_only_int32(&arena));
    assert_eq!(written.owner_count(&arena), 1);
    assert_eq!(
        young(&mut arena).get(&arena, 1),
        Some(Value::DELETED),
        "a write copies the run first"
    );
    let mut survivor = young(&mut arena);
    survivor.survive_nursery(&mut arena);
    assert!(!survivor.is_young(&arena));
    assert_eq!(survivor.owner_count(&arena), 1);
    assert_eq!(survivor.values_cow(&arena).as_ref(), &values[..]);
    survivor.survive_nursery(&mut arena);
    assert_eq!(
        survivor.owner_count(&arena),
        1,
        "an allocation stays where it is"
    );
}

#[test]
fn released_young_storage_is_reused_without_changing_a_retained_copy() {
    let mut arena = ElementArena::default();
    let values = [Value::integer(1), Value::DELETED, Value::integer(3)];
    let original = ArrayElements::young(&mut arena, values.len(), |i| values[i]);
    let run = original.run();
    let copy = original.retain(&mut arena);
    assert_eq!(copy.owner_count(&arena), 1);
    assert_ne!(copy.run(), run);
    original.release(&mut arena);
    let replacement = ArrayElements::young(&mut arena, values.len(), |_| Value::TRUE);
    assert_eq!(replacement.run(), run);
    assert_eq!(copy.to_vec(&arena), values);
}

#[test]
fn shared_backings_copy_on_write_and_empty_arrays_allocate_nothing() {
    let mut arena = ElementArena::default();
    let empty = ArrayElements::new();
    assert_eq!(empty.capacity(&arena), 0);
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

fn with_doubles(test: impl FnOnce()) {
    TEST_DOUBLES.set(true);
    test();
    TEST_DOUBLES.set(false);
}

#[test]
fn a_number_pushed_to_an_empty_backing_makes_it_double() {
    with_doubles(|| {
        let mut arena = ElementArena::default();
        let mut elements = ArrayElements::new();
        let mut grown = 0;
        assert!(elements.push_double(&mut arena, Value::number(0.5), &mut grown));
        assert!(elements.push_double(&mut arena, Value::integer(3), &mut grown));
        for index in 0..10 {
            assert!(elements.push_double(
                &mut arena,
                Value::number(f64::from(index) + 0.25),
                &mut grown
            ));
        }
        assert!(elements.is_double(&arena) && !elements.holds_only_int32(&arena));
        assert_eq!(elements.len(&arena), 12);
        assert_eq!(elements.get(&arena, 1), Some(Value::integer(3)));
        assert_eq!(elements.double_values(&arena).unwrap()[1], 3.0);
        assert_eq!(elements.get(&arena, 0), Some(Value::number(0.5)));
        assert!(elements.wide_values(&arena).is_none());
        assert!(grown >= 12 && elements.capacity(&arena) >= 12);
        // A non-Number leaves it to the generic append, which makes it generic for good.
        assert!(!elements.push_double(&mut arena, Value::UNDEFINED, &mut grown));
        elements
            .make_mut(&mut arena)
            .push(&mut arena, Value::UNDEFINED);
        assert!(!elements.is_double(&arena) && elements.len(&arena) == 13);
        assert_eq!(elements.get(&arena, 1), Some(Value::integer(3)));
        assert!(!elements.push_double(&mut arena, Value::number(1.5), &mut grown));
    });
}

#[test]
fn an_int32_backing_turns_double_on_its_first_other_number() {
    with_doubles(|| {
        let mut arena = ElementArena::default();
        let mut elements = ArrayElements::from_slice(
            &mut arena,
            &[Value::integer(1), Value::integer(-2), Value::integer(3)],
        );
        assert!(elements.replace_in_place(&mut arena, 1, Value::number(2.5)));
        assert!(elements.is_double(&arena));
        assert_eq!(
            elements.to_vec(&arena),
            vec![Value::integer(1), Value::number(2.5), Value::integer(3)]
        );
        // Numbers keep it double: NaN reads canonical, -0 keeps its sign.
        assert!(elements.replace_in_place(&mut arena, 0, Value::number(f64::NAN)));
        assert!(elements.replace_in_place(&mut arena, 2, Value::number(-0.0)));
        assert!(elements
            .get(&arena, 0)
            .unwrap()
            .as_number()
            .unwrap()
            .is_nan());
        assert!(
            elements
                .get(&arena, 2)
                .unwrap()
                .as_number()
                .unwrap()
                .is_sign_negative()
        );
        // Another value leaves the write to `make_mut`, which makes it generic.
        assert!(!elements.replace_in_place(&mut arena, 1, Value::NULL));
        elements.make_mut(&mut arena).set(&mut arena, 1, Value::NULL);
        assert!(!elements.is_double(&arena));
        assert_eq!(elements.get(&arena, 1), Some(Value::NULL));
    });
}

#[test]
fn a_shared_double_backing_copies_as_double_and_a_hole_reads_as_deleted() {
    with_doubles(|| {
        let mut arena = ElementArena::default();
        let mut elements =
            ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::integer(2)]);
        assert!(elements.replace_in_place(&mut arena, 0, Value::number(0.5)));
        let mut copy = elements.retain(&mut arena);
        // A Number store to a shared double backing copies it as a double backing of its own, then
        // writes it: the copy keeps the kind a proved view read.
        assert!(copy.replace_in_place(&mut arena, 1, Value::number(4.5)));
        assert!(copy.is_double(&arena) && elements.is_double(&arena));
        assert_eq!(elements.get(&arena, 1), Some(Value::integer(2)));
        assert_eq!(copy.get(&arena, 1), Some(Value::number(4.5)));
        // The copy detached, so `elements` owns its double run alone: a test writes a hole word
        // into it and its count of other values.
        // SAFETY: a test writes a hole word into the double backing it owns alone.
        unsafe {
            elements
                .double_ptr_mut(&mut arena)
                .add(1)
                .write(Value::DELETED.to_bits());
        }
        arena.header_mut(elements.run()).others = 1;
        assert_eq!(elements.get(&arena, 1), Some(Value::DELETED));
        assert!(elements.replace_in_place(&mut arena, 1, Value::integer(7)));
        assert_eq!(elements.view(&arena).others(), 0);
        assert_eq!(elements.get(&arena, 1), Some(Value::integer(7)));
    });
}

#[test]
fn double_kind_stays_off_without_its_switch() {
    let mut arena = ElementArena::default();
    let mut elements = ArrayElements::from_slice(&mut arena, &[Value::integer(1)]);
    assert!(elements.replace_in_place(&mut arena, 0, Value::number(0.5)));
    assert!(!elements.is_double(&arena));
    assert!(!ArrayElements::new().push_double(&mut arena, Value::number(0.5), &mut 0));
}

#[test]
fn double_room_keeps_the_kind_and_the_hole_count() {
    with_doubles(|| {
        let mut arena = ElementArena::default();
        let mut elements = ArrayElements::new();
        assert!(elements.push_double(&mut arena, Value::number(0.5), &mut 0));
        let capacity = elements.capacity(&arena);
        elements.reserve_double(&mut arena, capacity);
        assert!(elements.is_double(&arena) && elements.capacity(&arena) > capacity);
        assert_eq!(
            (elements.len(&arena), elements.view(&arena).others()),
            (1, 0)
        );
        assert_eq!(elements.get(&arena, 0), Some(Value::number(0.5)));
    });
}
