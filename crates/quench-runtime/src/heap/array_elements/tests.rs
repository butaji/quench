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
    let mut arena = ElementArena::new().unwrap();
    let mut elements =
        ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::number(0.5)]);
    elements
        .make_mut(&mut arena)
        .set_others(&mut arena, OTHERS_UNKNOWN);
    let values = elements.unique_values(&mut arena).unwrap();
    for value in [Value::number(1.5), Value::integer(2)] {
        // SAFETY: the backing remains unique and the index is below its length.
        unsafe { crate::staged::elements::concrete_replace_element(values.as_ptr(), 1, value) };
        assert_eq!(elements.values_cow(&arena)[1], value);
        assert_eq!(elements.others_count(&arena), OTHERS_UNKNOWN);
        assert!(!elements.holds_only_int32(&arena));
    }
}

#[test]
fn array_counter_unknown_survives_unique_mutations() {
    let mut arena = ElementArena::new().unwrap();
    let mutations: [(&str, fn(&mut UniqueElements, &mut ElementArena)); 4] = [
        ("set", |elements, arena| {
            elements.set(arena, 0, Value::integer(3))
        }),
        ("fill", |elements, arena| {
            elements.fill(arena, 0..2, Value::integer(0))
        }),
        ("copy", |elements, arena| {
            elements.copy_from(arena, 0, &[Value::integer(0), Value::number(2.5)])
        }),
        ("truncate", |elements, arena| elements.truncate(arena, 0)),
    ];
    for (name, mutate) in mutations {
        let mut elements =
            ArrayElements::from_slice(&mut arena, &[Value::number(0.5), Value::number(1.5)]);
        let unique = elements.make_mut(&mut arena);
        unique.set_others(&mut arena, OTHERS_UNKNOWN);
        mutate(unique, &mut arena);
        assert_eq!(elements.others_count(&arena), OTHERS_UNKNOWN, "{name}");
    }
}

#[test]
fn native_layout_matches_header_and_dense_backing() {
    use crate::heap::element_arena::RunHeader;
    use std::mem::{align_of, offset_of, size_of};

    assert_eq!(size_of::<ArrayElements>(), size_of::<u32>());
    assert_eq!(size_of::<RunHeader>() % align_of::<Value>(), 0);
    assert_eq!(
        crate::heap::LENGTH_FROM_VALUES,
        offset_of!(RunHeader, len) as i32 - size_of::<RunHeader>() as i32
    );
    assert_eq!(
        crate::heap::OTHERS_FROM_VALUES,
        offset_of!(RunHeader, others) as i32 - size_of::<RunHeader>() as i32
    );

    let mut arena = ElementArena::new().unwrap();
    let empty = ArrayElements::new();
    assert_eq!(empty.len(&arena), 0);
    assert_eq!(empty.allocated_bytes(&arena), 0);
    let dense = ArrayElements::from_slice(&mut arena, &[Value::integer(7), Value::integer(9)]);
    let mut shared = dense.retain(&mut arena);
    shared
        .make_mut(&mut arena)
        .push(&mut arena, Value::integer(11));
    assert_ne!(shared.run(), dense.run());
    for (elements, len) in [(&dense, 2), (&shared, 3)] {
        let values = arena.elements(elements.run()).as_ptr().cast::<Value>();
        assert_eq!(values, elements.wide_values(&arena).unwrap().as_ptr());
        assert_eq!(elements.len(&arena), len);
    }
}

#[test]
fn in_place_replacements_keep_the_others_count_exact() {
    let mut arena = ElementArena::new().unwrap();
    // An array storage proof's store writes through the backing (`concrete_replace_element`),
    // as an in-place replacement does: the count stays the one authority.
    let mut elements =
        ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::integer(2)]);
    assert!(elements.replace_in_place(&mut arena, 0, Value::number(0.5)));
    assert!(!elements.holds_only_int32(&arena));
    let values = elements
        .unique_values(&mut arena)
        .expect("a unique backing");
    // SAFETY: the backing stays unique and both indices are below its length.
    unsafe {
        crate::staged::elements::concrete_replace_element(values.as_ptr(), 0, Value::integer(3))
    };
    assert!(elements.holds_only_int32(&arena));
    unsafe { crate::staged::elements::concrete_replace_element(values.as_ptr(), 1, Value::NULL) };
    assert!(!elements.holds_only_int32(&arena));
    let shared = elements.retain(&mut arena);
    assert!(!elements.replace_in_place(&mut arena, 1, Value::integer(4)));
    assert!(elements.unique_values(&mut arena).is_none());
    assert_eq!(shared.values_cow(&arena)[1], Value::NULL);
}

#[test]
/// Arrays of only int32 values hold only int32; any other value in them does not.
fn assert_int32_kind_of_fresh_arrays() {
    let mut arena = ElementArena::new().unwrap();
    let ints = |arena: &mut ElementArena| {
        ArrayElements::from_slice(arena, &[Value::integer(1), Value::integer(2)])
    };
    assert!(ints(&mut arena).holds_only_int32(&arena));
    assert!(
        !ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::number(0.5)])
            .holds_only_int32(&arena)
    );
    assert!(ArrayElements::from_fn(&mut arena, 3, |_| Value::integer(0)).holds_only_int32(&arena));
    assert!(
        !ArrayElements::from_fn(&mut arena, 3, |slot| if slot == 2 {
            Value::NULL
        } else {
            Value::integer(0)
        })
        .holds_only_int32(&arena)
    );
}

#[test]
fn every_write_keeps_the_others_count_exact() {
    let mut arena = ElementArena::new().unwrap();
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
        ("set", |elements, arena| {
            elements.set(arena, 0, Value::DELETED)
        }),
        ("push", |elements, arena| {
            elements.push(arena, Value::number(0.5))
        }),
        ("resize", |elements, arena| {
            elements.resize(arena, 4, Value::UNDEFINED)
        }),
        ("fill", |elements, arena| {
            elements.fill(arena, 0..1, Value::TRUE)
        }),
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
fn front_removals_move_the_start_and_growth_reclaims_the_dropped_room() {
    let mut arena = ElementArena::new().unwrap();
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
            queue.values_cow(&arena)[0],
            queue.values_cow(&arena)[23],
            queue.values_cow(&arena)[24]
        ),
        (Value::integer(40), Value::integer(63), Value::NULL)
    );
    assert!(!queue.holds_only_int32(&arena));
}

#[test]
fn front_insertions_take_front_room_and_regrow_with_more() {
    let mut arena = ElementArena::new().unwrap();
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
    deque
        .make_mut(&mut arena)
        .push(&mut arena, Value::integer(32));
    let expected: Vec<Value> = std::iter::once(Value::NULL)
        .chain((-40..=32).map(Value::integer))
        .collect();
    assert_eq!(
        (
            deque.values_cow(&arena).as_ref(),
            deque.holds_only_int32(&arena)
        ),
        (&expected[..], false)
    );
    deque.release(&mut arena);
}

#[test]
fn young_runs_admit_reads_and_copy_out_on_write_clone_or_survival() {
    let mut arena = ElementArena::new().unwrap();
    let values = [Value::integer(1), Value::DELETED, Value::integer(3)];
    let young = |arena: &mut ElementArena| ArrayElements::young(arena, 3, |index| values[index]);
    let mut written = young(&mut arena);
    let run = written.run();
    assert!(written.is_young(&arena) && !written.holds_only_int32(&arena));
    assert_eq!(written.to_vec(&arena), values);
    assert_eq!(
        (written.owner_count(&arena), written.capacity(&arena)),
        (0, 3)
    );
    assert!(written.unique_values(&mut arena).is_none());
    assert!(!written.replace_in_place(&mut arena, 0, Value::integer(9)));
    written
        .make_mut(&mut arena)
        .set(&mut arena, 1, Value::integer(2));
    assert!(!written.is_young(&arena) && written.holds_only_int32(&arena));
    assert_eq!(written.owner_count(&arena), 1);
    assert_ne!(run, written.run());
    assert_eq!(arena.elements(run)[1], Value::DELETED.to_bits());
    let original = young(&mut arena);
    let copy = original.retain(&mut arena);
    assert_eq!(copy.owner_count(&arena), 1);
    assert_eq!(copy.to_vec(&arena), values);
    assert_ne!(copy.run(), original.run());
    let mut survivor = young(&mut arena);
    survivor.survive_nursery(&mut arena);
    assert!(!survivor.is_young(&arena));
    assert_eq!(survivor.owner_count(&arena), 1);
    assert_eq!(survivor.values_cow(&arena).as_ref(), &values[..]);
    let survived = survivor.run();
    survivor.survive_nursery(&mut arena);
    assert_eq!(survivor.run(), survived);
    assert_eq!(survivor.owner_count(&arena), 1);
    let original_run = original.run();
    original.release(&mut arena);
    assert_eq!(arena.elements(original_run)[0], Value::integer(1).to_bits());
}

#[test]
fn shared_backings_copy_on_write_and_empty_arrays_allocate_nothing() {
    let mut arena = ElementArena::new().unwrap();
    let empty = ArrayElements::new();
    assert_eq!(empty.capacity(&arena), 0);
    let mut first = ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::integer(2)]);
    let mut second = first.retain(&mut arena);
    assert_eq!(first.run(), second.run());
    assert_eq!(first.owner_count(&arena), 2);
    second
        .make_mut(&mut arena)
        .push(&mut arena, Value::integer(3));
    assert_ne!(first.run(), second.run());
    assert_eq!(
        first.values_cow(&arena).as_ref(),
        &[Value::integer(1), Value::integer(2)]
    );
    assert_eq!(
        second.values_cow(&arena).as_ref(),
        &[Value::integer(1), Value::integer(2), Value::integer(3)]
    );
    first
        .make_mut(&mut arena)
        .set(&mut arena, 0, Value::integer(9));
    assert_eq!(first.values_cow(&arena)[0], Value::integer(9));

    let mut grown = ArrayElements::new();
    let unique = grown.make_mut(&mut arena);
    for value in 0..10 {
        unique.push(&mut arena, Value::integer(value));
    }
    assert_eq!(unique.remove(&mut arena, 0), Value::integer(0));
    unique.splice(&mut arena, 1..3, &[Value::TRUE]);
    unique.truncate(&mut arena, 4);
    assert_eq!(
        grown.values_cow(&arena).as_ref(),
        &[
            Value::integer(1),
            Value::TRUE,
            Value::integer(4),
            Value::integer(5)
        ]
    );
    let unique = grown.make_mut(&mut arena);
    assert_eq!(unique.pop(&mut arena), Some(Value::integer(5)));
    unique.resize(&mut arena, 6, Value::NULL);
    assert_eq!(&grown.values_cow(&arena)[3..], &[Value::NULL; 3]);
    empty.release(&mut arena);
}

mod doubles;
