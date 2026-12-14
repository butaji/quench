use super::*;
use crate::Value;
use crate::heap::Heap;
use crate::staged::string_layout::StringBases;
use crate::vm::wtf16::{JsString, SHORT_ASCII_CAPACITY};

/// The string row of `value` on the heap's own records.
fn length(heap: &Heap, value: Value) -> Option<Value> {
    let mut stage = crate::staged::Concrete::new(std::ptr::null());
    string_length(&mut stage, heap.string_bases()?, value.to_bits(), ()).map(Value::from_bits)
}

#[test]
fn the_row_reads_the_length_of_every_flat_form_through_the_record() {
    let mut heap = Heap::new();
    let long = "k".repeat(SHORT_ASCII_CAPACITY + 5);
    let forms = [
        (heap.alloc_string(JsString::from_text("")), 0),
        (heap.alloc_string(JsString::from_text("hello")), 5),
        (heap.alloc_string(JsString::from_text(&long)), long.len()),
    ];
    for (value, units) in forms {
        assert_eq!(
            length(&heap, value),
            Some(Value::length(units)),
            "the length of a {units}-unit string"
        );
    }
    // A UTF-16 string's units are a wide run of its arena, so its record is flat too.
    let wide = heap.alloc_string(JsString::from_units(&[0x61, 0x20ac]));
    assert_eq!(
        length(&heap, wide),
        Some(Value::length(2)),
        "a wide flat record"
    );
    assert_eq!(length(&heap, Value::integer(3)), None, "no string");
}

#[test]
fn a_slice_leaves() {
    let mut heap = Heap::new();
    let base = heap.alloc_string(JsString::from_text(&"s".repeat(SHORT_ASCII_CAPACITY * 3)));
    let sliced = heap.string(base).unwrap().substring(1..40);
    let slice = heap.alloc_string(sliced);
    assert_eq!(
        length(&heap, slice),
        Some(Value::length(39)),
        "a copied slice is flat"
    );
}

/// The row's only operands are the record bases: it names no per-site hole.
#[test]
fn the_row_has_no_per_site_hole() {
    let mut stage = crate::staged::trace::Trace::default();
    let bases = StringBases {
        records: stage.constant(0),
        latin1: stage.constant(0),
        wide: stage.constant(0),
    };
    let value = stage.constant(1);
    string_length(&mut stage, bases, value, ());
    assert!(stage.holes.is_empty(), "{:?}", stage.holes);
}

#[test]
fn a_rope_answers_length_and_truth_without_exposing_units() {
    let mut heap = Heap::new();
    let half = JsString::from_text(&"\u{1f338}".repeat(512));
    let value = heap.alloc_string(half.concat(&half));
    let bases = heap.string_bases().unwrap();
    let mut stage = crate::staged::Concrete::new(std::ptr::null());
    assert_eq!(length(&heap, value), Some(Value::length(2048)));
    assert_eq!(concrete_string_length(&heap, value), Some(2048));
    assert_eq!(flat_truth(&mut stage, bases, value.to_bits()), 1);
    assert!(flat_record(&mut stage, bases, value.to_bits(), ()).is_none());
    assert_eq!(heap.flat_text(value).unwrap().units().len(), 2048);
    assert!(flat_record(&mut stage, bases, value.to_bits(), ()).is_some());
}

#[test]
fn deferred_parts_do_not_observe_a_placeholder_count() {
    use crate::heap::SmallParts;
    use crate::vm::wtf16::Parts;
    let mut heap = Heap::new();
    let prefix = heap.alloc_string(JsString::from_text("x"));
    let id = prefix.direct_string_index().unwrap();
    let mut parts = Parts::EMPTY;
    assert!(parts.push_text(id) && parts.push_text(id));
    let large = heap.alloc_parts_string(parts);
    let small = heap
        .alloc_small_string(SmallParts::new([id, id, 0], 2, None).unwrap())
        .unwrap();
    for value in [small, large] {
        assert_eq!(length(&heap, value), None);
        let mut stage = crate::staged::Concrete::new(std::ptr::null());
        let bases = heap.string_bases().unwrap();
        assert_eq!(
            flat_truth(&mut stage, bases, value.to_bits()),
            FLAT_TRUTH_UNDECIDED
        );
        assert_eq!(concrete_string_length(&heap, value), Some(2));
    }
    assert_eq!(concrete_string_length(&heap, Value::integer(7)), None);
}
