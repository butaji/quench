use super::*;
use quench_edge::ShapeId;

fn exercise_native_header(mut buffer: PropertyBuffer) {
    let root = &mut buffer as *mut PropertyBuffer;
    let header = root.cast::<u8>();
    for length in [0, 4, DENSE_GROWTH_THRESHOLD + 1, 2, 0, 8] {
        // All mutation and native-style reads descend from one owner pointer,
        // as VM callouts and compiled code do. No shared header borrow survives.
        unsafe {
            assert!((*root).resize(length));
            (*root).shrink_to(length);
            let base = header
                .add(NATIVE_PROPERTY_BUFFER_LAYOUT.base)
                .cast::<*const Value>()
                .read();
            let initialized = header
                .add(NATIVE_PROPERTY_BUFFER_LAYOUT.length)
                .cast::<usize>()
                .read();
            assert_eq!(base, (*root).as_ptr());
            assert_eq!(initialized, length);
            if length != 0 {
                (&mut *root)[length - 1] = Value::number(length as f64);
                assert_eq!(base.add(length - 1).read(), Value::number(length as f64));
            }
        }
    }
}

#[test]
fn native_header_tracks_heap_relocation_and_compaction() {
    exercise_native_header(PropertyBuffer {
        allocation: Allocation::Heap,
        ..PropertyBuffer::default()
    });
}

#[test]
#[cfg(unix)]
fn native_header_tracks_reserved_growth_and_compaction() {
    let mut buffer = PropertyBuffer::default();
    assert!(buffer.reserve_address_space(DENSE_GROWTH_THRESHOLD * 2));
    exercise_native_header(buffer);
}

#[test]
fn heap_fallback_preserves_values_and_rejects_capacity_overflow() {
    let mut buffer = PropertyBuffer {
        allocation: Allocation::Heap,
        ..PropertyBuffer::default()
    };
    assert!(buffer.resize(4));
    buffer[0] = Value::number(-0.0);
    buffer[1] = Value::heap(7);
    let expected = buffer.to_vec();
    assert!(!buffer.resize(usize::MAX));
    assert_eq!(&*buffer, expected.as_slice());
    assert!(buffer.resize(DENSE_GROWTH_THRESHOLD + 1));
    assert_eq!(buffer[0].to_bits(), expected[0].to_bits());
    assert_eq!(buffer[1], expected[1]);
    buffer.truncate(2);
    buffer.shrink_to(2);
    assert_eq!(&*buffer, &expected[..2]);
    buffer.clear();
    assert!(buffer.resize(4));
    assert!(buffer.iter().all(|value| value.is_undefined()));
}

#[test]
#[cfg(unix)]
fn reserved_base_survives_growth_discard_regrowth_and_reset() {
    let mut buffer = PropertyBuffer::default();
    assert!(buffer.reserve_address_space(DENSE_GROWTH_THRESHOLD * 2));
    assert!(buffer.resize(4));
    assert!(matches!(buffer.allocation, Allocation::Reserved { .. }));
    let base = buffer.as_ptr();
    buffer[0] = Value::number(-0.0);
    buffer[1] = Value::heap(7);
    let expected = buffer.to_vec();
    assert!(buffer.resize(DENSE_GROWTH_THRESHOLD + 1));
    assert_eq!(buffer.as_ptr(), base);
    let grown = buffer.capacity();
    buffer.truncate(2);
    buffer.shrink_to(2);
    assert!(buffer.capacity() < grown);
    assert_eq!(buffer.as_ptr(), base);
    assert_eq!(buffer[0].to_bits(), expected[0].to_bits());
    assert_eq!(buffer[1], expected[1]);
    assert!(buffer.resize(grown));
    assert_eq!(buffer.as_ptr(), base);
    assert!(buffer[2..].iter().all(|value| value.is_undefined()));
    buffer.clear();
    buffer.shrink_to(0);
    assert_eq!(buffer.capacity(), 0);
    assert!(buffer.resize(4));
    assert_eq!(buffer.as_ptr(), base);
    assert!(buffer.iter().all(|value| value.is_undefined()));
}

#[test]
#[cfg(unix)]
fn reservation_exhaustion_keeps_the_live_prefix_and_its_address() {
    let mut buffer = PropertyBuffer::default();
    assert!(buffer.reserve_address_space(1));
    let Allocation::Reserved { bytes, .. } = buffer.allocation else {
        unreachable!()
    };
    let limit = bytes / size_of::<Value>();
    assert!(buffer.resize(limit));
    buffer[0] = Value::heap(9);
    let base = buffer.as_ptr();
    assert!(!buffer.resize(limit + 1));
    assert_eq!(buffer.as_ptr(), base);
    assert_eq!(buffer.len(), limit);
    assert_eq!(buffer[0], Value::heap(9));
}

#[test]
#[cfg(unix)]
fn exhausted_reservation_uses_dictionaries_and_reuses_released_ranges() {
    use super::super::ValueArena;
    let mut buffer = PropertyBuffer::default();
    assert!(buffer.reserve_address_space(1));
    let Allocation::Reserved { bytes, .. } = buffer.allocation else {
        unreachable!()
    };
    let length = bytes / size_of::<Value>();
    let mut arena = ValueArena::default();
    arena.values = buffer;
    arena.register_shape(ShapeId::from_raw(1), length);
    let values = vec![Value::heap(17); length];
    let first = arena.with_values(1, &values);
    assert!(!first.is_dictionary());
    let second = arena.with_values(1, &values);
    assert!(second.is_dictionary());
    assert_eq!(arena.get(first, length - 1), Some(Value::heap(17)));
    assert_eq!(arena.get(second, length - 1), Some(Value::heap(17)));
    arena.release(first);
    let reused = arena.with_values(1, &values);
    assert!(!reused.is_dictionary());
    assert_eq!(reused.start(), first.start());
}
