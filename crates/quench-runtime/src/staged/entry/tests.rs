use super::*;
use crate::Value;
use crate::heap::{Heap, Object};
use crate::vm::NATIVE_FIELD_CACHE_LAYOUT as ENTRY;

/// A field cache entry as the site table stores it: each word complemented.
fn stored(shape: u32, holder: u32, slot: u32) -> [u32; 4] {
    let mut words = [0; 4];
    words[ENTRY.receiver_offset / 4] = shape ^ ENTRY.receiver_complement;
    words[ENTRY.holder_offset / 4] = holder ^ ENTRY.holder_complement;
    words[ENTRY.slot_offset / 4] = slot ^ ENTRY.slot_complement;
    words
}

fn object_of(heap: &mut Heap, count: usize) -> (Value, u32) {
    for shape in 1..=count as u32 {
        heap.register_property_shape(shape, shape as usize, None);
    }
    let object = heap.alloc_object(Object::new(Value::NULL));
    for shape in 1..=count as u32 {
        heap.property_add(object, Value::integer(shape as i32 * 10), shape);
    }
    let shape = heap.object(object).unwrap().exact_shape();
    (object, shape)
}

#[test]
fn an_entry_read_matches_the_hinted_read_in_both_storage_forms_and_misses_on_the_rest() {
    let mut heap = Heap::new();
    let count = crate::value_vec::INLINE_PROPERTY_COUNT + 2;
    let (object, shape) = object_of(&mut heap, count);
    let record = heap.object(object).unwrap();
    for slot in 0..count as u16 {
        let entry = stored(shape, ENTRY.own_holder, u32::from(slot));
        let by_entry = concrete_read_entry(&heap, object, &entry);
        // SAFETY: the hint's shape and slot are the record's own.
        let by_hint = unsafe {
            crate::staged::concrete_own_field_hit(record, &heap, shape, slot)
        };
        assert_eq!(by_entry, by_hint, "slot {slot}");
        assert_eq!(by_entry, Some(Value::integer(10 * (i32::from(slot) + 1))));
    }
    let read = |entry: [u32; 4]| concrete_read_entry(&heap, object, &entry);
    assert_eq!(
        read(stored(shape + 1, ENTRY.own_holder, 0)),
        None,
        "another shape"
    );
    assert_eq!(read(stored(shape, 7, 0)), None, "a holder entry");
    assert_eq!(
        read([0; 4]).is_some(),
        shape == ENTRY.receiver_complement,
        "the empty entry names no shape"
    );
}

/// A holder entry reads the prototype's slot through the receiver's link, in both of a
/// prototype's storage forms, and misses where the receiver's shape, its prototype or the
/// holder's shape is not the entry's.
#[test]
fn a_site_read_follows_a_holder_entry_to_the_prototype_and_misses_on_any_other() {
    let mut heap = Heap::new();
    let wide = crate::value_vec::INLINE_PROPERTY_COUNT + 2;
    for shape in 1..=wide as u32 {
        heap.register_property_shape(shape, shape as usize, None);
    }
    let stray = heap.alloc_object(Object::new(Value::NULL));
    for count in [crate::value_vec::INLINE_PROPERTY_COUNT, wide] {
        let (prototype, receiver) = prototype_and_receiver(&mut heap, count);
        assert_holder_reads(&heap, (prototype, receiver), stray, count);
    }
}

/// A prototype of `count` values, in the record form its count gives, and an object inheriting
/// from it.
fn prototype_and_receiver(heap: &mut Heap, count: usize) -> (Value, Value) {
    let prototype = heap.alloc_object(Object::new(Value::NULL));
    for shape in 1..=count as u32 {
        heap.property_add(prototype, Value::integer(70 + shape as i32), shape);
    }
    heap.mark_prototype(prototype);
    (prototype, heap.alloc_object(Object::new(prototype)))
}

/// Reads `object` through the cache entry `entry`, as a site read does.
fn read_through(heap: &Heap, object: Value, entry: [u32; 4]) -> Option<Value> {
    let records = heap.object_record_base().expect("object records exist") as u64;
    let mut stage = crate::staged::Concrete::reading(heap);
    site_read(
        &mut stage,
        (entry.as_ptr() as u64, records),
        object.to_bits(),
        0u64,
        (),
    )
    .map(Value::from_bits)
}

/// The holder reads of `receiver` through a holder entry: each of the prototype's `count` slots
/// reads its value, and every other receiver, holder or object misses.
fn assert_holder_reads(
    heap: &Heap,
    (prototype, receiver): (Value, Value),
    stray: Value,
    count: usize,
) {
    let shape_of = |object: Value| heap.object(object).unwrap().exact_shape();
    let (holder_shape, receiver_shape) = (shape_of(prototype), shape_of(receiver));
    for slot in 0..count as u32 {
        assert_eq!(
            read_through(heap, receiver, stored(receiver_shape, holder_shape, slot)),
            Some(Value::integer(71 + slot as i32)),
            "{count} values, slot {slot}"
        );
    }
    assert_holder_misses(heap, receiver, stray, (holder_shape, receiver_shape));
}

/// The receivers, holders and objects a holder entry of `(holder_shape, receiver_shape)` misses.
fn assert_holder_misses(
    heap: &Heap,
    receiver: Value,
    stray: Value,
    (holder_shape, receiver_shape): (u32, u32),
) {
    let shape_of = |object: Value| heap.object(object).unwrap().exact_shape();
    assert_eq!(
        read_through(heap, receiver, stored(receiver_shape, holder_shape + 1, 0)),
        None,
        "another holder shape"
    );
    assert_eq!(
        read_through(heap, receiver, stored(receiver_shape + 1, holder_shape, 0)),
        None,
        "another receiver shape"
    );
    assert_eq!(
        read_through(heap, stray, stored(shape_of(stray), holder_shape, 0)),
        None,
        "a receiver of another prototype"
    );
    assert_eq!(
        read_through(
            heap,
            Value::integer(1),
            stored(receiver_shape, holder_shape, 0)
        ),
        None,
        "no object"
    );
}

/// A chain reads the second entry's field of the object the first entry reads, and misses
/// where the first value is no object.
#[test]
fn a_site_chain_reads_the_second_field_of_the_first_value() {
    let mut heap = Heap::new();
    heap.register_property_shape(1, 1, None);
    let leaf = heap.alloc_object(Object::new(Value::NULL));
    heap.property_add(leaf, Value::integer(9), 1);
    let (outer, plain) = (
        heap.alloc_object(Object::new(Value::NULL)),
        heap.alloc_object(Object::new(Value::NULL)),
    );
    heap.property_add(outer, leaf, 1);
    heap.property_add(plain, Value::integer(4), 1);
    let shape = heap.object(leaf).unwrap().exact_shape();
    let entries = [
        stored(shape, ENTRY.own_holder, 0),
        stored(shape, ENTRY.own_holder, 0),
    ];
    let records = heap.object_record_base().expect("object records exist") as u64;
    let read = |object: Value| {
        let mut stage = crate::staged::Concrete::reading(&heap);
        site_chain(
            &mut stage,
            (entries.as_ptr() as u64, records),
            object.to_bits(),
            (0u64, ENTRY.entry_size as u64),
            (),
        )
        .map(Value::from_bits)
    };
    for base in [outer, plain, Value::NULL] {
        let separate = read_through(&heap, base, entries[0])
            .and_then(|child| read_through(&heap, child, entries[1]));
        assert_eq!(read(base), separate);
    }
    assert_eq!(read(outer), Some(Value::integer(9)));
    assert_eq!(read(plain), None, "an integer has no fields");
}

/// A store through an own entry writes the entry's slot in both storage forms, a value a
/// packed slot cannot hold or an entry that is not the record's own leaves, and a leave
/// writes nothing.
#[test]
fn a_site_store_writes_the_entry_slot_and_leaves_without_writing_on_any_miss() {
    for count in [
        crate::value_vec::INLINE_PROPERTY_COUNT,
        crate::value_vec::INLINE_PROPERTY_COUNT + 2,
    ] {
        assert_own_stores(count);
    }
}

/// Stores `value` through the cache entry `entry` of `object` (`site_store`), whether it wrote.
fn store_through(heap: &Heap, object: Value, entry: [u32; 4], value: Value) -> bool {
    let records = heap.object_record_base().expect("object records exist") as u64;
    let mut stage = crate::staged::Concrete::storing(heap);
    site_store(
        &mut stage,
        (entry.as_ptr() as u64, records),
        object.to_bits(),
        0u64,
        (value.to_bits(), true, None),
        (),
    )
    .is_some()
}

/// The own stores into a record of `count` values: every slot takes an integer and, where the
/// slot is flat, a double, and a store the entry's guards refuse writes nothing.
fn assert_own_stores(count: usize) {
    let mut heap = Heap::new();
    let (object, shape) = object_of(&mut heap, count);
    for slot in 0..count as u32 {
        assert_slot_store(&heap, object, count, (shape, slot));
    }
    let entry = stored(shape, ENTRY.own_holder, 0);
    let before = concrete_read_entry(&heap, object, &entry);
    assert!(
        !store_through(
            &heap,
            object,
            stored(shape + 1, ENTRY.own_holder, 0),
            Value::integer(1)
        ),
        "another shape"
    );
    assert!(
        !store_through(&heap, object, stored(shape, 7, 0), Value::integer(1)),
        "a holder entry"
    );
    assert_eq!(
        concrete_read_entry(&heap, object, &entry),
        before,
        "a leave writes nothing"
    );
}

/// The integer and then the double stored through the own entry of `(shape, slot)`: the integer
/// always lands, the double only in a flat slot.
fn assert_slot_store(heap: &Heap, object: Value, count: usize, (shape, slot): (u32, u32)) {
    let entry = stored(shape, ENTRY.own_holder, slot);
    let read = |heap: &Heap| concrete_read_entry(heap, object, &entry);
    assert!(
        store_through(heap, object, entry, Value::integer(-7)),
        "{count} values, slot {slot}"
    );
    assert_eq!(read(heap), Some(Value::integer(-7)));
    let before = read(heap);
    assert_eq!(
        store_through(heap, object, entry, Value::number(1.5)),
        count > crate::value_vec::INLINE_PROPERTY_COUNT,
        "a double needs a flat slot"
    );
    assert_eq!(
        read(heap) == before,
        count <= crate::value_vec::INLINE_PROPERTY_COUNT
    );
}

/// The site read's only per-site operand is the entry's byte offset.
#[test]
fn the_site_read_has_one_per_site_hole() {
    let mut stage = crate::staged::trace::Trace::default();
    let (entries, records, object) = (
        stage.constant(0),
        stage.constant(1),
        stage.constant(2),
    );
    let offset = stage.site(ENTRY.entry_size as u64);
    site_read(
        &mut stage,
        (entries, records),
        object,
        offset,
        (),
    );
    assert_eq!(stage.holes, [ENTRY.entry_size as u64], "{:?}", stage.holes);
}
