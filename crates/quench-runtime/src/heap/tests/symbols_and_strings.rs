//! Heap and collector tests: symbols and strings.

use super::*;
use crate::vm::wtf16::JsString;

#[test]
fn symbol_records_live_while_named_and_free_their_descriptions() {
    for_each_promotion_age(|heap, _age| {
        let kept = heap.alloc_symbol(Some("kept".to_owned()));
        let dead = heap.alloc_symbol(Some("dead".to_owned()));
        assert!(heap.is_symbol(kept) && heap.is_symbol(dead));
        assert!(
            !heap.is_symbol(Value::heap(0)),
            "a legacy cell is never a symbol record"
        );
        collect_minor(heap, [kept]);
        assert!(heap.is_live(kept) && !heap.is_live(dead));
        heap.collect([kept]);
        assert!(heap.is_live(kept) && !heap.is_live(dead));
        assert_eq!(heap.symbol_description(kept).flatten().as_deref(), Some("kept"));
        assert!(heap.symbol_data(dead).is_none());
    });
}

#[test]
fn strong_root_keeps_cell_alive_until_release() {
    let mut heap = Heap::new();
    let kept = heap.alloc(Cell::Error("kept".into()));
    let dead = heap.alloc(Cell::Error("dead".into()));
    let root = heap.root(kept);

    heap.collect([]);
    assert!(heap.is_live(kept));
    assert!(!heap.is_live(dead));

    assert!(heap.release_root(root));
    heap.collect([]);
    assert!(!heap.is_live(kept));
}

#[test]
fn a_rope_flattened_and_freed_between_collections_leaves_the_payload_ledger_balanced() {
    use crate::vm::wtf16::JsString;
    let mut heap = Heap::new();
    let kept = heap.alloc_string(JsString::from_text(&"k".repeat(4096)));
    collect_minor(&mut heap, [kept]);
    let before = heap.payload_bytes;
    assert!(before > 0);
    // Halves longer than a rope leaf join as a rope, which owns no units until read.
    let half = JsString::from_text(&"a".repeat(1024));
    let mut rope = half.clone();
    rope.push_js_string(&half);
    let value = heap.alloc_string(rope.clone());
    let id = value.direct_string_index().unwrap();
    let mut is_rope = None;
    heap.string_records.for_each_live(|index, record| {
        if index == id {
            is_rope = Some(record.is_rope());
        }
    });
    assert_eq!(is_rope, Some(true));
    assert_eq!(heap.string(value).unwrap().units().len(), 2048);
    drop(rope);
    // The freed rope releases the units it flattened, which the ledger now holds.
    collect_minor(&mut heap, [kept]);
    assert_eq!(heap.payload_bytes, before);
}

#[test]
fn reading_a_rope_keeps_its_intermediate_strings_lazy_and_independently_live() {
    for suffix in ["x", "é", "🦀"] {
        let mut heap = Heap::new();
        let first = "a".repeat(1024);
        let last = suffix.repeat(1024);
        let mut joined = JsString::from_text(&first);
        let other = JsString::from_text(&last);
        joined.push_js_string(&other);
        joined.push_js_string(&joined.clone());
        let value = heap.alloc_string(joined);
        let root = value.direct_string_index().unwrap();
        let halves = |heap: &Heap, id| {
            let mut result = None;
            heap.string_records.for_each_live(|index, record| {
                if index == id {
                    result = Some(record.rope_halves());
                }
            });
            result.unwrap()
        };
        let (left, right) = halves(&heap, root).unwrap();
        let child = Value::direct_string(left);
        let expected = format!("{first}{last}");
        let full: Vec<_> = expected.repeat(2).encode_utf16().collect();
        assert_eq!(heap.string(value).unwrap().units().to_vec(), full);
        assert!(halves(&heap, root).is_none());
        assert!(halves(&heap, left).is_some() && halves(&heap, right).is_some());
        collect_minor(&mut heap, [child]);
        let actual = heap.string(child).unwrap().units().to_vec();
        assert_eq!(actual, expected.encode_utf16().collect::<Vec<_>>());
    }
}

#[test]
fn a_full_collection_sweeping_strings_on_a_worker_matches_the_serial_sweep() {
    assert_eq!(string_sweep_run(true), string_sweep_run(false));
}

/// One round of strings: a rope, parts and their texts, kept or dead by position.
fn alloc_string_round(
    heap: &mut Heap,
    i: usize,
    shared: &JsString,
    wide: &JsString,
    kept: &mut Vec<Value>,
    dead: &mut Vec<Value>,
) {
    use crate::vm::wtf16::Parts;
    let mut rope = JsString::from_text(&"r".repeat(1024));
    rope.push_js_string(shared);
    let strings = test_string_allocations(i, shared, wide, rope);
    push_string_allocations(heap, i, strings, kept, dead);
    // Parts are ASCII strings (`Vm::string_of_parts`).
    let mut parts = Parts::EMPTY;
    let (first, second) = (
        heap.alloc_string(JsString::from_text("part one")),
        heap.alloc_string(JsString::from_text(&"p".repeat(64))),
    );
    kept.extend([first, second]);
    let Some(HeapReference::StringRecord(first)) = first.heap_reference() else {
        unreachable!()
    };
    let Some(HeapReference::StringRecord(second)) = second.heap_reference() else {
        unreachable!()
    };
    assert!(parts.push_text(first) && parts.push_text(second) && parts.push_number(i as f64));
    let value = heap.alloc_parts_string(parts);
    if i.is_multiple_of(3) {
        kept.push(value)
    } else {
        dead.push(value)
    }
}

fn test_string_allocations(
    i: usize,
    shared: &JsString,
    wide: &JsString,
    rope: JsString,
) -> impl IntoIterator<Item = JsString> {
    [
        JsString::from_text("ab"),
        JsString::from_text(&"x".repeat(40 + i % 7)),
        shared.clone(),
        shared.substring(3..150),
        wide.clone(),
        rope,
    ]
}

fn push_string_allocations(
    heap: &mut Heap,
    i: usize,
    strings: impl IntoIterator<Item = JsString>,
    kept: &mut Vec<Value>,
    dead: &mut Vec<Value>,
) {
    for (position, string) in strings.into_iter().enumerate() {
        let value = heap.alloc_string(string);
        if (i + position).is_multiple_of(2) {
            kept.push(value)
        } else {
            dead.push(value)
        }
    }
}

/// The strings of 300 rounds swept by one full collection, on a worker or not: the live string
/// records and the payload bytes after it.
fn string_sweep_run(on_worker: bool) -> (usize, usize) {
    let mut heap = Heap::new();
    if on_worker {
        heap.force_parallel_mark_for_test();
    }
    // Text shared with this frame: every dead heap copy and slice drops a clone of its `Rc`.
    let shared = JsString::from_text(&"s".repeat(200));
    let wide = JsString::from_units(&[0x3b1, 0x3b2, 0x3b3, 0x3b4]);
    let (mut kept, mut dead) = (Vec::new(), Vec::new());
    for i in 0..300_usize {
        alloc_string_round(&mut heap, i, &shared, &wide, &mut kept, &mut dead);
    }
    for (atom, &value) in dead.iter().chain(&kept).enumerate() {
        heap.record_string_atom(value, crate::bytecode::Atom::from_raw(atom as u32));
    }
    let texts: Vec<String> = kept
        .iter()
        .map(|&value| {
            heap.string(value)
                .map_or_else(String::new, |text| text.to_host_owned())
        })
        .collect();
    heap.collect_with_object_roots(kept.iter().copied(), |_, _, _, _, _| {}, None, None, true);
    assert_sweep_survivors(&heap, &kept, &dead, &texts);
    assert_eq!(shared.to_host_owned(), "s".repeat(200));
    (heap.string_records.live_count(), heap.payload_bytes)
}

/// After the sweep the kept strings are live with their atoms and text, the dead ones are gone.
fn assert_sweep_survivors(heap: &Heap, kept: &[Value], dead: &[Value], texts: &[String]) {
    assert!(kept.iter().all(|&value| heap.is_live(value)));
    assert!(dead.iter().all(|&value| !heap.is_live(value)));
    assert!(
        dead.iter().all(|&value| heap.string_atom(value).is_none()),
        "a dead string's atom is forgotten"
    );
    assert!(kept.iter().all(|&value| heap.string_atom(value).is_some()));
    for (&value, text) in kept.iter().zip(texts) {
        assert_eq!(
            &heap
                .string(value)
                .map_or_else(String::new, |text| text.to_host_owned()),
            text
        );
    }
}

#[test]
fn string_pairs_compare_units_across_storage_and_collection() {
    use crate::vm::wtf16::Units;
    let mut heap = Heap::new();
    let a = heap.alloc_string(JsString::from_text("ab"));
    let id = a.direct_string_index().unwrap();
    let small = heap
        .alloc_small_string(SmallParts::new([id, id, 0], 2, None).unwrap())
        .unwrap();
    let ascii = heap.alloc_string(JsString::from_text("abab"));
    let latin = heap.alloc_flat_record(Units::Latin1(b"ab\xe9"));
    let wide = heap.alloc_flat_record(Units::Wide(&[97, 98, 0xe9]));
    let surrogate = heap.alloc_string(JsString::from_units(&[97, 98, 0xd800]));
    let strings = [a, small, ascii, latin, wide, surrogate];
    let mut oracle = ["ab", "abab", "abab", "abé", "abé", "ab"]
        .map(|text| text.encode_utf16().collect::<Vec<_>>());
    oracle.last_mut().unwrap().push(0xd800);
    for _ in 0..2 {
        for (left, l) in strings.into_iter().zip(&oracle) {
            assert_eq!(heap.strings_equal(left, Value::UNDEFINED), None);
            assert_eq!(heap.string_order(Value::NULL, left), None);
            for (right, r) in strings.into_iter().zip(&oracle) {
                assert_eq!(heap.strings_equal(left, right), Some(l == r));
                assert_eq!(heap.string_order(left, right), Some(l.cmp(r)));
            }
        }
        heap.collect(strings);
    }
}

#[test]
fn string_identity_and_mixed_types_leave_parts_deferred() {
    use crate::vm::wtf16::Parts;
    let mut heap = Heap::new();
    let a = heap.alloc_string(JsString::from_text("part"));
    let mut parts = Parts::EMPTY;
    assert!(parts.push_text(a.direct_string_index().unwrap()));
    assert!(parts.push_number(42.0));
    let value = heap.alloc_parts_string(parts);
    assert_eq!(heap.strings_equal(value, value), Some(true));
    assert_eq!(heap.string_order(value, value), Some(std::cmp::Ordering::Equal));
    assert_eq!(heap.strings_equal(value, Value::integer(0)), None);
    assert_eq!(heap.strings_equal(Value::integer(0), Value::integer(0)), None);
    let id = value.direct_string_index().unwrap();
    // SAFETY: `value` was just allocated as a live string of parts above.
    let slot = unsafe { heap.string_records.get_live(id) }.parts_slot();
    assert!(slot.and_then(|s| heap.string_parts.borrow().get(s).copied()).is_some());
    let flat = heap.alloc_string(JsString::from_text("part42"));
    assert_eq!(heap.strings_equal(value, flat), Some(true));
    // SAFETY: `value` remains live and was flattened in place.
    assert!(unsafe { heap.string_records.get_live(id) }.parts_slot().is_none());
    assert!(slot.and_then(|s| heap.string_parts.borrow().get(s).copied()).is_none());
}

#[test]
fn slices_reuse_whole_strings_and_own_only_their_selected_units() {
    let mut heap = Heap::new();
    let source = heap.alloc_string(JsString::from_text(&"abcdef".repeat(4096)));
    let unit = heap.alloc_ascii_run(b"d");
    let before = heap.payload_bytes;
    let whole = heap.alloc_string_slice(source, |text| Some(0..text.len()));
    assert_eq!(whole, Some(source));
    assert_eq!(heap.alloc_string_slice(source, |_| Some(3..4)), Some(unit));
    assert_eq!(heap.alloc_string_slice(source, |_| None), None);
    assert_eq!(heap.alloc_string_slice(source, |_| Some(0..usize::MAX)), None);
    assert_eq!(heap.payload_bytes, before);
    let token = heap.alloc_string_slice(source, |_| Some(4..8)).unwrap();
    assert_eq!(heap.payload_bytes, before + 4);
    heap.collect([token]);
    assert!(!heap.is_live(source));
    assert_eq!(heap.string(token).unwrap().to_string(), "efab");
}

#[test]
fn slices_preserve_code_units_and_narrow_by_the_result() {
    use crate::vm::wtf16::Units;
    let mut heap = Heap::new();
    let units = [0xd800, 0xdc00, 97, 98, 0xe9];
    let source = heap.alloc_string(JsString::from_units(&units));
    for start in 0..=units.len() {
        for end in start..=units.len() {
            let part = heap.alloc_string_slice(source, |_| Some(start..end)).unwrap();
            let text = heap.flat_text(part).unwrap();
            assert_eq!(text.units(), &units[start..end]);
            if start >= 2 && end <= 4 {
                assert!(matches!(text.units(), Units::Ascii(_)));
            }
        }
    }
    let latin = heap.alloc_string_slice(source, |_| Some(2..5)).unwrap();
    let ascii = heap.alloc_string_slice(latin, |_| Some(0..2)).unwrap();
    assert!(matches!(heap.flat_text(ascii).unwrap().units(), Units::Ascii(b"ab")));
}
