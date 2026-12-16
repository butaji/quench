use super::*;
use crate::Value;
use crate::heap::{ElementArena, EnvironmentRead, EnvironmentRun, EnvironmentRuns};

#[test]
fn a_dense_capture_reads_ordinary_values_and_leaves_past_the_run_or_at_a_marker() {
    let values = [Value::UNDEFINED, Value::DELETED, Value::number(2.5)];
    // SAFETY: `values` holds three live values.
    let read = |slot| unsafe { concrete_dense_capture(values.as_ptr(), values.len(), slot) };
    assert_eq!(
        read(0).map(Value::to_bits),
        Some(Value::UNDEFINED.to_bits())
    );
    assert_eq!(
        read(1).map(Value::to_bits),
        None,
        "an internal marker leaves"
    );
    assert_eq!(
        read(2).map(Value::to_bits),
        Some(Value::number(2.5).to_bits())
    );
    assert_eq!(read(3).map(Value::to_bits), None, "past the run leaves");
}

/// The capture row names its slot only through holes: two slots, one op trace.
#[test]
fn capture_slot_is_a_hole_not_part_of_the_trace() {
    let trace = |slot: u16| {
        let mut stage = crate::staged::trace::Trace::default();
        let (values, len) = (stage.constant(0), stage.constant(0));
        dense_capture(&mut stage, values, len, slot, ()).expect("a trace never misses");
        stage
    };
    let (first, second) = (trace(2), trace(9));
    assert_eq!(first.ops, second.ops);
    assert_eq!((first.holes, second.holes), (vec![2, 16], vec![9, 72]));
}

/// A stage over the environment runs of `runs` alone. The other bases are of arenas this stage
/// never reads: an environment read touches the environment base only.
fn environment_stage(runs: &EnvironmentRuns) -> Concrete<Arenas> {
    let (values, extras, elements) = (
        crate::value_vec::ValueArena::default(),
        crate::heap::extras_arena::ExtrasArena::default(),
        ElementArena::default(),
    );
    Concrete::over(Arenas::of(&values, 0, 0, &extras, &elements, runs, 0, (0, 0, 0), (0, 0)))
}

fn runs_of(values: impl ExactSizeIterator<Item = Value>) -> (EnvironmentRuns, EnvironmentRun) {
    let mut runs = EnvironmentRuns::default();
    let run = runs.copy_from_values(values);
    (runs, run)
}

/// The store writes where the owned slot is, and leaves a marker or a slot past the run as it is.
#[test]
fn an_environment_slot_store_writes_initialized_slots_only() {
    let (runs, run) = runs_of([Value::number(7.0), Value::DELETED].into_iter());
    let store = |slot| unsafe {
        concrete_environment_slot_store(
            &mut environment_stage(&runs),
            runs.header_address(run) as u64,
            slot,
            Value::number(9.0),
        )
    };
    assert!(store(0));
    assert!(!store(1), "a dead zone is the helper's");
    assert!(!store(2), "past the run leaves");
    assert_eq!(
        runs.dense_plain(run, 0).map(Value::to_bits),
        Some(Value::number(9.0).to_bits())
    );
    assert_eq!(runs.dense_plain(run, 1).map(Value::to_bits), None);
}

/// The layout constants and the row read what `EnvironmentRuns::dense_plain` reads.
#[test]
fn an_environment_slot_reads_as_the_dense_storage_does() {
    let (runs, run) = runs_of(
        [Value::number(7.0), Value::DELETED, Value::UNDEFINED].into_iter(),
    );
    let header = runs.header_address(run) as u64;
    let tagged = (u64::from(run.raw()) << 1) | ENVIRONMENT_RUN_TAG;
    for storage in [header, tagged] {
        for slot in 0..4u16 {
            // SAFETY: both forms name the same live run in this arena.
            let read = unsafe {
                concrete_environment_slot(&mut environment_stage(&runs), storage, slot)
            };
            assert_eq!(
                read.map(Value::to_bits),
                runs.dense_plain(run, usize::from(slot)).map(Value::to_bits),
                "slot {slot}"
            );
        }
    }
}

/// An iteration's copy of three slots: slot 2 is shared with the environment it was copied from,
/// slots 0 and 1 are the copy's own.
fn iteration_copy_with_a_shared_slot() -> (EnvironmentRuns, EnvironmentRun) {
    let (mut runs, source) = runs_of(
        [Value::DELETED, Value::number(7.0), Value::number(1.0)].into_iter(),
    );
    let owner = Value::from_bits(crate::value::ValueLayout::HEAP_TAG | 1);
    let plan = runs
        .iteration_copy_plan(
            source,
            owner,
            &[0, 1],
            crate::bytecode::Resets::listed(&[]),
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |_, _| None,
        )
        .expect("a copy");
    let copy = runs.commit(plan);
    (runs, copy)
}

/// A binding's first value defines over its dead zone or an earlier iteration's value; a slot another
/// environment shares or past the run leaves, nothing written; opening the dead zone writes the hole.
#[test]
fn an_environment_slot_defines_over_a_hole_or_a_value_and_opens_its_dead_zone() {
    let (mut runs, run) = iteration_copy_with_a_shared_slot();
    let define = |runs: &EnvironmentRuns, slot| unsafe {
        concrete_environment_slot_define(
            &mut environment_stage(&runs),
            runs.header_address(run) as u64,
            slot,
            Value::number(9.0),
        )
    };
    assert!(define(&runs, 0), "a dead zone takes the first value");
    assert!(define(&runs, 1), "an earlier iteration's value is replaced");
    assert!(!define(&runs, 2), "a shared slot is the helper's");
    assert!(!define(&runs, 3), "past the run leaves");
    // SAFETY: as above.
    assert!(unsafe { concrete_environment_slot_open(&mut environment_stage(&runs), runs.header_address(run) as u64, 0) });
    assert_eq!(runs.dense_plain(run, 0).map(Value::to_bits), None, "the dead zone is open");
    assert_eq!(
        runs.dense_plain(run, 1).map(Value::to_bits),
        Some(Value::number(9.0).to_bits())
    );
    runs.unlink(run);
}
