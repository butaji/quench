//! Array storage proofs: what a lane run proved about record arrays' dense element storage
//! (`ArrayStorageProofs`), so that a loop's element accesses read and replace elements
//! through the proof instead of decoding the array at every access (Linear TOD-1247 M2).
//!
//! A proof states, for one array value: where its first element lives, how many elements
//! a read may reach there, and how many a store of a value the write barrier passes may
//! replace in place (`ArrayElements::replace_through`, which keeps the backing's count of
//! non-int32 values, the one authority over it), which is none when the array is frozen,
//! has indexed descriptors or a mapped `arguments` map, is a prototype (whose dependents
//! a replacement must retire), or shares its backing.
//!
//! The heap is the authority over those facts, and it retires every proof of the running
//! lane at each change that could falsify one (`retire_array_storage_proofs`): structural
//! access to an array's elements (`ArrayObject::elements_mut`, the only path that can
//! replace, grow, shrink or detach a record array's backing), a unique backing gaining an owner
//! (`ArrayElements::clone`), an object becoming frozen (`Mutation::set_integrity`, the only
//! writer of the frozen bit), a prototype (`Object::mark_as_prototype`) or gaining indexed
//! descriptors or an arguments map, and every
//! collection, whose sweep may free an array and reuse its record. An array's identity is
//! its value: a live value names one record, and only a collection frees one. A proof
//! therefore holds, whatever ran since it was made, until the next retirement, and a record
//! whose base register holds the proved value needs no other guard. Retirement zeroes the
//! bounds, so a retired slot proves nothing and its accesses take their generic records,
//! which are exact. Native loop code appends within capacity without retiring
//! (the header's length field): a proof then bounds fewer elements than the array has, which
//! only declines more accesses. The lane retires its proofs itself where its own state
//! could carry one past a change: entering a nested run, ending its own, and restoring a
//! context a native's callback copied.

use super::element_arena::ElementArena;
use super::extras_arena::ExtrasArena;
use super::{ArrayObject, Heap, Object};
use crate::value::Value;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

/// An array's record index selects its slot: arrays a program allocates in a row take distinct slots, whatever
/// registers hold them.
pub(crate) const ARRAY_PROOF_SLOTS: usize = 8;

mod bound;
use bound::Bound;

/// Only a wide store has a pointer a value proof can publish. Inline elements have
/// no backing, and a double backing must retain its numeric representation.
enum StorageSpan {
    Inline,
    Double,
    Wide(NonNull<Value>, Bound, u8),
}

/// Only the bounds are initialized on entry and cleared on retirement.
/// A settled slot has a base. Only a nonempty span has a values pointer.
#[repr(C)]
pub struct ArrayStorageProofs {
    bounds: [Bound; ARRAY_PROOF_SLOTS],
    // The origin can load in parallel with the bound and needs no variable shift.
    origins: [u8; ARRAY_PROOF_SLOTS],
    bases: [MaybeUninit<Value>; ARRAY_PROOF_SLOTS],
    values: [MaybeUninit<NonNull<Value>>; ARRAY_PROOF_SLOTS],
    /// The bound `forget_prefix` last took from each slot, until `restore`, a new proof or a retirement. Last, so
    /// the fields native code reads keep their offsets.
    forgotten: [Bound; ARRAY_PROOF_SLOTS],
}

impl Default for ArrayStorageProofs {
    fn default() -> Self {
        Self::new()
    }
}

impl ArrayStorageProofs {
    #[cfg(test)]
    /// Replaces the present element `base[index]` with `value` through the proof in
    /// `base`'s slot, as `Vm::try_replace_record_element` would; `false` stores nothing:
    /// a slot that does not prove `base` writable, an index past the length, a hole, or a
    /// value the write barrier might log. The store is `ArrayElements::replace_in_place`, which
    /// keeps the backing's count of non-int32 values.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn replace(
        &mut self,
        heap: &mut Heap,
        base: Value,
        index: usize,
        value: Value,
    ) -> bool {
        let Some((values, bound, _)) = self.span(base, true) else {
            return false;
        };
        if value.heap_index().is_some() || index >= bound {
            return false;
        }
        // SAFETY: the writable proof covers this index and owns the backing.
        if unsafe { *values.as_ptr().add(index) }.is_deleted() {
            return false;
        }
        let array = base.direct_array_index().is_some();
        let Some((object, _, extras, arena)) = heap.object_arenas_mut(base) else {
            return false;
        };
        object.replace_element_in_place_where(array, index, value, extras, arena)
    }

    #[cfg(any(test, feature = "test-support"))]
    /// The present element `base[index]` through the proof in `base`'s slot; `None`
    /// where the slot does not prove `base`, past the length, or at a hole.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    #[quench_macros::test_visible]
    pub(crate) fn element(&self, base: Value, index: usize) -> Option<Value> {
        let (values, bound, _) = self.span(base, false)?;
        if index >= bound {
            return None;
        }
        // SAFETY: the read proof covers this index.
        let value = unsafe { *values.as_ptr().add(index) };
        (!value.is_deleted()).then_some(value)
    }

    /// No proofs.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn new() -> Self {
        Self {
            bounds: [Bound::EMPTY; ARRAY_PROOF_SLOTS],
            forgotten: [Bound::EMPTY; ARRAY_PROOF_SLOTS],
            origins: [0; ARRAY_PROOF_SLOTS],
            bases: [MaybeUninit::uninit(); ARRAY_PROOF_SLOTS],
            values: [MaybeUninit::uninit(); ARRAY_PROOF_SLOTS],
        }
    }

    /// The slot of the array `base`: its record index (the low word of a heap value) modulo the slot count. A proof
    /// is a fact of the array, not of the register that happens to hold it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn slot(base: Value) -> usize {
        (base.to_bits() as u32 as usize) % ARRAY_PROOF_SLOTS
    }

    /// The span the proof in `base`'s slot gives an access to `base` (`ElementFrame::proved_view`):
    /// its readable elements, or where `writable` those a store may replace in place, plus the
    /// 1-based origin bit (`0` or `1`); `None` where the slot does not prove `base` at that bound.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn span(
        &self,
        base: Value,
        writable: bool,
    ) -> Option<(NonNull<Value>, usize, u8)> {
        let slot = Self::slot(base);
        let bound = self.bounds[slot];
        // SAFETY: only prove installs a nonempty bound, along with its base and pointer.
        if !bound.admits(writable) || unsafe { self.bases[slot].assume_init() } != base {
            return None;
        }
        Some((
            unsafe { self.values[slot].assume_init() },
            bound.length(),
            self.origins[slot],
        ))
    }

    /// Inline and double backings use their protocol rows until retirement.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn declines(&self, base: Value) -> bool {
        let slot = Self::slot(base);
        // SAFETY: a decline always records its base.
        self.bounds[slot] == Bound::DECLINED && unsafe { self.bases[slot].assume_init() } == base
    }

    /// Whether the slot already holds a readable proof of this base.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn holds(&self, base: Value) -> bool {
        self.span(base, false).is_some()
    }

    /// Publish only after any widening has retired the previous proofs.
    fn prove(&mut self, base: Value, span: StorageSpan) -> bool {
        let slot = Self::slot(base);
        self.bases[slot].write(base);
        self.bounds[slot] = match span {
            // An empty or encoded prefix admits no access: the slot settles the decline, as for a backing it cannot
            // span, so the next access does not prove the same nothing again (a key past it is the miss's).
            StorageSpan::Inline | StorageSpan::Double => Bound::DECLINED,
            StorageSpan::Wide(_, Bound::EMPTY, _) => Bound::DECLINED,
            StorageSpan::Wide(values, bound, origin) => {
                self.origins[slot] = origin;
                self.values[slot].write(values);
                bound
            }
        };
        !matches!(span, StorageSpan::Inline)
    }

    /// A replacement can be the entire store only for a plain, mutable record.
    fn replaces(object: &Object, extras: &ExtrasArena) -> bool {
        !object.has_indexed_descriptors(extras)
            && !object.is_frozen(extras)
            && object.arguments_map(extras).is_none()
            && !object.was_used_as_prototype(extras)
    }

    /// The lane and native entry use the same proof of a wide backing.
    fn storage_span(
        object: &mut Object,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
        array: bool,
    ) -> StorageSpan {
        if array && object.is_inline_array_elements() {
            return StorageSpan::Inline;
        }
        if object.elements_where(array, extras).is_double(arena) {
            return StorageSpan::Double;
        }
        object.mutation(extras, arena).widen_elements(array);
        let replaces = Self::replaces(object, extras);
        let elements = object.elements_raw_mut_where(array, extras, arena);
        let origin = u8::from(elements.is_one_based(arena));
        if elements.is_encoded(arena) {
            return StorageSpan::Wide(NonNull::dangling(), Bound::EMPTY, origin);
        }
        let length = elements.len(arena);
        if replaces && let Some(values) = elements.unique_values(arena) {
            return StorageSpan::Wide(values, Bound::new(length, true), origin);
        }
        let values = NonNull::from(elements.wide_values(arena).expect("wide backing")).cast();
        StorageSpan::Wide(values, Bound::new(length, false), origin)
    }

    /// An in-place append can leave a valid prefix shorter than the live run.
    /// On a miss, let the next access bind the current length. Keep a settled
    /// decline until a structural change retires it.
    /// The slot keeps the bound it forgets (`forgotten`): `restore` gives it back where the backing still has that
    /// length, so a key past the prefix (a sparse or hash key) costs no new proof.
    #[inline]
    pub fn forget_prefix(&mut self, base: Value) {
        let slot = Self::slot(base);
        let bound = &mut self.bounds[slot];
        // SAFETY: an admitting bound has its base.
        if bound.admits(false) && unsafe { self.bases[slot].assume_init() } == base {
            self.forgotten[slot] = *bound;
            *bound = Bound::EMPTY;
        }
    }

    /// Whether `base`'s slot forgot a bound of `base` (`forget_prefix`) that `restore` may give back.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn forgot(&self, base: Value) -> bool {
        let slot = Self::slot(base);
        // SAFETY: only a proof records a forgotten bound, along with its base.
        self.forgotten[slot] != Bound::EMPTY && unsafe { self.bases[slot].assume_init() } == base
    }

    /// Gives back the bound `base`'s slot forgot (`forgot`) where the backing still holds `live` elements: no
    /// retirement ran since (it clears `forgotten`), so the span is the same.
    #[inline]
    pub fn restore(&mut self, base: Value, live: usize) -> bool {
        let slot = Self::slot(base);
        let forgotten = self.forgotten[slot];
        if forgotten == Bound::EMPTY || forgotten.length() != live {
            return false;
        }
        self.bounds[slot] = forgotten;
        true
    }

    /// Proves nothing, until the next `prove`.
    #[inline]
    pub fn retire(&mut self) {
        self.bounds = [Bound::EMPTY; ARRAY_PROOF_SLOTS];
        self.forgotten = [Bound::EMPTY; ARRAY_PROOF_SLOTS];
    }

    /// Retires only declined slots (`Bound::DECLINED`), keeping all wide array proofs alive.
    #[inline]
    pub fn retire_declined(&mut self) {
        for bound in &mut self.bounds {
            if *bound == Bound::DECLINED {
                *bound = Bound::EMPTY;
            }
        }
    }
}

impl Heap {
    /// Whether a store of `stored` into the indexed store of the record array or record object
    /// `base` logs nothing in the write barrier, as `unlogged_array_mutation` admits it:
    /// the gate of a proved heap-value replacement (`ElementFrame::array_store_gate`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_store_unlogged(&self, base: Value, stored: Value) -> bool {
        if let Some(record_id) = base.direct_array_index() {
            return !self.array_records.store_logs(record_id, stored);
        }
        base.direct_object_index()
            .is_some_and(|record_id| !self.object_records.store_logs(record_id, stored))
    }

    /// The record `base` names, with the arenas its elements live in, borrowed apart: the
    /// record array or record object, and whether it is an array. `None` for any other value.
    /// Proving and widening write no reference into the record, so no barrier applies.
    fn record_subject_of(
        &mut self,
        base: Value,
    ) -> Option<(&mut Object, &mut ExtrasArena, &mut ElementArena, bool)> {
        let extras = &mut self.extras_arena;
        let arena = &mut self.element_arena;
        if let Some(record_id) = base.direct_array_index() {
            // SAFETY: a direct-array Value names a live record; `&mut self` is exclusive.
            let array: &mut ArrayObject =
                unsafe { self.array_records.get_live_mut_unbarriered(record_id) };
            let object: &mut Object = array;
            return Some((object, extras, arena, true));
        }
        let record_id = base.direct_object_index()?;
        // SAFETY: a direct-object Value names a live record; `&mut self` is exclusive.
        let object: &mut Object = unsafe { self.object_records.get_live_mut_unbarriered(record_id) };
        Some((object, extras, arena, false))
    }

    /// Widens the encoded backing of the indexed store of the record array or record object
    /// `base` (`ArrayElements::widen`), as a loop entry that reads it in place needs; any other
    /// value is left as it is.
    pub fn widen_array_elements(&mut self, base: Value) {
        let Some((object, extras, arena, array)) = self.record_subject_of(base) else {
            return;
        };
        object.mutation(extras, arena).widen_elements(array);
    }

    pub fn prove_array_storage(
        &mut self,
        proofs: &mut ArrayStorageProofs,
        base: Value,
    ) -> bool {
        let Some((object, extras, arena, array)) = self.record_subject_of(base) else {
            return false;
        };
        if !array && object.elements_where(false, extras).is_empty(arena) {
            return false;
        }
        let span = ArrayStorageProofs::storage_span(object, extras, arena, array);
        let armed: *mut ArrayStorageProofs = proofs;
        if ARMED_PROOFS.get() != armed {
            retire_array_storage_proofs();
            ARMED_PROOFS.set(armed);
        }
        proofs.prove(base, span)
    }
}

impl Heap {
    /// `array_storage_span` for an array whose backing holds raw doubles (`Elements::is_double`):
    /// its first word, the words a read may reach, those a store of a Number may replace in
    /// place (zero where none may), and the logical element origin (`1` for 1-based Lua arrays,
    /// `0` otherwise). A hole is `Value::DELETED`'s word (`decode_double`), which
    /// the span's reader tests for. A tagged backing is no span here, and this widens none.
    /// Valid until the next change that retires proofs, as `array_storage_span` is.
    pub fn array_double_span(&mut self, base: Value) -> Option<(NonNull<u64>, usize, usize, i64)> {
        base.direct_array_index()?;
        let (array, extras, arena, _) = self.record_subject_of(base)?;
        if array.is_inline_array_elements() {
            return None;
        }
        let origin = i64::from(array.is_one_based_array(extras, arena));
        let elements = array.elements_where(true, extras);
        let length = elements.len(arena).min(i32::MAX as usize);
        let values = elements.double_values(arena)?;
        let replaces =
            ArrayStorageProofs::replaces(array, extras) && elements.owns_double_words(arena);
        // SAFETY: a slice's pointer is never null.
        let words = unsafe { NonNull::new_unchecked(values.as_ptr().cast_mut().cast::<u64>()) };
        Some((words, length, if replaces { length } else { 0 }, origin))
    }

    /// The dense storage of the record array `base` names, as `ArrayStorageProofs::prove`
    /// would prove it: its first element, the elements a read may reach, those a store
    /// of a Number may replace in place (zero where none may), and the logical element origin
    /// (`1` for 1-based Lua arrays, `0` otherwise). `None` for any other value.
    /// Valid until the next change that retires proofs
    /// (`retire_array_storage_proofs`): a caller holds it across no call or allocation.
    pub fn array_storage_span(
        &mut self,
        base: Value,
    ) -> Option<(NonNull<Value>, usize, usize, i64)> {
        base.direct_array_index()?;
        let (array, extras, arena, _) = self.record_subject_of(base)?;
        let StorageSpan::Wide(values, bound, origin) =
            ArrayStorageProofs::storage_span(array, extras, arena, true)
        else {
            return None;
        };
        let writable = if bound.admits(true) {
            bound.length()
        } else {
            0
        };
        Some((values, bound.length(), writable, i64::from(origin)))
    }
}

/// The proofs that hold any proof on this thread (`ArrayStorageProofs::prove` arms
/// them), null when none do: only a lane run's proofs prove, and only between its entry
/// and exit, each of which retires (`LaneProofScope`). A `#[thread_local]` static rather
/// than `thread_local!`, whose access stayed an out-of-line call at each retirement (V8-v7
/// DeltaBlue, Callgrind: 215K calls, 0.23% of its instructions with the push growth path
/// it kept out of line).
#[thread_local]
static ARMED_PROOFS: std::cell::Cell<*mut ArrayStorageProofs> =
    std::cell::Cell::new(std::ptr::null_mut());

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn index_free_chain_link() -> u64 {
    INDEX_FREE_CHAIN_LINK.get()
}

/// The address of the thread's armed-proofs word (`ARMED_PROOFS`), which a stencil row reads
/// through `JsStepDispatch::armed_array_proofs`: the word is null while no lane run's proofs
/// are armed. The address is stable for the thread's life, so the row sees each arm and
/// retirement as it happens.
pub fn armed_proofs_address() -> usize {
    ARMED_PROOFS.as_ptr().addr()
}

/// The word that holds no index-free chain link: the mirror's value while no proof covers the
/// chain of `Array.prototype`.
pub const NO_INDEX_FREE_CHAIN_LINK: u64 = 0;

/// The encoded link of `Array.prototype` while the held index-free chain proof covers its chain,
/// else `NO_INDEX_FREE_CHAIN_LINK`: the word a push row matches a dense array's prototype link
/// against (`JsStepDispatch::array_chain_index_free_address`). It mirrors the proof, so it is
/// written only with that proof: `prove_index_free_chain` sets it with the proof it records, and
/// `Proofs::retire` clears it with the proof. A `#[thread_local]` static like `ARMED_PROOFS`.
#[thread_local]
static INDEX_FREE_CHAIN_LINK: std::cell::Cell<u64> = std::cell::Cell::new(NO_INDEX_FREE_CHAIN_LINK);

/// The address of the thread's index-free chain link word (`INDEX_FREE_CHAIN_LINK`), which a
/// stencil row reads through `JsStepDispatch::array_chain_index_free_address`. The address is
/// stable for the thread's life, so the row sees each set and clear as it happens.
pub fn index_free_chain_link_address() -> usize {
    INDEX_FREE_CHAIN_LINK.as_ptr().addr()
}

/// Sets the index-free chain link word to `link`, an encoded prototype link, or to
/// `NO_INDEX_FREE_CHAIN_LINK`. The word mirrors the held proof of `Array.prototype`'s chain
/// only: `Dependencies` writes it with that proof and clears it with every chain proof.
pub fn set_index_free_chain_link(link: u64) {
    INDEX_FREE_CHAIN_LINK.set(link);
}

impl Heap {
    /// Whether the array or object `value` names keeps ordinary elements (`Object::holds_ordinary_elements`):
    /// the proof an element store row is made on, at its miss edge.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn holds_ordinary_elements(&self, value: Value) -> bool {
        self.record_array(value)
            .is_some_and(|array| array.holds_ordinary_elements(&self.extras_arena))
            || self
                .object_record(value)
                .is_some_and(|object| object.holds_ordinary_elements(&self.extras_arena))
    }
}

/// Retires the armed proofs (`ARMED_PROOFS`): a change that may falsify one is about to
/// happen, or the lane run that made them enters a nested run or ends. Where no proof is
/// held this only reads the thread's pointer.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn retire_array_storage_proofs() {
    let proofs = ARMED_PROOFS.get();
    if !proofs.is_null() {
        retire_armed(proofs);
    }
}

/// Retires only declined (`Bound::DECLINED`) slots in `ARMED_PROOFS`, preserving wide array proofs.
#[inline]
pub(crate) fn retire_declined_array_proofs() {
    let proofs = ARMED_PROOFS.get();
    if !proofs.is_null() {
        // SAFETY: armed proofs belong to the running lane and no reference to them is held across this call.
        unsafe { (*proofs).retire_declined() };
    }
}

#[cold]
#[inline(never)]
fn retire_armed(proofs: *mut ArrayStorageProofs) {
    ARMED_PROOFS.set(std::ptr::null_mut());
    // SAFETY: armed proofs belong to the running lane, live until it retires them at its
    // exit, and no reference to them is held across the operation retiring them.
    unsafe { (*proofs).retire() };
}

/// A lane run's span for its proofs: entering retires the enclosing run's, which does not
/// see what changes while this one runs, and leaving (also by unwinding) retires the run's
/// own, which end with it. Declared after the run's context, so it leaves first.
pub struct LaneProofScope(());

impl LaneProofScope {
    #[inline]
    pub fn enter() -> Self {
        retire_array_storage_proofs();
        Self(())
    }
}

impl Drop for LaneProofScope {
    #[inline]
    fn drop(&mut self) {
        retire_array_storage_proofs();
    }
}

#[cfg(test)]
mod tests;
