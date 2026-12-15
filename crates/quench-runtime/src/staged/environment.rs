//! Environment storage as staged reads: a function's dense run of captured values. The
//! interpreter reads it on `Concrete`; a specializer emits it.

use super::environment_run_layout::{
    ENVIRONMENT_RUN_FLAGS_OFFSET, ENVIRONMENT_RUN_HEADER_BYTES, ENVIRONMENT_RUN_LEN_OFFSET,
    ENVIRONMENT_RUN_STRIDE, ENVIRONMENT_RUN_TAG,
};
use super::region::Region;
use super::stage::{Family, id_of_index};
use super::value::{Kind, is_kind};
use super::{Arenas, ArenaStage, Concrete, Stage, Table};

/// The environment arena's runs: the family of the ids a tagged environment storage word names.
#[derive(Clone, Copy)]
struct EnvironmentRuns;

impl Family for EnvironmentRuns {
    const TABLE: Table = Table::EnvironmentRuns;
    const STRIDE: u64 = ENVIRONMENT_RUN_STRIDE;
}

/// The address of `slot` of the dense run of `len` environment values at `values`, or `None` (leaving at `miss`) past
/// the run.
#[inline(always)]
pub fn slot_address<S: Stage>(
    stage: &mut S,
    values: S::Word,
    len: S::Word,
    slot: u16,
    miss: S::Miss,
) -> Option<S::Word> {
    let slot = u64::from(slot);
    // The slot is a per-site operand: one hole for the bounds test, one for the address.
    let bound = stage.site(slot);
    let in_bounds = stage.ugt_imm(len, bound);
    stage.guard(in_bounds, miss)?;
    let offset = stage.site(slot * std::mem::size_of::<crate::Value>() as u64);
    Some(stage.add_imm(values, offset))
}

/// The address and value of `slot` of the dense run of `len` environment values at `values`:
/// `None` (leaving at `miss`) past the run or where the slot holds an internal marker
/// (`Value::is_internal_marker`: a shared slot or an uninitialized binding), which the caller
/// resolves the long way.
#[inline(always)]
fn dense_slot<S: Stage>(
    stage: &mut S,
    values: S::Word,
    len: S::Word,
    slot: u16,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let address = slot_address(stage, values, len, slot, miss)?;
    Some((address, capture_at(stage, address, miss)?))
}

/// The ordinary value of the environment slot at `address`, or `None` (leaving at `miss`) where it holds
/// an internal marker: the read every capture access makes once it has its slot's address, which an
/// inlined callee's capture (its closure fixed, so its slot's address too) makes alone.
#[inline(always)]
pub(crate) fn capture_at<S: Stage>(
    stage: &mut S,
    address: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let value = stage.load_u64(Region::Cells.mutable(), address, 0);
    let ordinary = is_kind(stage, value, Kind::Ordinary);
    stage.guard(ordinary, miss)?;
    Some(value)
}

/// Value `slot` of the dense run of `len` environment values at `values`: its ordinary
/// value, or `None` (leaving at `miss`) past the run or at an internal marker.
#[inline(always)]
pub fn dense_capture<S: Stage>(
    stage: &mut S,
    values: S::Word,
    len: S::Word,
    slot: u16,
    miss: S::Miss,
) -> Option<S::Word> {
    dense_slot(stage, values, len, slot, miss).map(|(_, value)| value)
}

/// Stores `value` into the initialized slot `slot` of the dense run of `len` values at `values`
/// of an environment that admits every direct store (`admitted`, nonzero: the run's tag,
/// `dispatch_fast::CAPTURE_STORES`), whose barrier its admission took once. `None` (leaving at
/// `miss`) where it does not, past the run, or at an uninitialized binding, which the caller
/// resolves the long way, nothing written.
#[inline(always)]
pub(crate) fn dense_capture_store<S: Stage>(
    stage: &mut S,
    (values, len, admitted): (S::Word, S::Word, S::Word),
    slot: u16,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let direct = stage.ne_imm(admitted, 0u32);
    stage.guard(direct, miss)?;
    let (address, _) = dense_slot(stage, values, len, slot, miss)?;
    stage.store_u64(Region::Cells.mutable(), address, 0, value);
    Some(())
}

/// `dense_capture_store` of a `value` that is no heap reference, which no barrier records whatever
/// the environment's generation: a heap reference leaves at `miss`, nothing written.
#[inline(always)]
pub fn dense_immediate_capture_store<S: Stage>(
    stage: &mut S,
    slots: (S::Word, S::Word, S::Word),
    slot: u16,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let heap = super::value::is_kind(stage, value, super::value::Kind::Heap);
    let immediate = stage.not(heap);
    stage.guard(immediate, miss)?;
    dense_capture_store(stage, slots, slot, value, miss)
}

#[cfg(test)]
/// The interpreter's `environment_slot_open` over the storage at `storage`: whether it wrote.
///
/// # Safety
/// As `concrete_environment_slot_store`.
#[cfg(not(stencil_build))]
#[inline(always)]
pub(crate) unsafe fn concrete_environment_slot_open(
    stage: &mut Concrete<Arenas>,
    storage: u64,
    slot: u16,
) -> bool {
    environment_slot_open(stage, storage, slot, ()).is_some()
}

/// The interpreter's `environment_slot_define` over the storage at `storage`: whether it wrote.
///
/// # Safety
/// As `concrete_environment_slot_store`.
#[cfg(not(stencil_build))]
#[inline(always)]
pub unsafe fn concrete_environment_slot_define(
    stage: &mut Concrete<Arenas>,
    storage: u64,
    slot: u16,
    value: crate::Value,
) -> bool {
    environment_slot_define(stage, storage, slot, value.to_bits(), ()).is_some()
}

/// The interpreter's reading of `dense_capture` over a run whose elements start at `values`.
///
/// # Safety
/// `values` addresses `len` live environment values.
#[inline(always)]
pub(crate) unsafe fn concrete_dense_capture(
    values: *const crate::Value,
    len: usize,
    slot: u16,
) -> Option<crate::Value> {
    let mut stage = Concrete::new();
    dense_capture(&mut stage, values as u64, len as u64, slot, ()).map(crate::Value::from_bits)
}

/// The interpreter's `dense_capture_store` over a run whose elements start at `values`, for a caller
/// that admitted the store and took its barrier (`CAPTURE_STORES`): whether it wrote.
///
/// # Safety
/// `values` addresses `len` live environment values, none borrowed, and the environment's
/// write authorization holds for this store.
#[inline(always)]
pub(crate) unsafe fn concrete_dense_capture_store(
    values: *mut crate::Value,
    len: usize,
    slot: u16,
    value: crate::Value,
) -> bool {
    let mut stage = Concrete::new();
    dense_capture_store(
        &mut stage,
        (values as u64, len as u64, u64::from(true)),
        slot,
        value.to_bits(),
        (),
    )
    .is_some()
}

/// The header of the environment storage `storage` names: an arena run (its id tagged,
/// `ENVIRONMENT_RUN_TAG`, its header at the `Table::EnvironmentRuns` base plus the id times the stride)
/// or an in-place storage's header, whose address `storage` is (`staged::call_environment`). Both
/// headers read through `staged::environment_run_layout`.
#[inline(always)]
fn storage_header<S: ArenaStage>(stage: &mut S, storage: S::Word) -> S::Word {
    let tag = stage.and_imm(storage, ENVIRONMENT_RUN_TAG);
    let tagged = stage.ne_imm(tag, 0u64);
    let run = stage.shr_imm(storage, 1u64);
    let in_arena = id_of_index::<_, EnvironmentRuns>(run).resolve(stage);
    stage.select(tagged, in_arena, storage)
}

/// The values and length of the dense environment storage `storage` names (`storage_header`): a
/// sparse run, which the general read takes, leaves at `miss`.
#[inline(always)]
fn storage_run<S: ArenaStage>(
    stage: &mut S,
    storage: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let header = storage_header(stage, storage);
    let flags = stage.load_u32(
        Region::Cells.mutable(),
        header,
        ENVIRONMENT_RUN_FLAGS_OFFSET as i32,
    );
    let dense = stage.eq_imm(flags, 0u64);
    stage.guard(dense, miss)?;
    let len = stage.load_u32(Region::Cells.mutable(), header, ENVIRONMENT_RUN_LEN_OFFSET as i32);
    Some((
        stage.add_imm(header, ENVIRONMENT_RUN_HEADER_BYTES as u64),
        len,
    ))
}

/// Value `slot` of the dense environment storage whose word `storage` holds (`storage_run`): an ordinary value,
/// else a leave at `miss`.
#[inline(always)]
pub fn environment_slot<S: ArenaStage>(
    stage: &mut S,
    storage: S::Word,
    slot: u16,
    miss: S::Miss,
) -> Option<S::Word> {
    let (values, len) = storage_run(stage, storage, miss)?;
    dense_capture(stage, values, len, slot, miss)
}

/// Stores `value` into the initialized slot `slot` of the dense environment storage whose word `storage` holds
/// (`storage_run`), a leave at `miss` otherwise with nothing written. The caller owns the write barrier: a storage the
/// window holds in place has none, and an environment's takes none for a value that is no heap reference.
#[inline(always)]
pub fn environment_slot_store<S: ArenaStage>(
    stage: &mut S,
    storage: S::Word,
    slot: u16,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let (values, len) = storage_run(stage, storage, miss)?;
    let (address, _) = dense_slot(stage, values, len, slot, miss)?;
    stage.store_u64(Region::Cells.mutable(), address, 0, value);
    Some(())
}

/// Defines slot `slot` of the dense environment storage whose word `storage` holds (`storage_run`) as `value`: the
/// first value of a `let`, `const` or class binding, over its dead zone (the hole `Value::DELETED`) or the value an
/// earlier iteration of its scope left, which a scope's `InitializeTdz` and its declaration's store make. A leave at
/// `miss` past the run or at a slot another environment shares (any other internal marker), nothing written. The store
/// has no barrier of its own, as `environment_slot_store`'s: an activation's environment lives only within a lane run,
/// which collects nothing, so it is young or remembered (`dispatch_fast::window_records`'s `FLAG_WINDOW` store asserts it).
#[inline(always)]
pub fn environment_slot_define<S: ArenaStage>(
    stage: &mut S,
    storage: S::Word,
    slot: u16,
    value: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let (values, len) = storage_run(stage, storage, miss)?;
    let address = slot_address(stage, values, len, slot, miss)?;
    let current = stage.load_u64(Region::Cells.mutable(), address, 0);
    let ordinary = is_kind(stage, current, Kind::Ordinary);
    let hole = stage.eq_imm(current, crate::Value::DELETED.to_bits());
    let definable = stage.any(ordinary, hole);
    stage.guard(definable, miss)?;
    stage.store_u64(Region::Cells.mutable(), address, 0, value);
    Some(())
}

/// Opens the dead zone of slot `slot` of the dense environment storage whose word `storage` holds (`InitializeTdz`):
/// the hole defined as its value (`environment_slot_define`).
#[inline(always)]
pub fn environment_slot_open<S: ArenaStage>(
    stage: &mut S,
    storage: S::Word,
    slot: u16,
    miss: S::Miss,
) -> Option<()> {
    let hole = stage.constant(crate::Value::DELETED.to_bits());
    environment_slot_define(stage, storage, slot, hole, miss)
}

/// Primitives of opening an activation environment slot's dead zone (`InitializeTdz`) in place.
#[cfg(not(stencil_build))]
pub trait EnvironmentSlotOpen {
    /// Whether the active lexical chain entered a `with` object scope.
    fn with_entered(&self) -> bool;
    /// Attempts opening `slot` on a live window storage, returning `None` when not windowed.
    fn open_window(&mut self, slot: u16) -> Option<bool>;
    /// Attempts opening `slot` on an uncaptured frame's local storage.
    fn open_uncaptured(&mut self, slot: u16) -> Option<bool>;
    /// Attempts opening `slot` on a frame's own captured environment object.
    fn open_owned(&mut self, slot: u16) -> bool;
}

/// Opens the dead zone of local environment `slot`: windowed frames update dense storage in place,
/// uncaptured frames write uncaptured locals, and captured frames define in their own environment.
#[cfg(not(stencil_build))]
#[inline]
pub fn step_open_environment_slot_of<S: EnvironmentSlotOpen>(stage: &mut S, slot: u16) -> bool {
    if stage.with_entered() {
        return false;
    }
    if let Some(opened) = stage.open_window(slot) {
        return opened;
    }
    if let Some(opened) = stage.open_uncaptured(slot) {
        return opened;
    }
    stage.open_owned(slot)
}

#[cfg(test)]
/// The interpreter's `environment_slot` over the storage at `storage`.
///
/// # Safety
/// `storage` addresses a live environment storage.
#[cfg(not(stencil_build))]
#[inline(always)]
pub(crate) unsafe fn concrete_environment_slot(
    stage: &mut Concrete<Arenas>,
    storage: u64,
    slot: u16,
) -> Option<crate::Value> {
    environment_slot(stage, storage, slot, ()).map(crate::Value::from_bits)
}

/// The interpreter's `environment_slot_store` over the storage at `storage`: whether it wrote.
///
/// # Safety
/// `storage` addresses a live environment storage no other reference reads, and the caller owns the store's barrier.
#[cfg(not(stencil_build))]
#[inline(always)]
pub unsafe fn concrete_environment_slot_store(
    stage: &mut Concrete<Arenas>,
    storage: u64,
    slot: u16,
    value: crate::Value,
) -> bool {
    environment_slot_store(stage, storage, slot, value.to_bits(), ()).is_some()
}

#[cfg(test)]
mod tests {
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
        let run = runs.from_values(values);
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
                #[inline(always)]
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
}
