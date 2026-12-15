use super::super::Concrete;
use super::backing::*;
use super::concrete::*;
use super::view::*;
use super::write::*;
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

    let mut stage = Concrete::new(std::ptr::null());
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
    let mut stage = Concrete::new(core::ptr::null());
    for origin in [0, 1] {
        let view = DenseView {
            values: values.as_ptr() as u64,
            length: values.len() as u64,
            packed: false,
            within: false,
            double: None,
            uncounted: false,
            origin: Some(origin as u64),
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
        double: None,
        uncounted: false,
        origin: None,
    };
    let read = |packed, index| {
        read_element(
            &mut Concrete::new(std::ptr::null()),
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
        double: Some(u64::from(crate::heap::DOUBLE_LEN)),
        uncounted: false,
        origin: None,
    }
}

#[test]
fn a_double_view_reads_numbers_canonically_and_replaces_numbers_as_binary64() {
    let mut words = [3.0f64.to_bits(), Value::DELETED.to_bits(), 0.5f64.to_bits()];
    let view = double_view(&mut words);
    let mut stage = Concrete::new(std::ptr::null());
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
        &mut Concrete::new(std::ptr::null()),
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
    Concrete::new(std::ptr::null()).load_u32(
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
        &mut Concrete::new(std::ptr::null()),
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

/// `append_in_room` on `Concrete` over `elements`' own backing, whose header sits
/// `ELEMENT_RUN_HEADER_BYTES` before its values.
fn append_in_room_of(
    arena: &mut ElementArena,
    elements: &mut crate::heap::UniqueElements,
    value: Value,
) -> Option<u64> {
    let values = elements.as_mut_ptr(arena) as u64;
    let header = values - crate::heap::ELEMENT_RUN_HEADER_BYTES as u64;
    let backing = Backing {
        record: 0,
        header,
        values,
        length: elements.len(&*arena) as u64,
    };
    append_in_room(
        &mut Concrete::new(std::ptr::null()),
        backing,
        value.to_bits(),
        (),
    )
}

#[test]
fn an_append_in_room_reads_the_capacity_word_and_leaves_where_the_backing_is_full() {
    let mut arena = ElementArena::default();
    let mut backing = crate::heap::ArrayElements::from_slice(&mut arena, &[Value::integer(1)]);
    let elements = backing.make_mut(&mut arena);
    elements.reserve(&mut arena, 2);
    let room = (elements.capacity(&arena) - elements.len(&arena)) as u64;
    assert!(room >= 2);
    for grown in 2..2 + room {
        assert_eq!(
            append_in_room_of(&mut arena, elements, Value::integer(0)),
            Some(grown)
        );
    }
    assert_eq!(elements.len(&arena), elements.capacity(&arena));
    assert_eq!(
        append_in_room_of(&mut arena, elements, Value::integer(0)),
        None,
        "a full backing leaves for the VM to grow it"
    );
    assert_eq!(
        elements.len(&arena),
        elements.capacity(&arena),
        "the leave wrote nothing"
    );
}

#[test]
fn the_interpreter_appends_in_room_and_leaves_references_holes_and_full_backings() {
    use crate::heap::{ArrayElements, Heap};
    let mut heap = Heap::new();
    let mut backing = ArrayElements::from_slice(&mut heap.element_arena, &[Value::integer(1)]);
    backing
        .make_mut(&mut heap.element_arena)
        .reserve(&mut heap.element_arena, 2);
    let array = heap.alloc_fresh_array(Value::NULL, backing);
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
    let mut length = 2;
    while concrete_append_in_room(&mut heap, array, Value::integer(0)) {
        length += 1;
        assert!(length < 64, "the room is the capacity word's");
    }
    let elements = heap
        .array(array)
        .expect("the array")
        .elements(&heap.extras_arena);
    assert_eq!(
        (
            elements.len(&heap.element_arena),
            elements.get(&heap.element_arena, 1)
        ),
        (length, Some(Value::number(2.5)))
    );
}
