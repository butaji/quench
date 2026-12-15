//! The reads and owned writes of an environment run's slots: what each holds, a sparse run's
//! listing, the heap roots it names, and the clearing of the slots no code reads. Every query names
//! its run; the environment record holds the id. The queries are `EnvironmentRead`'s default methods,
//! so the arena and a round's reader (`EnvironmentReader`) answer them the same way.

use super::{EnvironmentRun, EnvironmentRunHeader, EnvironmentRuns};
use crate::heap::cell::{EnvironmentSlot, EnvironmentSlotState, SlotUse};
use crate::staged::environment_run_layout::ENVIRONMENT_RUN_SPARSE;
use crate::value::Value;

/// A sparse run's listed entries start after its length and default owner.
pub(crate) const SPARSE_ENTRIES_START: usize = 2;
/// Words per listed sparse slot: its index, then the slot.
pub(crate) const SPARSE_ENTRY_WORDS: usize = 2;

/// A per-iteration copy of an environment with at least this many slots stores only the
/// slots it does not share with one owner. A module root with thousands of bindings would
/// otherwise copy every one into each loop iteration's environment a closure keeps; smaller
/// environments stay dense, whose slot reads need no search.
#[quench_macros::test_visible]
pub(crate) const SPARSE_CLONE_MIN_SLOTS: usize = 64;

// `EnvironmentSlot` is one `Value` word, `repr(transparent)`, so a run's words are its slots.
const _: () = assert!(std::mem::size_of::<EnvironmentSlot>() == std::mem::size_of::<u64>());

/// The slots a run's body words hold.
pub(super) fn as_slots(body: &[u64]) -> &[EnvironmentSlot] {
    // SAFETY: `EnvironmentSlot` is `repr(transparent)` over a `Value`, which is one `u64` word, and
    // every bit pattern is a valid word; the slice keeps its length and lifetime.
    unsafe { std::slice::from_raw_parts(body.as_ptr().cast::<EnvironmentSlot>(), body.len()) }
}

/// The slots a run's body words hold, writable.
pub(super) fn as_slots_mut(body: &mut [u64]) -> &mut [EnvironmentSlot] {
    // SAFETY: as `as_slots`; `&mut` keeps the borrow unique.
    unsafe { std::slice::from_raw_parts_mut(body.as_mut_ptr().cast::<EnvironmentSlot>(), body.len()) }
}

/// The read side of an environment arena: a run's header and body, from the arena itself or from a
/// round's snapshot of it. Every slot query is a default method over these two.
pub(crate) trait EnvironmentRead {
    /// The run's header, as this reader sees it.
    fn run_header(&self, run: EnvironmentRun) -> EnvironmentRunHeader;

    /// The run's slot words, its sparse listing included.
    fn run_body(&self, run: EnvironmentRun) -> &[u64];

    /// Whether the run is dense: its body holds one slot per slot of the environment.
    fn is_dense(&self, run: EnvironmentRun) -> bool {
        self.run_header(run).flags & ENVIRONMENT_RUN_SPARSE == 0
    }

    /// The logical length of the run's environment.
    fn len(&self, run: EnvironmentRun) -> usize {
        self.sparse(run).map_or_else(|| self.run_body(run).len(), |(length, _)| length)
    }

    fn is_empty(&self, run: EnvironmentRun) -> bool {
        self.len(run) == 0
    }

    /// The logical length and default owner of a sparse run.
    fn sparse(&self, run: EnvironmentRun) -> Option<(usize, Value)> {
        if self.is_dense(run) {
            return None;
        }
        let body = as_slots(self.run_body(run));
        let length = body.first()?.0.as_environment_index()?;
        let owner = body.get(1)?.0.shared_environment_owner()?;
        Some((length as usize, owner))
    }

    /// The body position of the listed sparse entry for `slot`: the word after its index.
    fn sparse_position(&self, run: EnvironmentRun, slot: usize) -> Option<usize> {
        let slot = u32::try_from(slot).ok()?;
        let body = as_slots(self.run_body(run));
        let entries = body.len().saturating_sub(SPARSE_ENTRIES_START) / SPARSE_ENTRY_WORDS;
        let position = |entry: usize| SPARSE_ENTRIES_START + entry * SPARSE_ENTRY_WORDS;
        let (mut low, mut high) = (0, entries);
        while low < high {
            let middle = low.midpoint(high);
            match body[position(middle)].0.cmp_environment_index(slot) {
                std::cmp::Ordering::Equal => return Some(position(middle) + 1),
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
            }
        }
        None
    }

    /// What `slot` holds: a value this environment owns, or the owner it shares the slot with.
    fn state(&self, run: EnvironmentRun, slot: usize) -> Option<EnvironmentSlotState> {
        if !self.is_dense(run) {
            return self.sparse_state(run, slot);
        }
        Some(as_slots(self.run_body(run)).get(slot)?.state())
    }

    /// `state` of a sparse run, kept out of the dense read's line.
    #[inline(never)]
    fn sparse_state(&self, run: EnvironmentRun, slot: usize) -> Option<EnvironmentSlotState> {
        let (length, owner) = self.sparse(run)?;
        if slot >= length {
            return None;
        }
        Some(match self.sparse_position(run, slot) {
            Some(position) => as_slots(self.run_body(run))[position].state(),
            None => EnvironmentSlotState::Shared(owner),
        })
    }

    /// A dense run's slot, its ordinary value: `None` past the slots or for any internal marker it
    /// holds (`Value::is_internal_marker`), which the caller resolves the long way.
    #[inline(always)]
    fn dense_plain(&self, run: EnvironmentRun, slot: usize) -> Option<Value> {
        debug_assert!(self.is_dense(run));
        let value = as_slots(self.run_body(run)).get(slot)?.0;
        (!value.is_internal_marker()).then_some(value)
    }

    /// The value of a slot this environment owns; a shared slot lives in its owner.
    #[inline(always)]
    fn owned(&self, run: EnvironmentRun, slot: usize) -> Option<Value> {
        match self.state(run, slot)? {
            EnvironmentSlotState::Owned(value) => Some(value),
            EnvironmentSlotState::Shared(_) => None,
        }
    }

    /// Appends the heap values `run`'s slots name (owned heap values, and the owner of each shared
    /// slot) to `out`. A dense run takes a branch-free compaction over its words.
    #[inline]
    fn extend_heap_roots(&self, run: EnvironmentRun, out: &mut Vec<Value>) {
        if !self.is_dense(run) {
            out.extend(self.roots(run).filter(|value| value.is_heap()));
            return;
        }
        let slots = as_slots(self.run_body(run));
        out.reserve(slots.len());
        let start = out.len();
        let mut kept = 0;
        for slot in slots {
            let (value, heap) = slot.0.environment_slot_edge();
            // SAFETY: `kept` never passes the slots read so far, so every write lands within the
            // `slots.len()` values reserved past `start`.
            unsafe { out.as_mut_ptr().add(start + kept).write(value) };
            kept += usize::from(heap);
        }
        // SAFETY: the first `kept` values past `start` were written above.
        unsafe { out.set_len(start + kept) };
    }

    /// The values a run's slots name, sparse listing's index words excluded.
    fn roots(&self, run: EnvironmentRun) -> impl Iterator<Item = Value> + '_ {
        let sparse = !self.is_dense(run);
        as_slots(self.run_body(run))
            .iter()
            .filter(move |slot| !sparse || slot.0.as_environment_index().is_none())
            .map(|slot| match slot.state() {
                EnvironmentSlotState::Owned(value) | EnvironmentSlotState::Shared(value) => value,
            })
    }

    /// The owner a sparse run's unlisted slots share.
    fn default_owner(&self, run: EnvironmentRun) -> Option<Value> {
        self.sparse(run).map(|(_, owner)| owner)
    }

    /// The indexes a sparse run lists, ascending; none for a dense run.
    fn sparse_indexes(&self, run: EnvironmentRun) -> impl Iterator<Item = usize> + '_ {
        let body = as_slots(self.run_body(run));
        let entries = if self.is_dense(run) {
            0
        } else {
            body.len().saturating_sub(SPARSE_ENTRIES_START) / SPARSE_ENTRY_WORDS
        };
        (0..entries).filter_map(move |entry| {
            body[SPARSE_ENTRIES_START + entry * SPARSE_ENTRY_WORDS]
                .0
                .as_environment_index()
                .map(|index| index as usize)
        })
    }
}

impl EnvironmentRead for EnvironmentRuns {
    fn run_header(&self, run: EnvironmentRun) -> EnvironmentRunHeader {
        self.header(run)
    }

    fn run_body(&self, run: EnvironmentRun) -> &[u64] {
        self.body(run)
    }
}

impl EnvironmentRuns {
    /// The owned slot `slot` of `run`, writable (`None` for a shared or absent slot).
    pub(crate) fn owned_mut(&mut self, run: EnvironmentRun, slot: usize) -> Option<&mut Value> {
        let position = if self.is_dense(run) {
            slot
        } else {
            let (length, _) = self.sparse(run)?;
            if slot >= length {
                return None;
            }
            self.sparse_position(run, slot)?
        };
        as_slots_mut(self.body_mut(run)).get_mut(position)?.owned_mut()
    }

    /// Clears every slot whose value no code reads, as `use_of` tells: an unread slot becomes an
    /// uninitialized binding (`Value::DELETED`) this environment owns. A slot read only for whether
    /// it is initialized keeps that state. A sparse run's unlisted slots stay shared with its owner.
    pub(crate) fn clear_unread(&mut self, run: EnvironmentRun, use_of: impl Fn(usize) -> SlotUse) {
        let sparse = !self.is_dense(run);
        let body = as_slots_mut(self.body_mut(run));
        if sparse {
            let entries = body.len().saturating_sub(SPARSE_ENTRIES_START) / SPARSE_ENTRY_WORDS;
            for entry in 0..entries {
                let position = SPARSE_ENTRIES_START + entry * SPARSE_ENTRY_WORDS;
                if let Some(index) = body[position].0.as_environment_index() {
                    clear_slot(&mut body[position + 1], use_of(index as usize));
                }
            }
        } else {
            for (index, slot) in body.iter_mut().enumerate() {
                clear_slot(slot, use_of(index));
            }
        }
    }
}

/// Clears one slot as its use says (`clear_unread`).
fn clear_slot(slot: &mut EnvironmentSlot, use_of: SlotUse) {
    match use_of {
        SlotUse::Value => {}
        SlotUse::Unread => *slot = EnvironmentSlot::owned(Value::DELETED),
        SlotUse::Initialization => {
            if matches!(slot.state(), EnvironmentSlotState::Owned(value) if !value.is_deleted()) {
                *slot = EnvironmentSlot::owned(Value::UNDEFINED);
            }
        }
    }
}
