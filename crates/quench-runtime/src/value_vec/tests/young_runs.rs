//! Value vector tests: young runs.

use super::*;

#[test]
fn young_runs_reclaim_the_dead_at_once_and_move_survivors_below_the_floor() {
    let mut arena = ValueArena::default();
    arena.register_shape(1, 3);
    let values = |n: f64| {
        [
            Value::number(n),
            Value::number(n + 0.5),
            Value::number(n + 0.25),
            Value::UNDEFINED,
        ]
    };
    let young = |arena: &mut ValueArena, n: f64| ValueVec {
        start: arena.young_run_padded(&values(n), 3, 1).unwrap(),
        auxiliary: 1,
    };
    let ordinary = arena.with_values(1, &values(9.0)[..3]);
    let mut runs: Vec<ValueVec> = (0..8).map(|n| young(&mut arena, f64::from(n))).collect();
    assert!(runs.iter().all(|run| arena.holds_young_run(*run)));
    assert!(!arena.holds_young_run(ordinary));
    let floor = runs[0].start();
    assert_eq!(floor, MIN_CAPACITY, "the nursery starts at the arena's end");
    // A dead young run releases nothing.
    arena.release(runs[1]);
    assert_eq!(arena.stats().2, 0);
    assert_survivors_move_down(&mut arena, &mut runs, floor);
    reclaimed_ranges_are_reused(&mut arena, floor, runs[3]);
}

#[test]
fn reserved_young_runs_grow_in_place_until_their_reservation_or_cycle_ends() {
    let mut arena = ValueArena::default();
    for length in 1..=11 {
        arena.register_shape(length, length as usize);
    }
    // No nursery yet: a reservation never grows the arena.
    assert_eq!(arena.young_reserved_run(10), None);
    young_run_with_head(&mut arena, 0.5);
    let start = arena.young_reserved_run(10).unwrap();
    let mut run = ValueVec {
        start,
        auxiliary: 0,
    };
    // A run taken after it: growth cannot bump the nursery's top in place.
    young_run_with_head(&mut arena, 1.5);
    grow_in_reservation(&mut arena, &mut run, start);
    assert!(!arena.reserved_room(run, 11));
    // Every other reader takes the capacity of the length: 10 values fill their class.
    assert_eq!(arena.vector_stats(run), (10, 10));
    for slot in 0..10 {
        assert_eq!(arena.get(run, slot).unwrap().as_number(), Some(slot as f64));
    }
    // Past the reservation the run moves, as any growth does.
    arena.push(&mut run, Value::number(10.0), 11, 0);
    run.set_auxiliary(11);
    assert_ne!(run.start(), start as usize);
    assert_eq!(arena.get(run, 10).unwrap().as_number(), Some(10.0));
    assert_eq!(arena.get(run, 3).unwrap().as_number(), Some(3.0));
    end_of_cycle_expires_reservations(&mut arena);
}

/// Takes a young run of four values, the first `head` and the rest undefined.
fn young_run_with_head(arena: &mut ValueArena, head: f64) {
    arena
        .young_run_padded(
            &[
                Value::number(head),
                Value::UNDEFINED,
                Value::UNDEFINED,
                Value::UNDEFINED,
            ],
            1,
            1,
        )
        .unwrap();
}

/// Appends ten numbers to `run`, which stays at `start` while its reservation has room.
fn grow_in_reservation(arena: &mut ValueArena, run: &mut ValueVec, start: u32) {
    for slot in 0..10 {
        assert!(arena.reserved_room(*run, slot + 1));
        arena.push(run, Value::number(slot as f64), slot as u32 + 1, 0);
        run.set_auxiliary(slot as u32 + 1);
        assert_eq!(
            run.start(),
            start as usize,
            "the run grows within its reservation"
        );
    }
}

/// Survivors 3 and 6 move down to the floor in start order; the rest is reclaimed.
fn assert_survivors_move_down(arena: &mut ValueArena, runs: &mut [ValueVec], floor: usize) {
    // Survivors 3 and 6 move down to the floor in start order; the rest is reclaimed.
    for index in [3, 6] {
        arena.evacuate_young(&mut runs[index], false);
    }
    arena.finish_young_cycle();
    assert_eq!(
        (runs[3].start(), runs[6].start()),
        (floor, floor + MIN_CAPACITY)
    );
    for index in [3, 6] {
        assert!(!arena.holds_young_run(runs[index]));
        assert_eq!(
            arena.get(runs[index], 2).unwrap().as_number(),
            Some(index as f64 + 0.25)
        );
    }
}
