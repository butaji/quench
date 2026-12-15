use super::*;
use quench_edge::ShapeId;
mod compaction_and_ranges;
mod raw_word_access;
mod young_runs;

#[test]
fn only_a_widening_for_a_value_keeps_the_shape_wide() {
    let mut arena = ValueArena::default();
    arena.register_shape(ShapeId::from_raw(1), 8);
    let values = [
        Value::integer(1),
        Value::heap(17),
        Value::TRUE,
        Value::NULL,
        Value::integer(-3),
        Value::FALSE,
        Value::integer(9),
        Value::NULL,
    ];
    let run = arena.with_values(1, &values);
    let narrow = arena
        .narrow_into_released(run)
        .expect("narrow values narrow");
    // An added property widens structurally: the shape still narrows.
    let wide = arena.widen(narrow);
    let narrow = arena
        .narrow_into_released(wide)
        .expect("a structural widening leaves the shape narrowable");
    let wide = arena.widen_for_value(narrow);
    assert!(arena.narrow_into_released(wide).is_none());
}

/// The calls that reach arena words directly: a flat read or write at a run's start, the arena's
/// base address, or the address of a slot. Outside `staged` and `value_vec`, each is a second
/// reader of the arena's word layout.
const RAW_WORD_ACCESS: &[&str] = &[
    "get_flat_at(",
    "set_flat_at(",
    "set_flat_unchecked(",
    "flat_mut_ptr_unchecked(",
    "values_base(",
    "native_values(",
    "native_property_values(",
    "arena_values_base(",
];

/// Raw arena word accesses per production file outside `staged` and `value_vec`. The counts only
/// go down; a new access belongs in `staged` or `value_vec`, or goes through the arena's accessors.
const RAW_WORD_ACCESS_ALLOWED: &[(&str, usize)] = &[
    ("heap/access/native_marking.rs", 1),
    ("heap/property_reads.rs", 6),
    ("heap/property_stores.rs", 4),
    ("heap/property_writes.rs", 1),
    ("heap/store_gate.rs", 1),
    ("vm/object.rs", 2),
];

/// Whether `file` (relative to `src`) holds only tests: a `tests` or `*_tests` module file or directory.
fn holds_only_tests(file: &str) -> bool {
    file.split('/')
        .map(|part| part.strip_suffix(".rs").unwrap_or(part))
        .any(|part| part == "tests" || part.ends_with("_tests"))
}

/// The raw word calls on `line`: each `RAW_WORD_ACCESS` name called there, as a whole name (so
/// `values_base(` inside `arena_values_base(` is one call, not two), and none on the line that
/// declares it (`fn name(`), which is the accessor itself, not an access.
fn raw_word_calls(line: &str) -> usize {
    RAW_WORD_ACCESS
        .iter()
        .map(|call| {
            line.match_indices(call)
                .filter(|(at, _)| {
                    let before = line[..*at].chars().next_back();
                    !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                        && !line[..*at].trim_end().ends_with("fn")
                })
                .count()
        })
        .sum()
}

/// The raw word accesses of every production file outside `staged` and `value_vec`.
fn raw_word_accesses() -> std::collections::BTreeMap<String, usize> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![root.clone()];
    let mut found = std::collections::BTreeMap::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let file = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if !file.ends_with(".rs")
                || file.starts_with("staged/")
                || file.starts_with("value_vec")
                || holds_only_tests(&file)
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let code = source.split("\n#[cfg(test)]\nmod ").next().unwrap();
            let code = code.split("#[cfg(test)]\nmod ").next().unwrap();
            let count: usize = code.lines().map(raw_word_calls).sum();
            if count != 0 {
                found.insert(file, count);
            }
        }
    }
    found
}

/// The end of a young cycle ends every reservation: once the next cycle's runs cover a
/// reserved start again, it has no room past its class.
fn end_of_cycle_expires_reservations(arena: &mut ValueArena) {
    let again = arena.young_reserved_run(10).unwrap();
    assert!(arena.reserved_room(
        ValueVec {
            start: again,
            auxiliary: 0
        },
        10
    ));
    arena.finish_young_cycle();
    while arena.young_runs().top <= again as usize {
        arena
            .young_run_padded(
                &[
                    Value::number(2.5),
                    Value::UNDEFINED,
                    Value::UNDEFINED,
                    Value::UNDEFINED,
                ],
                1,
            )
            .unwrap();
    }
    assert!(arena.holds_young_run(ValueVec {
        start: again,
        auxiliary: 0
    }));
    assert!(!arena.reserved_room(
        ValueVec {
            start: again,
            auxiliary: 0
        },
        5
    ));
}

/// The four words of a young run whose first number is `n`.
fn young_values(n: f64) -> [Value; 4] {
    [
        Value::number(n),
        Value::number(n + 0.5),
        Value::number(n + 0.25),
        Value::UNDEFINED,
    ]
}

/// A young run of `young_values(n)` padded to the nursery's class, owned by one survivor slot.
fn young_run(arena: &mut ValueArena, n: f64) -> ValueVec {
    ValueVec {
        start: arena.young_run_padded(&young_values(n), 3).unwrap(),
        auxiliary: 1,
    }
}

/// The next cycle's runs reuse the reclaimed range above the survivors; a survivor takes a released run
/// of its class before the floor; a range that no longer ends the arena serves young runs up to its end.
fn reclaimed_ranges_are_reused(arena: &mut ValueArena, floor: usize, released: ValueVec) {
    // The next cycle's runs reuse the reclaimed range above the survivors.
    assert_eq!(young_run(arena, 20.0).start(), floor + 2 * MIN_CAPACITY);
    // A survivor takes a released run of its class before the floor.
    arena.release(released);
    let mut survivor = young_run(arena, 30.0);
    arena.evacuate_young(&mut survivor, false);
    assert_eq!(survivor.start(), floor);
    assert_eq!(arena.get(survivor, 1).unwrap().as_number(), Some(30.5));
    // A range that no longer ends the arena serves young runs up to its end, then ordinary
    // runs take over; one a compaction emptied starts again at the arena's end.
    let _ = arena.with_values(1, &[Value::number(1.0); 5][..3]);
    arena.finish_young_cycle();
    let kept = young_run(arena, 50.0);
    assert!(arena.holds_young_run(kept), "the range stays");
    let overflows = (0..NURSERY_GROWTH).any(|n| {
        let run = young_run(arena, n as f64);
        !arena.holds_young_run(run)
    });
    assert!(
        overflows,
        "a range that cannot grow overflows into ordinary runs"
    );
    let length = arena.stats().0;
    arena.finish_compaction(length);
    assert_eq!(young_run(arena, 60.0).start(), length);
}
