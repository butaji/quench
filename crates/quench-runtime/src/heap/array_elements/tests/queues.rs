//! Front removals of a queue-shaped backing: the header moves, and growth reclaims the room.

use super::*;

/// A 64-value backing whose first 40 values have been removed from the front, with its
/// allocated bytes as it was before the removals.
fn drained_queue(arena: &mut ElementArena) -> (ArrayElements, usize) {
    let mut queue = ArrayElements::from_fn(arena, 64, |index| Value::integer(index as i32));
    let bytes = queue.allocated_bytes(arena);
    for expected in 0..40 {
        assert_eq!(
            queue.make_mut(arena).remove(arena, 0),
            Value::integer(expected)
        );
    }
    (queue, bytes)
}

#[test]
fn front_removals_move_the_header() {
    let mut arena = ElementArena::default();
    let (queue, bytes) = drained_queue(&mut arena);
    assert_eq!(
        (
            queue.len(&arena),
            queue.capacity(&arena),
            queue.allocated_bytes(&arena)
        ),
        (24, 24, bytes)
    );
    assert_eq!(
        (queue.get(&arena, 0), queue.get(&arena, 23)),
        (Some(Value::integer(40)), Some(Value::integer(63)))
    );
}

#[test]
fn growth_reclaims_the_dropped_room() {
    let mut arena = ElementArena::default();
    let (mut queue, bytes) = drained_queue(&mut arena);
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
            queue.get(&arena, 0),
            queue.get(&arena, 23),
            queue.get(&arena, 24)
        ),
        (
            Some(Value::integer(40)),
            Some(Value::integer(63)),
            Some(Value::NULL)
        )
    );
    assert!(!queue.holds_only_int32(&arena));
}
