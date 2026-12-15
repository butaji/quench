use super::*;

fn with_doubles(test: impl FnOnce()) {
    TEST_DOUBLES.set(true);
    test();
    TEST_DOUBLES.set(false);
}

#[test]
fn a_number_pushed_to_an_empty_backing_makes_it_double() {
    let mut arena = ElementArena::new().unwrap();
    with_doubles(|| {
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

/// An Int32 run of three values whose index 1 has taken a double, so it is a double run.
fn double_run(arena: &mut ElementArena) -> ArrayElements {
    let mut elements = ArrayElements::from_slice(
        arena,
        &[Value::integer(1), Value::integer(-2), Value::integer(3)],
    );
    assert!(elements.replace_in_place(arena, 1, Value::number(2.5)));
    assert!(elements.is_double(arena));
    elements
}

#[test]
fn an_int32_backing_turns_double_on_its_first_other_number() {
    with_doubles(|| {
        let mut arena = ElementArena::new().unwrap();
        let elements = double_run(&mut arena);
        assert_eq!(
            elements.to_vec(&arena),
            vec![Value::integer(1), Value::number(2.5), Value::integer(3)]
        );
    });
}

#[test]
fn double_numbers_keep_the_backing_double() {
    with_doubles(|| {
        let mut arena = ElementArena::new().unwrap();
        let mut elements = double_run(&mut arena);
        // Numbers keep it double: NaN reads canonical, -0 keeps its sign.
        assert!(elements.replace_in_place(&mut arena, 0, Value::number(f64::NAN)));
        assert!(elements.replace_in_place(&mut arena, 2, Value::number(-0.0)));
        assert!(elements.get(&arena, 0).unwrap().as_number().unwrap().is_nan());
        assert!(elements.get(&arena, 2).unwrap().as_number().unwrap().is_sign_negative());
        assert!(elements.is_double(&arena));
    });
}

#[test]
fn another_value_leaves_the_write_to_make_mut_which_makes_it_generic() {
    with_doubles(|| {
        let mut arena = ElementArena::new().unwrap();
        let mut elements = double_run(&mut arena);
        assert!(!elements.replace_in_place(&mut arena, 1, Value::NULL));
        elements.make_mut(&mut arena).set(&mut arena, 1, Value::NULL);
        assert!(!elements.is_double(&arena));
        assert_eq!(elements.get(&arena, 1), Some(Value::NULL));
    });
}

#[test]
fn a_shared_double_backing_copies_as_double_and_a_hole_reads_as_deleted() {
    let mut arena = ElementArena::new().unwrap();
    with_doubles(|| {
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
        arena.elements_mut(elements.run())[1] = Value::DELETED.to_bits();
        arena.header_mut(elements.run()).others = 1;
        assert_eq!(elements.get(&arena, 1), Some(Value::DELETED));
        assert!(elements.replace_in_place(&mut arena, 1, Value::integer(7)));
        assert_eq!(elements.others_count(&arena), 0);
        assert_eq!(elements.get(&arena, 1), Some(Value::integer(7)));
    });
}

#[test]
fn double_kind_stays_off_without_its_switch() {
    let mut arena = ElementArena::new().unwrap();
    let mut elements = ArrayElements::from_slice(&mut arena, &[Value::integer(1)]);
    assert!(elements.replace_in_place(&mut arena, 0, Value::number(0.5)));
    assert!(!elements.is_double(&arena));
    assert!(!ArrayElements::new().push_double(&mut arena, Value::number(0.5), &mut 0));
}

#[test]
fn double_room_keeps_the_kind_and_the_hole_count() {
    let mut arena = ElementArena::new().unwrap();
    with_doubles(|| {
        let mut elements = ArrayElements::new();
        assert!(elements.push_double(&mut arena, Value::number(0.5), &mut 0));
        let capacity = elements.capacity(&arena);
        elements.reserve_double(&mut arena, capacity);
        assert!(elements.is_double(&arena) && elements.capacity(&arena) > capacity);
        assert_eq!(
            (elements.len(&arena), elements.others_count(&arena)),
            (1, 0)
        );
        assert_eq!(elements.get(&arena, 0), Some(Value::number(0.5)));
    });
}
