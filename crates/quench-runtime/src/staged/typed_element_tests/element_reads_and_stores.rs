//! Staged typed element tests: element reads and stores.

use super::*;

#[test]
fn a_read_converts_each_kinds_element_to_its_number() {
    for kind in KINDS {
        let mut bytes = pattern(kind);
        for index in 0..3 {
            let expected = read(kind, &bytes[index * kind.width()..]);
            let word = run(kind, &mut bytes, (index as i32, 0.0), READ).expect("an element reads");
            assert_eq!(word, expected.to_bits(), "{kind:?}[{index}]");
        }
    }
}

#[test]
fn a_read_leaves_past_the_elements_at_a_negative_index_and_for_a_kind_without_a_native_element() {
    for kind in KINDS {
        let mut bytes = pattern(kind);
        for key in [3, i32::MAX, -1, i32::MIN] {
            assert_eq!(
                run(kind, &mut bytes, (key, 0.0), READ),
                None,
                "{kind:?}[{key}]"
            );
        }
    }
    let mut bytes = [0_u8; 16];
    let view = TypedView {
        values: bytes.as_mut_ptr() as u64,
        length: 1,
        kind: ViewKind::Dynamic(Kind::BigInt64 as u64),
        within: false,
    };
    let mut frame = Typed {
        registers: [0, Value::integer(0).to_bits(), 0],
        view,
    };
    assert!(matches!(
        step(&mut Concrete::new(std::ptr::null()), &mut frame, READ),
        Step::Unresolved
    ));
}

const STORE_CASES: [f64; 16] = [
    0.0,
    -0.0,
    1.5,
    -1.5,
    127.5,
    255.5,
    256.0,
    300.7,
    65537.0,
    4294967297.0,
    -2147483649.0,
    0.1,
    1e300,
    f32::MAX as f64 * 2.0,
    f64::INFINITY,
    f64::NAN,
];

#[test]
fn a_proved_run_matches_single_elements_in_both_directions() {
    for kind in KINDS {
        let native = NativeKind::new(kind).unwrap();
        let mut bytes = vec![0; kind.width() * STORE_CASES.len()];
        let last = STORE_CASES.len() - 1;
        let mut out = [0.0; STORE_CASES.len()];
        // SAFETY: both runs visit each element of the exclusive buffer once.
        unsafe {
            native.store_run(
                bytes.as_mut_ptr(),
                last as isize,
                -1,
                STORE_CASES.into_iter(),
            );
            native.load_run(bytes.as_ptr(), 0, 1, &mut out);
        }
        for (k, actual) in out.iter().enumerate() {
            let field = &bytes[k * kind.width()..][..kind.width()];
            assert_eq!(
                field,
                written(kind, STORE_CASES[last - k]),
                "{kind:?} at {k}"
            );
            assert_eq!(
                actual.to_bits(),
                read(kind, field).to_bits(),
                "{kind:?} at {k}"
            );
        }
    }
}

#[test]
fn a_store_converts_the_number_to_each_kinds_element_and_leaves_its_neighbours() {
    for kind in KINDS {
        for number in STORE_CASES {
            let mut bytes = pattern(kind);
            let (before, width) = (bytes.clone(), kind.width());
            assert_eq!(
                run(kind, &mut bytes, (1, number), WRITE),
                Some(number.to_bits()),
                "{kind:?} stores {number}"
            );
            let mut expected = before.clone();
            expected[width..2 * width].copy_from_slice(&written(kind, number));
            assert_eq!(bytes, expected, "{kind:?} stores {number}");
        }
    }
}

#[test]
fn a_published_views_proof_reads_each_kinds_elements_through_a_site_kind_or_the_records() {
    for kind in KINDS {
        let (mut heap, bytes) = (Heap::new(), pattern(kind));
        let array = typed_array(&mut heap, kind, bytes.clone());
        let native = NativeKind::new(kind).expect("a native kind");
        for access in [
            ViewAccess::READ,
            ViewAccess {
                kind: Some(native),
                writable: false,
            },
            ViewAccess {
                kind: Some(native),
                writable: true,
            },
        ] {
            let view =
                proved(&mut heap, array, access).expect("a published view of the kind proves");
            assert_eq!(view.length, 3, "{kind:?}");
            assert_eq!(
                matches!(view.kind, ViewKind::Static(_)),
                access.kind.is_some(),
                "{kind:?}: a site kind folds"
            );
            for index in 0..3 {
                let word = typed_read(&mut Concrete::new(std::ptr::null()), view, index, ())
                    .expect("an element reads");
                assert_eq!(
                    word,
                    read(kind, &bytes[index as usize * kind.width()..]).to_bits(),
                    "{kind:?}[{index}]"
                );
            }
        }
    }
}

#[test]
fn the_proof_refuses_another_kind_shared_bytes_to_a_store_a_stale_or_withdrawn_view_and_any_other_value()
 {
    let mut heap = Heap::new();
    assert!(
        proof(&heap, Value::integer(1), ViewAccess::READ).is_none(),
        "no typed array yet: no table"
    );
    let array = typed_array(&mut heap, Kind::Float64, pattern(Kind::Float64));
    let site = |kind| ViewAccess {
        kind: NativeKind::new(kind),
        writable: false,
    };
    assert!(
        proof(&heap, array.0, ViewAccess::READ).is_none(),
        "an unpublished view"
    );
    assert!(proved(&mut heap, array, site(Kind::Float64)).is_some());
    assert!(
        proved(&mut heap, array, site(Kind::Int32)).is_none(),
        "another kind"
    );
    refused_after_publication(&mut heap, array);
    let plain = heap.alloc_array(crate::heap::ArrayObject::new(
        Object::new(Value::NULL),
        Vec::<Value>::new(),
    ));
    for other in [
        Value::integer(1),
        Value::number(1.5),
        Value::UNDEFINED,
        array.1,
        plain,
    ] {
        assert!(proof(&heap, other, ViewAccess::READ).is_none(), "{other:?}");
    }
}

/// The refusals of a published view: a store through shared bytes, a read after a buffer event,
/// and a read of a withdrawn view.
fn refused_after_publication(heap: &mut Heap, array: (Value, Value)) {
    publish(heap, array, false);
    assert!(
        proof(
            heap,
            array.0,
            ViewAccess {
                writable: true,
                kind: NativeKind::new(Kind::Float64),
            }
        )
        .is_none(),
        "a store through shared bytes"
    );
    publish(heap, array, true);
    drop(BufferBytes::default());
    assert!(
        proof(heap, array.0, ViewAccess::READ).is_none(),
        "a buffer event since the publication"
    );
    let Some(Cell::TypedArray { object, .. }) = heap.get_mut(array.0) else {
        unreachable!("a typed array")
    };
    object.native.retract();
    assert!(
        proof(heap, array.0, ViewAccess::READ).is_none(),
        "a withdrawn view"
    );
}

#[test]
fn an_integer_kinds_element_reads_as_its_int32_word_inside_its_range_and_other_kinds_decline() {
    for kind in KINDS {
        let (mut heap, bytes) = (Heap::new(), pattern(kind));
        let array = typed_array(&mut heap, kind, bytes.clone());
        let native = NativeKind::new(kind).expect("a native kind");
        let view = proved(
            &mut heap,
            array,
            ViewAccess {
                kind: Some(native),
                writable: false,
            },
        )
        .expect("a published view of the kind proves");
        for index in 0..3 {
            let number = read(kind, &bytes[index as usize * kind.width()..]);
            let word = typed_read_integer(&mut Concrete::new(std::ptr::null()), view, index, ());
            assert_eq!(word.is_some(), native.is_int32(), "{kind:?}");
            if let Some(word) = word {
                assert_eq!(f64::from(word as u32 as i32), number, "{kind:?}[{index}]");
            }
            if let Some(range) = native.element_type().int_range() {
                assert!(
                    range.contains(IntRange::singleton(number as i64)),
                    "{kind:?}[{index}] = {number} in {range:?}"
                );
            }
        }
    }
}
