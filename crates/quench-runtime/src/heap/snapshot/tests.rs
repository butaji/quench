use super::*;

/// `heap` written as a snapshot and read back under the default policy.
pub(in crate::heap) fn snapshot_round_trip(heap: &Heap) -> Heap {
    let mut writer = crate::snapshot::Writer::new();
    heap.write_snapshot(&mut writer).unwrap();
    let bytes = writer.finish();
    let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
    Heap::read_snapshot(&mut reader, MemoryPolicy::default(), Default::default()).unwrap()
}

fn text_of(heap: &Heap, value: Value) -> String {
    heap.string(value).unwrap().to_string()
}

/// A heap with `small` (prefix, Number, suffix) and `templated` (the pair, another Number).
fn parts_heap() -> (Heap, Value, Value, Value, Value) {
    let mut heap = Heap::new();
    let prefix = heap.alloc_string(JsString::from_text("a prefix long enough "));
    let suffix = heap.alloc_string(JsString::from_text(" and a suffix"));
    let (prefix_id, suffix_id) = (
        prefix.direct_string_index().unwrap(),
        suffix.direct_string_index().unwrap(),
    );
    let small = heap
        .alloc_small_string(SmallParts::new([prefix_id, suffix_id, 0], 2, Some((25.0, 1))).unwrap())
        .unwrap();
    assert!(
        SmallParts::new([prefix_id, suffix_id, 0], 2, Some((2.5, 1))).is_none(),
        "a double beside two strings takes a parts record"
    );
    assert!(is_small_string(small.direct_string_index().unwrap()));
    // A double between them takes a template, whose strings stay rooted with the table.
    let template = heap.small_template(prefix_id, suffix_id).unwrap();
    assert_eq!(heap.small_template(prefix_id, suffix_id), Some(template));
    let templated = heap
        .alloc_small_string(SmallParts::templated(template, 2.5))
        .unwrap();
    (heap, prefix, suffix, small, templated)
}

/// A small string of `small` and a negative Number.
fn nested_small_string(heap: &mut Heap, small: Value) -> Value {
    let nested = SmallParts::new(
        [small.direct_string_index().unwrap(), 0, 0],
        1,
        Some((-1.5, 0)),
    )
    .unwrap();
    heap.alloc_small_string(nested).unwrap()
}

#[test]
fn restored_prototypes_are_registered_and_watched_again() {
    // A snapshot keeps no watches; the restored heap registers each prototype anew, so a
    // collection in which no prototype died retires no proofs (`retire_dead_prototypes`).
    let mut heap = Heap::new();
    let prototype = heap.alloc_object(Object::new(Value::NULL));
    let record_prototype = heap.alloc_object(Object::new(Value::NULL));
    let plain = heap.alloc_object(Object::new(Value::NULL));
    heap.mark_prototype(prototype);
    heap.mark_prototype(record_prototype);
    let mut restored = snapshot_round_trip(&heap);
    let registered: Vec<Value> = restored
        .prototypes
        .iter()
        .map(|(value, _)| *value)
        .collect();
    assert_eq!(registered.len(), 2);
    assert!(
        registered.contains(&prototype)
            && registered.contains(&record_prototype)
            && !registered.contains(&plain)
    );
    for value in [prototype, record_prototype] {
        assert!(
            restored
                .object(value)
                .and_then(|object| object.watched_subject(restored.extras_arena()))
                .is_some()
        );
    }
    restored.collect([prototype, record_prototype]);
    assert_eq!(
        restored.prototypes.len(),
        2,
        "live prototypes stay registered"
    );
}

#[test]
fn small_strings_survive_collections_as_their_text() {
    let (mut heap, prefix, suffix, small, templated) = parts_heap();
    heap.collect([small, templated]);
    assert!(heap.is_live(prefix) && heap.is_live(suffix));
    assert_eq!(
        text_of(&heap, templated),
        "a prefix long enough 2.5 and a suffix"
    );
    let outer = nested_small_string(&mut heap, small);
    heap.collect([small, outer]);
    heap.collect([small, outer]);
    assert_eq!(
        text_of(&heap, outer),
        "-1.5a prefix long enough 25 and a suffix"
    );
    heap.collect([small, outer]);
    assert_eq!(
        text_of(&heap, small),
        "a prefix long enough 25 and a suffix"
    );
}

#[test]
fn small_strings_survive_a_snapshot_as_their_text() {
    let (mut heap, _, _, small, _) = parts_heap();
    let outer = nested_small_string(&mut heap, small);
    heap.collect([small, outer]);
    heap.collect([small, outer]);
    assert_eq!(
        text_of(&heap, outer),
        "-1.5a prefix long enough 25 and a suffix"
    );
    heap.collect([small, outer]);
    assert_eq!(
        text_of(&heap, small),
        "a prefix long enough 25 and a suffix"
    );
    let mut restored = snapshot_round_trip(&heap);
    assert_eq!(
        text_of(&restored, small),
        "a prefix long enough 25 and a suffix"
    );
    restored.collect([outer]);
    assert!(
        !restored.is_live(small),
        "a small string no root reaches is freed"
    );
    assert_eq!(
        text_of(&restored, outer),
        "-1.5a prefix long enough 25 and a suffix"
    );
}

#[test]
fn rare_free_list_round_trips_without_consuming_the_next_field() {
    let mut extras = ExtrasArena::default();
    let first = extras.alloc().unwrap();
    let second = extras.alloc().unwrap();
    extras.rare_mut(first);
    extras.rare_mut(second);
    extras.release(second);
    extras.release(first);

    let mut writer = Writer::new();
    write_rare_table(&mut writer, &extras).unwrap();
    writer.u32(u32::MAX);
    let bytes = writer.finish();
    let mut reader = Reader::new(&bytes, None).unwrap();
    let mut restored = ExtrasArena::default();
    read_rare_table(&mut reader, &mut restored).unwrap();
    assert_eq!(restored.rare.free(), extras.rare.free());
    assert_eq!(reader.u32().unwrap(), u32::MAX);
    reader.finish().unwrap();
}

#[test]
fn native_name_requires_a_valid_atom_even_when_its_id_is_zero() {
    let mut heap = Heap::new();
    let atom = crate::bytecode::Atom::from_raw(0);
    let record = FunctionRecord::named_native(
        Object::new(Value::NULL),
        Native::MathSin,
        Value::NULL,
        atom,
    );
    let value = heap.alloc_function_with_realm(record, Value::NULL);
    assert_eq!(heap.function(value).unwrap().native_name(), Some(atom));
    assert!(validate_restored_codes(&heap, SnapshotBounds { atoms: 1, main_functions: 0 }).is_ok());
    assert!(validate_restored_codes(&heap, SnapshotBounds::default()).is_err());
    heap.function_mut(value).unwrap().kind.b = 2;
    assert!(validate_restored_codes(&heap, SnapshotBounds { atoms: 1, main_functions: 0 }).is_err());
}
