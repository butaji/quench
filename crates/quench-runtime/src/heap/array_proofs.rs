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
//! (`ArrayElements::clone`), an object becoming frozen (`Object::set_frozen`, the only
//! writer of the frozen bit), a prototype (`Object::mark_as_prototype`) or gaining indexed
//! descriptors or an arguments map, and every
//! collection, whose sweep may free an array and reuse its record. An array's identity is
//! its value: a live value names one record, and only a collection frees one. A proof
//! therefore holds, whatever ran since it was made, until the next retirement, and a record
//! whose base register holds the proved value needs no other guard. Retirement zeroes the
//! bounds, so a retired slot proves nothing and its accesses take their generic records,
//! which are exact. Native loop code appends within capacity without retiring
//! (`LENGTH_FROM_VALUES`): a proof then bounds fewer elements than the array has, which
//! only declines more accesses. The lane retires its proofs itself where its own state
//! could carry one past a change: entering a nested run, ending its own, and restoring a
//! context a native's callback copied.

#[cfg(test)]
use super::ArrayElements;
use super::{Heap, Object};
use crate::value::Value;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

/// Proof slots of a lane run. A record reads the slot of its base register
/// (`ArrayStorageProofs::slot`): a loop's distinct base registers rarely share one, and the
/// lane gives no proved record to a base whose slot another of its loop's bases takes
/// (`specialize_proved_arrays`). Eight keep a run's bounds in two 64-byte lines.
pub(crate) const ARRAY_PROOF_SLOTS: usize = 8;
const _: () = assert!(
    ARRAY_PROOF_SLOTS <= u8::BITS as usize,
    "one `declined` bit per slot"
);

/// A lane run's array storage proofs, by slot. The bounds come first and are the only words
/// a run starts by writing; a slot's base and values are read only below a nonzero bound,
/// which `ArrayStorageProofs::prove` writes with them.
#[repr(C)]
pub struct ArrayStorageProofs {
    /// Elements a read may reach: the array's length, zero for an unproved slot.
    readable: [usize; ARRAY_PROOF_SLOTS],
    /// Elements a store may replace in place: the length, or zero where the array admits
    /// no in-place replacement.
    writable: [usize; ARRAY_PROOF_SLOTS],
    /// The proved array value.
    bases: [MaybeUninit<Value>; ARRAY_PROOF_SLOTS],
    /// Its first element.
    values: [MaybeUninit<NonNull<Value>>; ARRAY_PROOF_SLOTS],
    /// One bit per slot, bit `slot`: whether the run settled the slot's base as a backing no proof
    /// spans (inline elements or binary64 words, `ArrayStorageProofs::declines`): its accesses
    /// take their own check without proving it again. Cleared with the bounds at each retirement.
    declined: u8,
    /// One bit per slot, bit `slot`: whether the proved array uses 1-based indexing (`1`) or
    /// 0-based indexing (`0`). Cleared with the bounds at each retirement.
    one_based: u8,
}

impl Default for ArrayStorageProofs {
    fn default() -> Self {
        Self::new()
    }
}

impl ArrayStorageProofs {
    #[cfg(test)]
    /// Replaces the present element `base[index]` with `value` through the proof in
    /// `register`'s slot, as `Vm::try_replace_record_element` would; `false` stores nothing:
    /// a slot that does not prove `base` writable, an index past the length, a hole, or a
    /// value the write barrier might log.
    #[inline(always)]
    pub(crate) fn replace(
        &mut self,
        register: u16,
        base: Value,
        index: usize,
        value: Value,
    ) -> bool {
        let slot = Self::slot(register);
        let bound = self.writable[slot];
        if value.heap_index().is_some() || index >= bound || !self.proves(slot, bound, base) {
            return false;
        }
        // SAFETY: as in `element`; a nonzero writable bound proves the backing this array's
        // own and in-place replacement its whole store.
        let values = unsafe { self.values[slot].assume_init() };
        if unsafe { *values.as_ptr().add(index) }.is_deleted() {
            return false;
        }
        // SAFETY: as above.
        unsafe { ArrayElements::replace_through(values, index, value) };
        true
    }

    #[cfg(any(test, feature = "test-support"))]
    /// The present element `base[index]` through the proof in `register`'s slot; `None`
    /// where the slot does not prove `base`, past the length, or at a hole.
    #[inline(always)]
    #[quench_macros::test_visible]
    pub(crate) fn element(&self, register: u16, base: Value, index: usize) -> Option<Value> {
        let slot = Self::slot(register);
        let bound = self.readable[slot];
        if index >= bound || !self.proves(slot, bound, base) {
            return None;
        }
        // SAFETY: the proof holds (module documentation): `index` is below the length of
        // the backing whose first element `values` names.
        let value = unsafe { *self.values[slot].assume_init().as_ptr().add(index) };
        (!value.is_deleted()).then_some(value)
    }

    /// No proofs.
    #[inline(always)]
    pub const fn new() -> Self {
        Self {
            readable: [0; ARRAY_PROOF_SLOTS],
            writable: [0; ARRAY_PROOF_SLOTS],
            // Initialized, so `declines` reads a never proved slot's base.
            bases: [MaybeUninit::zeroed(); ARRAY_PROOF_SLOTS],
            values: [MaybeUninit::new(NonNull::dangling()); ARRAY_PROOF_SLOTS],
            declined: 0,
            one_based: 0,
        }
    }

    /// The slot of base register `register`.
    #[inline(always)]
    pub fn slot(register: u16) -> usize {
        usize::from(register) % ARRAY_PROOF_SLOTS
    }

    /// Whether `register`'s slot proves `base` at a bound of `bound`, which is nonzero.
    #[inline(always)]
    fn proves(&self, slot: usize, bound: usize, base: Value) -> bool {
        // SAFETY: a nonzero bound was written by `prove` with the slot's base.
        bound != 0 && unsafe { self.bases[slot].assume_init() } == base
    }

    /// The span the proof in `register`'s slot gives an access to `base` (`ElementFrame::proved_view`):
    /// its readable elements, or where `writable` those a store may replace in place, plus the
    /// 1-based origin bit (`0` or `1`); `None` where the slot does not prove `base` at that bound.
    #[inline(always)]
    pub fn span(
        &self,
        register: u16,
        base: Value,
        writable: bool,
    ) -> Option<(NonNull<Value>, usize, u8)> {
        let slot = Self::slot(register);
        let bound = if writable {
            self.writable[slot]
        } else {
            self.readable[slot]
        };
        // SAFETY: a proved slot's values were written by `prove` with its bound.
        self.proves(slot, bound, base).then(|| {
            (
                unsafe { self.values[slot].assume_init() },
                bound,
                (self.one_based >> slot) & 1,
            )
        })
    }

    /// Whether this run settled `base` in `register`'s slot as a double backing no proof spans.
    #[inline(always)]
    pub fn declines(&self, register: u16, base: Value) -> bool {
        let slot = Self::slot(register);
        // SAFETY: every slot's base is initialized (`new`).
        self.declined >> slot & 1 != 0 && unsafe { self.bases[slot].assume_init() } == base
    }

    /// Whether `register`'s slot proves `base`, whether or not an access through it hit.
    #[inline(always)]
    pub fn holds(&self, register: u16, base: Value) -> bool {
        let slot = Self::slot(register);
        self.proves(slot, self.readable[slot], base)
    }

    /// Proves the indexed store of `object`, the record `base` names (an array's where `array`),
    /// in `register`'s slot.
    fn prove(&mut self, register: u16, base: Value, object: &mut Object, array: bool) {
        let slot = Self::slot(register);
        let replaces = !object.has_indexed_descriptors()
            && !object.is_frozen()
            && object.arguments_map().is_none()
            && !object.was_used_as_prototype();
        // An inline element array holds its elements in its payload, not a backing: declined,
        // as a double backing is, so repeated loop iterations skip re-probing.
        let inline = array && object.is_inline_array_elements();
        let double = !inline && object.elements_where(array).is_double();
        let declined = inline || double;
        let bit = 1 << slot;
        self.declined = self.declined & !bit | u8::from(declined) << slot;
        let one_based = !inline && object.elements_where(array).is_one_based();
        self.one_based = self.one_based & !bit | u8::from(one_based) << slot;
        self.bases[slot] = MaybeUninit::new(base);
        if declined {
            self.readable[slot] = 0;
            self.writable[slot] = 0;
            return;
        }
        let (values, length, writable) = Self::wide_span(object, array, replaces);
        self.readable[slot] = length;
        self.writable[slot] = writable;
        self.values[slot] = MaybeUninit::new(values);
    }

    /// A wide backing's span as `prove` proves it: its first element, the elements a read reaches,
    /// and those a store replaces in place where `replaces` and the backing is the array's own.
    fn wide_span(
        object: &mut Object,
        array: bool,
        replaces: bool,
    ) -> (NonNull<Value>, usize, usize) {
        // A bound below 2^31 lets an int32 key reach `element` and `replace` as its u32 bits
        // (`ElementFrame::index_offset`): a negative key lands at or above 2^31, past
        // every bound, so the bounds test is also the sign test. No dense backing is that long.
        // A narrow backing proves no index (`ArrayElements::is_narrow`): reads take the long way.
        let length = if object.elements_where(array).is_encoded() {
            0
        } else {
            object.elements_where(array).len().min(i32::MAX as usize)
        };
        let unique = object.elements_raw_mut_where(array).unique_values();
        let (values, writable) = match unique.filter(|_| replaces && length != 0) {
            Some(values) => (values, length),
            None => match object.elements_where(array).wide_values() {
                // SAFETY: a slice's pointer is never null.
                Some(wide) => (
                    unsafe { NonNull::new_unchecked(wide.as_ptr().cast_mut()) },
                    0,
                ),
                None => (NonNull::dangling(), 0),
            },
        };
        (values, length, writable)
    }

    /// Proves nothing, until the next `prove`.
    pub fn retire(&mut self) {
        self.readable = [0; ARRAY_PROOF_SLOTS];
        self.writable = [0; ARRAY_PROOF_SLOTS];
        self.declined = 0;
        self.one_based = 0;
    }
}

impl Heap {
    /// Whether a store of `stored` into the indexed store of the record array or record object
    /// `base` logs nothing in the write barrier, as `record_array_store_mut_unlogged` admits it:
    /// the gate of a proved heap-value replacement (`ElementFrame::array_store_gate`).
    #[inline(always)]
    pub fn array_store_unlogged(&self, base: Value, stored: Value) -> bool {
        if let Some(record_id) = base.direct_array_index() {
            return !self.array_records.store_logs(record_id, stored);
        }
        base.direct_object_index()
            .is_some_and(|record_id| !self.object_records.store_logs(record_id, stored))
    }

    /// Proves the storage of `base` in `register`'s slot of `proofs` when `base` names a
    /// record array; `false` for any other value.
    /// Widens the encoded backing of the indexed store of the record array or record object
    /// `base` (`ArrayElements::widen`), as a loop entry that reads it in place needs; any other
    /// value is left as it is.
    pub fn widen_array_elements(&mut self, base: Value) {
        // SAFETY: direct-array and direct-object Values name live records; `&mut self` is
        // exclusive; widening writes no reference into the record, so no barrier applies.
        let (object, array): (&mut Object, bool) =
            if let Some(record_id) = base.direct_array_index() {
                (
                    unsafe { self.array_records.get_live_mut_unbarriered(record_id) },
                    true,
                )
            } else if let Some(record_id) = base.direct_object_index() {
                (
                    unsafe { self.object_records.get_live_mut_unbarriered(record_id) },
                    false,
                )
            } else {
                return;
            };
        if !(array && object.is_inline_array_elements())
            && object.elements_where(array).is_encoded()
        {
            retire_array_storage_proofs();
            object.elements_raw_mut_where(array).widen();
        }
    }

    pub fn prove_array_storage(
        &mut self,
        proofs: &mut ArrayStorageProofs,
        register: u16,
        base: Value,
    ) -> bool {
        // SAFETY: direct-array and direct-object Values name live records; `&mut self` is
        // exclusive; proving writes nothing into the record, so no barrier applies.
        let (object, array): (&mut Object, bool) =
            if let Some(record_id) = base.direct_array_index() {
                (
                    unsafe { self.array_records.get_live_mut_unbarriered(record_id) },
                    true,
                )
            } else if let Some(record_id) = base.direct_object_index() {
                let object = unsafe { self.object_records.get_live_mut_unbarriered(record_id) };
                // An object without elements has no store to prove (its extras hold its backing).
                if object.elements_where(false).is_empty() {
                    return false;
                }
                (object, false)
            } else {
                return false;
            };
        // A proof's reads read `Value` words, which a double backing's are not: such a store keeps
        // its kind, settled as declined (`ArrayStorageProofs::declines`), and takes the element rows'
        // own check, which decodes it. Widening it would lose the kind for good (`KEEP_WIDE`). Any
        // other store a lane proves is hot (an inline element array is declined, `ArrayStorageProofs::prove`): its reads take the proof's wide values.
        let inline = array && object.is_inline_array_elements();
        if !inline
            && object.elements_where(array).is_encoded()
            && !object.elements_where(array).is_double()
        {
            object.elements_raw_mut_where(array).widen();
        }
        let armed: *mut ArrayStorageProofs = proofs;
        if ARMED_PROOFS.get() != armed {
            retire_array_storage_proofs();
            ARMED_PROOFS.set(armed);
        }
        proofs.prove(register, base, object, array);
        !inline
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
        let record_id = base.direct_array_index()?;
        // SAFETY: as in `prove_array_storage`.
        let array = unsafe { self.array_records.get_live_mut_unbarriered(record_id) };
        if array.is_inline_elements() {
            return None;
        }
        let origin = i64::from(array.is_one_based());
        let length = array.elements().len().min(i32::MAX as usize);
        let values = array.elements().double_values()?;
        let replaces = !array.has_indexed_descriptors()
            && !array.is_frozen()
            && array.arguments_map().is_none()
            && !array.was_used_as_prototype()
            && array.elements().owns_double_words();
        // SAFETY: a slice's pointer is never null.
        let words = unsafe { NonNull::new_unchecked(values.as_ptr().cast_mut().cast::<u64>()) };
        Some((words, length, if replaces { length } else { 0 }, origin))
    }

    /// The dense storage of the record array `base` names, as `ArrayStorageProofs::prove`
    /// would prove it: its first element, the elements a read may reach, those a store
    /// of a Number may replace in place (zero where none may), and the logical element origin
    /// (`1` for 1-based Lua arrays, `0` otherwise). `None` for any other value.
    /// Valid until the next change that retires proofs
    /// (`retire_array_storage_proofs`): a loop kernel holds it across no call or allocation.
    pub fn array_storage_span(
        &mut self,
        base: Value,
    ) -> Option<(NonNull<Value>, usize, usize, i64)> {
        let record_id = base.direct_array_index()?;
        // SAFETY: as in `prove_array_storage`.
        let array = unsafe { self.array_records.get_live_mut_unbarriered(record_id) };
        // The span is read and written as wide values: a double backing is no span (its words
        // are Numbers), and taking one would widen it for good.
        if array.is_inline_elements() || array.elements().is_double() {
            return None;
        }
        let origin = i64::from(array.is_one_based());
        array.widen_elements();
        let replaces = !array.has_indexed_descriptors()
            && !array.is_frozen()
            && array.arguments_map().is_none()
            && !array.was_used_as_prototype();
        let length = array.elements().len().min(i32::MAX as usize);
        Some(match array.unique_values().filter(|_| replaces) {
            Some(values) => (values, length, length, origin),
            // SAFETY: a slice's pointer is never null.
            None => (
                unsafe { NonNull::new_unchecked(array.elements().as_slice().as_ptr().cast_mut()) },
                length,
                0,
                origin,
            ),
        })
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
/// `NO_INDEX_FREE_CHAIN_LINK`.
pub fn set_index_free_chain_link(link: u64) {
    INDEX_FREE_CHAIN_LINK.set(link);
}

/// Retires the armed proofs (`ARMED_PROOFS`): a change that may falsify one is about to
/// happen, or the lane run that made them enters a nested run or ends. Where no proof is
/// held this only reads the thread's pointer.
#[inline(always)]
pub fn retire_array_storage_proofs() {
    let proofs = ARMED_PROOFS.get();
    if !proofs.is_null() {
        retire_armed(proofs);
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
#[path = "array_proofs/tests.rs"]
mod tests;
