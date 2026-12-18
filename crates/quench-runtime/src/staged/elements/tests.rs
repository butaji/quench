use super::super::Concrete;
use super::backing::*;
use super::concrete::*;
use super::view::*;
use super::*;
use crate::Value;
use crate::heap::ElementArena;

#[test]
fn replacing_a_present_number_updates_the_backing_count() {
    let mut arena = ElementArena::default();
    let mut backing = crate::heap::ArrayElements::from_slice(&mut arena, &[Value::integer(1)]);
    let elements = backing.make_mut(&mut arena);
    let values = elements.as_mut_ptr(&mut arena);
    // SAFETY: make_mut gives us a unique backing containing the first element.
    unsafe { concrete_replace_element(values, 0, Value::number(0.5)) };
    assert_eq!(others_of(&mut arena, elements), 1);
    assert_eq!(backing.get(&arena, 0), Some(Value::number(0.5)));
}

#[test]
fn dense_headers_keep_origin_independent_of_length_and_encoding() {
    use crate::heap::{DOUBLE_LEN, LEN_FLAGS_MASK, NARROW_LEN, Origin};

    let mut stage = Concrete::new();
    for origin in [Origin::Zero, Origin::One] {
        for encoding in [0, NARROW_LEN, DOUBLE_LEN] {
            for length in [0, 1, !LEN_FLAGS_MASK] {
                let header = length | encoding | origin.header_bits();
                assert_eq!(
                    length_and_origin(&mut stage, u64::from(header)),
                    (u64::from(length), origin.base() as u64)
                );
            }
        }
    }
}

#[test]
fn entry_views_preserve_origin_and_reject_in_place_encoding_changes() {
    use crate::heap::{DOUBLE_LEN, NARROW_LEN, Origin};

    for origin in [Origin::Zero, Origin::One] {
        let mut stage = Concrete::new();
        let mut values = [Value::integer(17), Value::integer(29), Value::DELETED];
        let base = origin.base() as u64;
        let header = u64::from(origin.header_bits() | 3);
        let pointer = values.as_mut_ptr() as u64;
        let view = entry_view(&mut stage, pointer, header);
        assert_eq!(read_element(&mut stage, view, base, ()), Some(values[0].to_bits()));
        assert_eq!(read_element(&mut stage, view, base + 1, ()), Some(values[1].to_bits()));
        for missing in [base.wrapping_sub(1), base + 2, base + 3] {
            assert_eq!(read_element(&mut stage, view, missing, ()), None);
        }
        for flag in [DOUBLE_LEN, NARROW_LEN] {
            let changed = entry_view(&mut stage, pointer, header | u64::from(flag));
            assert_eq!(read_element(&mut stage, changed, base, ()), None);
            assert_eq!(replace_present(&mut stage, changed, base, 0, ()), None);
        }
        assert_eq!(values[0], Value::integer(17));
    }
}

fn span_keys() -> [Value; 14] {
    [
        Value::integer(i32::MIN),
        Value::integer(-1),
        Value::integer(0),
        Value::integer(1),
        Value::integer(2),
        Value::integer(3),
        Value::integer(i32::MAX),
        Value::number(0.25),
        Value::number(-0.0),
        Value::NAN,
        Value::NULL,
        Value::UNDEFINED,
        Value::TRUE,
        Value::direct_object(1),
    ]
}

#[test]
fn a_span_checks_the_full_key_before_addressing_either_origin() {
    let values = [Value::TRUE, Value::FALSE];
    let mut stage = Concrete::new();
    for origin in [0, 1] {
        let view = DenseView {
            values: values.as_ptr() as u64,
            length: values.len() as u64,
            packed: false,
            within: false,
            uncounted: false,
            encoding: DenseEncoding::Tagged(Some(origin as u64)),
        };
        for key in span_keys() {
            let expected = key.as_int()
                .and_then(|n| n.checked_sub(origin))
                .and_then(|i| values.get(i as usize))
                .map(|v| v.to_bits());
            let (span, index) = super::super::element_rows::span_access(&mut stage, view, key.to_bits());
            assert_eq!(read_element(&mut stage, span, index, ()), expected, "{origin} {key:?}");
        }
    }
}

#[test]
fn backing_reads_share_bounds_and_holes_across_encodings() {
    use crate::heap::{DOUBLE_LEN, NARROW_LEN, Origin};

    let value = Value::integer(-7);
    let wide = [Value::NULL, Value::DELETED, value];
    let narrow = wide.map(|word| word.to_narrow().unwrap());
    let doubles = [
        0.5_f64.to_bits(),
        Value::DELETED.to_bits(),
        (-7.0_f64).to_bits(),
    ];
    for origin in [Origin::Zero, Origin::One] {
        let base = origin.base() as u64;
        for (values, flags, first, last) in [
            (wide.as_ptr() as u64, 0, Value::NULL, value),
            (narrow.as_ptr() as u64, NARROW_LEN, Value::NULL, value),
            // A one-based double run preserves the number's raw bits.
            (
                doubles.as_ptr() as u64,
                DOUBLE_LEN,
                Value::number(0.5),
                if base == 0 {
                    value
                } else {
                    Value::from_bits(doubles[2])
                },
            ),
        ] {
            let header = u64::from(flags | origin.header_bits() | 3);
            let read =
                |i| inline_backing::backed_element(&mut Concrete::new(), values, header, i, ());
            assert_eq!(read(base.wrapping_sub(1)), None);
            assert_eq!(read(base), Some(first.to_bits()));
            assert_eq!(read(base + 1), None);
            assert_eq!(read(base + 2), Some(last.to_bits()));
            assert_eq!(read(base + 3), None);
        }
    }
}

#[test]
fn a_dense_element_reads_present_values_and_leaves_past_the_backing_or_at_a_hole() {
    let elements = [Value::number(1.5), Value::DELETED, Value::UNDEFINED];
    let read = |index| concrete_dense_element(&elements, index).map(Value::to_bits);
    assert_eq!(read(0), Some(Value::number(1.5).to_bits()));
    assert_eq!(read(1), None, "a hole leaves");
    assert_eq!(read(2), Some(Value::UNDEFINED.to_bits()));
    assert_eq!(read(3), None, "past the backing leaves");
}

#[test]
fn a_packed_view_reads_a_hole_as_the_value_its_consumer_rejects_and_still_leaves_past_the_backing()
{
    let elements = [Value::number(1.5), Value::DELETED];
    let view = |packed| DenseView {
        values: elements.as_ptr() as u64,
        length: elements.len() as u64,
        packed,
        within: false,
        uncounted: false,
        encoding: DenseEncoding::Tagged(None),
    };
    let read = |packed, index| {
        read_element(
            &mut Concrete::new(),
            view(packed),
            index,
            (),
        )
    };
    assert_eq!(read(false, 1), None, "an unpacked read leaves at a hole");
    assert_eq!(
        read(true, 1),
        Some(Value::DELETED.to_bits()),
        "a packed read has no hole test"
    );
    assert_eq!(read(true, 0), Some(Value::number(1.5).to_bits()));
    assert_eq!(read(true, 2), None, "past the backing leaves either way");
}

fn double_view(words: &mut [u64]) -> DenseView<u64> {
    DenseView {
        values: words.as_mut_ptr() as u64,
        length: 3,
        packed: true,
        within: false,
        encoding: DenseEncoding::Header(u64::from(crate::heap::DOUBLE_LEN)),
        uncounted: false,
    }
}

#[test]
fn dense_read_shares_the_load_before_decoding() {
    let mut trace = crate::staged::trace::Trace::default();
    let view = DenseView {
        values: trace.constant(0),
        length: trace.constant(2),
        packed: false,
        within: false,
        encoding: DenseEncoding::Header(trace.constant(0)),
        uncounted: false,
    };
    let index = trace.constant(1);
    read_element(&mut trace, view, index, ()).unwrap();
    let ops = trace.ops;
    let load = ops.iter().position(|op| op.starts_with("load_u64 ")).unwrap();
    assert_eq!(ops.iter().filter(|op| op.starts_with("load_u64 ")).count(), 1);
    assert!(ops[..load].iter().any(|op| op.starts_with("guard ")));
    let branch = ops.iter().position(|op| op.starts_with("choose ")).unwrap();
    assert!(ops[load..branch].iter().any(|op| op.starts_with("guard ")));
}

#[test]
fn dense_views_preserve_holes_and_numeric_origin() {
    let hole = Value::DELETED.to_bits();
    let raw = 3.0_f64.to_bits();
    let words = [raw, hole, (-0.0_f64).to_bits()];
    for origin in [0, 1] {
        for packed in [false, true] {
            for within in [false, true] {
                for double in [false, true] {
                    let header = 3 | (origin << crate::heap::Origin::header_shift())
                        | if double { u64::from(crate::heap::DOUBLE_LEN) } else { 0 };
                    let mut view = from_backing(
                        &mut Concrete::new(), words.as_ptr() as u64, header, (),
                    ).unwrap();
                    view.packed = packed;
                    view.within = within;
                    assert_eq!(view.length, 3);
                    let read = |i| read_element(&mut Concrete::new(), view, i, ());
                    let first = if double && origin == 0 { Value::integer(3).to_bits() } else { raw };
                    assert_eq!(read(origin), Some(first));
                    assert_eq!(read(origin + 1), (packed && !double).then_some(hole));
                    assert_eq!(read(origin + 2), Some(words[2]));
                    if !within {
                        assert_eq!(read(origin.wrapping_sub(1)), None);
                        assert_eq!(read(origin + 3), None);
                    }
                }
            }
        }
    }
}

#[test]
fn a_double_view_reads_numbers_canonically_and_replaces_numbers_as_binary64() {
    let mut words = [3.0f64.to_bits(), Value::DELETED.to_bits(), 0.5f64.to_bits()];
    let view = double_view(&mut words);
    let mut stage = Concrete::new();
    assert_eq!(
        read_element(&mut stage, view, 0, ()),
        Some(Value::integer(3).to_bits()),
        "a whole double reads as its int32"
    );
    assert_eq!(
        read_element(&mut stage, view, 1, ()),
        None,
        "a hole leaves even through a packed view"
    );
    assert_eq!(
        read_element(&mut stage, view, 2, ()),
        Some(Value::number(0.5).to_bits())
    );
    assert_eq!(
        read_element(&mut stage, view, 3, ()),
        None,
        "past the backing leaves"
    );
    assert!(
        replace_present(&mut stage, view, 2, Value::integer(1).to_bits(), ()).is_some(),
        "an int32 writes its binary64"
    );
    assert_eq!(words[2], 1.0f64.to_bits());
    assert!(
        replace_present(&mut stage, view, 1, Value::number(2.5).to_bits(), ()).is_none(),
        "a hole is no present element"
    );
    assert!(replace_present(&mut stage, view, 2, Value::number(2.5).to_bits(), ()).is_some());
    assert_eq!(words[2], 2.5f64.to_bits());
}

/// `append_element` on `Concrete` over `elements`' own backing, with its room.
fn append(
    arena: &mut ElementArena,
    elements: &mut crate::heap::UniqueElements,
    index: usize,
    value: Value,
) -> Option<u64> {
    let (length, capacity) = (elements.len(&*arena) as u64, elements.capacity(&*arena) as u64);
    let values = elements.as_mut_ptr(arena) as u64;
    append_element(
        &mut Concrete::new(),
        values,
        length,
        capacity,
        index as u64,
        value.to_bits(),
        (),
    )
}

/// The count of others `elements`' own backing holds.
fn others_of(arena: &mut ElementArena, elements: &mut crate::heap::UniqueElements) -> u64 {
    Concrete::new().load_u32(
        crate::staged::Region::Elements.mutable(),
        elements.as_mut_ptr(arena) as u64,
        crate::staged::elements::from_values(crate::heap::ELEMENT_RUN_OTHERS_OFFSET),
    )
}

#[test]
fn an_append_writes_the_slot_past_the_length_within_room_and_counts_it() {
    let mut arena = ElementArena::default();
    let mut backing = crate::heap::ArrayElements::from_slice(
        &mut arena,
        &[Value::integer(1), Value::number(0.5)],
    );
    let elements = backing.make_mut(&mut arena);
    elements.reserve(&mut arena, 2);
    assert_eq!(others_of(&mut arena, elements), 1);
    assert_eq!(
        append(&mut arena, elements, 3, Value::integer(7)),
        None,
        "past the length leaves"
    );
    assert_eq!(
        append(&mut arena, elements, 1, Value::integer(7)),
        None,
        "below the length leaves"
    );
    assert_eq!(append(&mut arena, elements, 2, Value::integer(7)), Some(3));
    assert_eq!(append(&mut arena, elements, 3, Value::number(2.5)), Some(4));
    assert_eq!(elements.len(&arena), 4);
    assert_eq!(
        others_of(&mut arena, elements),
        2,
        "the double counts, the int32 does not"
    );
    let values = elements.values(&arena);
    assert_eq!(
        concrete_dense_element(values, 2).map(Value::to_bits),
        Some(Value::integer(7).to_bits())
    );
    assert_eq!(
        concrete_dense_element(values, 3).map(Value::to_bits),
        Some(Value::number(2.5).to_bits())
    );
    a_full_backing_leaves_until_its_count_is_unknown(&mut arena, elements);
}

/// The tail of `an_append_writes_the_slot_past_the_length_within_room_and_counts_it`: a full
/// backing leaves, and an unknown count stays unknown across an append.
fn a_full_backing_leaves_until_its_count_is_unknown(
    arena: &mut ElementArena,
    elements: &mut crate::heap::UniqueElements,
) {
    while elements.len(&*arena) < elements.capacity(&*arena) {
        elements.push(arena, Value::integer(0));
    }
    let full = elements.len(&*arena);
    assert_eq!(
        append(arena, elements, full, Value::integer(7)),
        None,
        "a full backing leaves"
    );
    crate::staged::Stage::store_u32(
        &mut Concrete::new(),
        crate::staged::Region::Elements.mutable(),
        elements.as_mut_ptr(arena) as u64,
        crate::staged::elements::from_values(crate::heap::ELEMENT_RUN_OTHERS_OFFSET),
        u64::from(crate::heap::OTHERS_UNKNOWN),
    );
    elements.reserve(arena, 1);
    assert_eq!(
        append(arena, elements, full, Value::number(0.25)),
        Some(full as u64 + 1)
    );
    assert_eq!(
        others_of(arena, elements),
        u64::from(crate::heap::OTHERS_UNKNOWN),
        "an unknown count stays unknown"
    );
}

fn array_with_room(first: Value) -> (crate::heap::Heap, Value, usize) {
    use crate::heap::{ArrayElements, Heap};
    let mut heap = Heap::new();
    let mut backing = ArrayElements::from_slice(&mut heap.element_arena, &[first]);
    let elements = backing.make_mut(&mut heap.element_arena);
    elements.reserve(&mut heap.element_arena, 2);
    let capacity = elements.capacity(&heap.element_arena);
    let array = heap.alloc_fresh_array(Value::NULL, backing);
    (heap, array, capacity)
}

#[test]
fn live_reads_resolve_arrays_without_typed_records() {
    use crate::staged::element_rows::ElementView;
    let (heap, array, _) = array_with_room(Value::integer(9));
    let mut stage = Concrete::reading(&heap);
    let view = live_view(&mut stage, array.to_bits(), false, || panic!("unused directory"));
    let Some(ElementView::Dense(view)) = view else { panic!("expected a dense read") };
    assert_eq!(read_element(&mut stage, view, 0, ()), Some(Value::integer(9).to_bits()));
    assert_eq!(read_element(&mut stage, view, 1, ()), None);
    // A read proof must never authorize a write or an unrelated receiver.
    assert!(live_view(&mut stage, array.to_bits(), true, || None).is_none());
    assert!(live_view(&mut stage, Value::NULL.to_bits(), false, || None).is_none());
}

#[test]
fn an_append_requires_extensibility_even_with_spare_room() {
    let (mut heap, array, capacity) = array_with_room(Value::TRUE);
    assert!(concrete_append_in_room(&mut heap, array, Value::FALSE));
    assert!(capacity > 2);
    heap.set_object_extensible(array, false).unwrap();
    let mut stage = Concrete::reading(&heap);
    let plain = array_backing(&mut stage, array.to_bits(), ()).unwrap();
    assert!(writable_backing(&mut stage, plain, ()).is_some());
    assert!(resizable_backing(&mut stage, plain, ()).is_none());
    assert!(!concrete_append_in_room(&mut heap, array, Value::TRUE));
    assert_eq!(concrete_array_length(&heap, array), Some(Value::integer(2)));
}

#[test]
fn the_interpreter_appends_in_room_and_leaves_references_holes_and_full_backings() {
    let (mut heap, array, capacity) = array_with_room(Value::integer(1));
    assert!(concrete_append_in_room(&mut heap, array, Value::number(2.5)));
    assert!(
        !concrete_append_in_room(&mut heap, array, array),
        "a reference passes the write barrier"
    );
    assert!(
        !concrete_append_in_room(&mut heap, array, Value::DELETED),
        "a hole is no element"
    );
    assert!(
        !concrete_append_in_room(&mut heap, Value::NULL, Value::integer(1)),
        "no array"
    );
    for _ in 2..capacity {
        assert!(concrete_append_in_room(&mut heap, array, Value::integer(0)));
    }
    assert!(!concrete_append_in_room(&mut heap, array, Value::integer(0)));
    let elements = heap
        .array(array)
        .expect("the array")
        .elements(&heap.extras_arena);
    assert_eq!(
        (
            elements.len(&heap.element_arena),
            elements.get(&heap.element_arena, 1)
        ),
        (capacity, Some(Value::number(2.5)))
    );
}

#[test]
fn appending_a_boolean_preserves_the_one_based_origin() {
    let mut arena = ElementArena::default();
    let mut backing = crate::heap::ArrayElements::from_fn_one_based(&mut arena, 1, |_| Value::TRUE);
    let elements = backing.make_mut(&mut arena);
    elements.reserve(&mut arena, 1);
    assert_eq!(append(&mut arena, elements, 1, Value::FALSE), Some(2));
    assert_eq!(others_of(&mut arena, elements), 2);
    assert!(backing.is_one_based(&arena));
    assert_eq!(backing.get(&arena, 1), Some(Value::FALSE));
}

#[test]
fn spare_capacity_cannot_carry_length_into_the_origin_bit() {
    let mut stage = Concrete::new();
    let limit = u64::from(!crate::heap::LEN_FLAGS_MASK);
    for origin in [crate::heap::Origin::Zero, crate::heap::Origin::One] {
        let flagged = limit | u64::from(origin.header_bits());
        let value = Value::TRUE.to_bits();
        assert_eq!(append_at_end(&mut stage, 0, limit, flagged, limit + 1, value, ()), None);
    }
}

#[test]
fn known_append_does_not_reload_the_length() {
    let mut trace = crate::staged::trace::Trace::default();
    let values = trace.constant(0);
    let length = trace.constant(1);
    let capacity = trace.constant(2);
    let value = trace.constant(Value::TRUE.to_bits());
    append_at_end(&mut trace, values, length, length, capacity, value, ()).unwrap();
    let offset = from_values(crate::heap::ELEMENT_RUN_LEN_OFFSET);
    assert!(!trace.ops.contains(&format!("load_u32 w{values}+{offset}")));
}

#[test]
fn promotion_to_resizable_uses_the_plain_payload_once() {
    let mut trace = crate::staged::trace::Trace::default();
    let base = trace.constant(1);
    let plain = flagged_backing(&mut trace, base, ()).unwrap();
    let writable = resizable_backing(&mut trace, plain, ()).unwrap();
    assert_eq!(plain.values, writable.values);
    let payload = crate::heap::NATIVE_ARRAY_LAYOUT.elements_offset;
    let load = format!("load_u64 w{}+{payload}", plain.record);
    assert_eq!(trace.ops.iter().filter(|op| **op == load).count(), 1);
}

#[test]
fn a_fill_stops_at_capacity_and_publishes_the_exact_counts() {
    let (heap, array, capacity) = array_with_room(Value::integer(1));
    let mut stage = Concrete::reading(&heap);
    let mut fill = |start, value| {
        let element = immediate(value)?;
        let range = FillRange::new(start, u32::MAX, std::num::NonZeroU32::MIN)?;
        fill_prefix(&mut stage, (0, None), array.to_bits(), element, range).map(|prefix| prefix.count())
    };
    assert_eq!(fill(0, array), None);
    assert_eq!(fill(0, Value::DELETED), None);
    assert_eq!(fill(2, Value::TRUE), None);
    assert_eq!(fill(0, Value::TRUE), Some(capacity as u32));
    assert_eq!(fill(capacity as u32, Value::TRUE), None);
    let elements = heap.array(array).unwrap().elements(&heap.extras_arena);
    assert_eq!(elements.len(&heap.element_arena), capacity);
    assert_eq!(elements.others_count(&heap.element_arena), capacity as u32);
    for index in 0..capacity {
        assert_eq!(elements.get(&heap.element_arena, index), Some(Value::TRUE));
    }
    assert_eq!(fill(1, Value::integer(2)), Some(capacity as u32 - 1));
    assert_eq!(elements.others_count(&heap.element_arena), 1);
}

#[test]
fn a_strided_fill_projects_only_the_nonempty_stored_prefix() {
    use core::num::NonZeroU32;
    let stride = NonZeroU32::new(2).unwrap();
    assert!(FillRange::new(0, 0, stride).is_none());
    let (mut heap, array, _) = array_with_room(Value::FALSE);
    for _ in 0..2 {
        assert!(concrete_append_in_room(&mut heap, array, Value::FALSE));
    }
    let mut stage = Concrete::reading(&heap);
    let requested = FillRange::new(0, u32::MAX, stride).unwrap();
    let element = immediate(Value::TRUE).unwrap();
    let done = fill_prefix(&mut stage, (0, None), array.to_bits(), element, requested).unwrap();
    assert_eq!((done.count(), done.last()), (2, 2));
    let elements = heap.array(array).unwrap().elements(&heap.extras_arena);
    assert_eq!(elements.len(&heap.element_arena), 3);
    assert_eq!(elements.get(&heap.element_arena, 1), Some(Value::FALSE));
}
