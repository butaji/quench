//! The interpreter's readings of the element operations on `Concrete`: the runtime's callers
//! and the tests run the same staged rows the specializer emits.

use super::super::{Concrete, EdgeEvent, FactEdge, proof};
use super::backing::{any_backing_element, array_backing, array_length, resizable_backing};
#[cfg(test)]
use super::write::replace_element;
use super::write::{append_in_room, other, recount, replace_uncounted_element};
use super::*;
use crate::heap::ELEMENT_RUN_OTHERS_OFFSET;
use core::num::NonZeroU32;

pub(in super::super) type Immediate = proof::Value<proof::ImmediateElement, crate::Value>;

/// The first use of a tagged value as an unlogged element.
#[inline(always)]
pub(in super::super) fn immediate(value: crate::Value) -> Option<Immediate> {
    Immediate::element(value, &FactEdge::at(EdgeEvent::Miss))
}

#[cfg(test)]
/// The interpreter's reading of `replace_element` at `index` of the backing whose first value
/// `values` addresses.
///
/// # Safety
/// The backing is its array's own, alive, and holds `index`.
#[inline(always)]
pub(crate) unsafe fn concrete_replace_element(
    values: *mut crate::Value,
    index: usize,
    value: crate::Value,
) {
    let mut stage = Concrete::new(std::ptr::null());
    // SAFETY: the caller's contract.
    let address = unsafe { values.add(index) };
    let old = unsafe { address.read() };
    replace_element(
        &mut stage,
        values as u64,
        address as u64,
        old.to_bits(),
        value.to_bits(),
    );
}

/// `concrete_replace_element` of the elements at `first + step * k` by `values`'s items, the
/// backing's count of others recounted once for all of them.
///
/// # Safety
/// As `concrete_replace_element`, for every index.
#[inline(always)]
pub unsafe fn concrete_replace_elements(
    backing: *mut crate::Value,
    first: isize,
    step: isize,
    values: impl Iterator<Item = crate::Value>,
) {
    let mut stage = Concrete::new(std::ptr::null());
    let others = stage.load_u32(
        Region::Elements.mutable(),
        backing as u64,
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
    );
    let counted = others != u64::from(crate::heap::OTHERS_UNKNOWN);
    let (mut added, mut removed) = (0u64, 0u64);
    for (k, value) in values.enumerate() {
        // SAFETY: the caller's contract.
        let address = unsafe { backing.offset(first + step * k as isize) };
        if counted {
            added += other(&mut stage, value.to_bits());
            removed += other(&mut stage, unsafe { address.read() }.to_bits());
        }
        replace_uncounted_element(&mut stage, address as u64, value.to_bits());
    }
    if added != removed {
        let others = recount(&mut stage, others, added, removed);
        stage.store_u32(
            Region::Elements.mutable(),
            backing as u64,
            from_values(ELEMENT_RUN_OTHERS_OFFSET),
            others,
        );
    }
}

/// `concrete_replace_elements` of the contiguous elements from `first` by `values`, in
/// passes the compiler vectorizes: count the others leaving and arriving, then copy.
///
/// # Safety
/// As `concrete_replace_element`, for every index.
#[inline(always)]
pub unsafe fn concrete_replace_run(backing: *mut crate::Value, first: usize, values: &[u64]) {
    let mut stage = Concrete::new(std::ptr::null());
    // SAFETY: the caller's contract.
    let elements =
        unsafe { std::slice::from_raw_parts_mut(backing.add(first).cast::<u64>(), values.len()) };
    let others = stage.load_u32(
        Region::Elements.mutable(),
        backing as u64,
        from_values(ELEMENT_RUN_OTHERS_OFFSET),
    );
    if others != u64::from(crate::heap::OTHERS_UNKNOWN) {
        let count = |bits: &[u64]| {
            bits.iter()
                .map(|&bits| other(&mut Concrete::new(std::ptr::null()), bits))
                .sum::<u64>()
        };
        let (added, removed) = (count(values), count(elements));
        if added != removed {
            let others = recount(&mut stage, others, added, removed);
            stage.store_u32(
                Region::Elements.mutable(),
                backing as u64,
                from_values(ELEMENT_RUN_OTHERS_OFFSET),
                others,
            );
        }
    }
    elements.copy_from_slice(values);
}

/// The interpreter's reading of `append_in_room`: `value` appended to the direct array `array` among
/// the array records at `record_base` where its backing is writable and has room; false (changing
/// nothing) leaves the append to the VM, which grows the backing. A reference passes the write
/// barrier and a hole is no element, so neither is a word the row appends.
#[inline(always)]
pub(crate) fn concrete_append_in_room(
    heap: &mut crate::heap::Heap,
    array: crate::Value,
    value: crate::Value,
) -> bool {
    let Some(element) = immediate(value) else { return false };
    let value = element.word();
    let Some(record_base) = heap.array_record_base() else { return false };
    let mut stage = Concrete::for_elements(heap.element_arena());
    array_backing(&mut stage, record_base as u64, array.to_bits(), ())
        .and_then(|backing| resizable_backing(&mut stage, backing, ()))
        .and_then(|backing| append_in_room(&mut stage, backing, backing.length, value.to_bits(), ()))
        .is_some()
}

/// The interpreter's reading of `other`.
#[inline(always)]
pub(crate) fn concrete_other(value: crate::Value) -> u32 {
    other(&mut Concrete::new(std::ptr::null()), value.to_bits()) as u32
}

/// The interpreter's reading of `recount`.
#[inline(always)]
pub(crate) fn concrete_recount(others: u32, added: u32, removed: u32) -> u32 {
    recount(
        &mut Concrete::new(std::ptr::null()),
        u64::from(others),
        u64::from(added),
        u64::from(removed),
    ) as u32
}

/// The interpreter's reading of `dense_element` over `elements`.
#[cfg(test)]
#[inline(always)]
pub(crate) fn concrete_dense_element(
    elements: &[crate::Value],
    index: usize,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(std::ptr::null());
    dense_element(
        &mut stage,
        elements.as_ptr() as u64,
        elements.len() as u64,
        index as u64,
        (),
    )
    .map(|(_, value)| crate::Value::from_bits(value))
}

/// The interpreter's reading of `array_length`: the `length` of the direct array `base` among the
/// array records at `record_base`, as the int32 it reads as.
#[inline(always)]
pub(crate) fn concrete_array_length(
    heap: &crate::heap::Heap,
    base: crate::Value,
) -> Option<crate::Value> {
    let record_base = heap.array_record_base()?;
    let mut stage = Concrete::for_elements(heap.element_arena());
    array_length(&mut stage, record_base as u64, base.to_bits(), ()).map(crate::Value::from_bits)
}

/// `any_backing_element` on `Concrete`: the interpreter's read of element `index` of `base`.
#[inline(always)]
pub(crate) fn concrete_record_element(
    heap: &crate::heap::Heap,
    base: crate::Value,
    index: usize,
) -> Option<crate::Value> {
    let record_base = heap.array_record_base()?;
    let mut stage = Concrete::for_elements(heap.element_arena());
    any_backing_element(
        &mut stage,
        record_base as u64,
        None,
        base.to_bits(),
        index as u64,
        (),
    )
    .map(crate::Value::from_bits)
}

/// The count changes meaning at the heap write. Only a committed prefix
/// can supply a last index or a fuel debit to the register projection.
pub(in super::super) struct Requested(NonZeroU32);
pub(in super::super) struct Stored(NonZeroU32);

#[must_use]
pub(in super::super) struct FillRange<Phase = Requested> {
    first: u32,
    count: Phase,
    stride: NonZeroU32,
}

impl FillRange<Stored> {
    #[inline]
    pub(in super::super) fn count(&self) -> u32 {
        self.count.0.get()
    }

    #[inline]
    pub(in super::super) fn delta(&self) -> u32 {
        (self.count() - 1) * self.stride.get()
    }

    #[inline]
    pub(in super::super) fn last(&self) -> u32 {
        self.first + self.delta()
    }
}

impl FillRange {
    #[inline]
    pub(in super::super) fn new(first: u32, count: u32, stride: NonZeroU32) -> Option<Self> {
        Some(Self { first, count: Requested(NonZeroU32::new(count)?), stride })
    }

    #[inline]
    fn stored(self, completed: u64) -> Option<FillRange<Stored>> {
        // A prefix cannot exceed the original nonzero u32 request.
        let count = Stored(NonZeroU32::new(completed as u32)?);
        Some(FillRange { count, first: self.first, stride: self.stride })
    }

    /// Both loop forms commit their register effects only after a nonempty
    /// prefix. The frame owns all heap and prototype lookups.
    #[inline]
    pub(in super::super) fn store<F: super::super::NumericFrame<Concrete>>(
        self,
        stage: &mut Concrete,
        frame: &mut F,
        base: crate::bytecode::Register,
        element: Immediate,
    ) -> Option<FillRange<Stored>> {
        let object = frame.tagged(stage, base);
        let records = frame.addition_records(stage)?;
        let chain = frame.index_free_chain(stage)?;
        fill_prefix(stage, records, chain, object, element, self)
    }

    /// Only consecutive stores may grow the run. A gap must take the
    /// ordinary insertion path with its own lookup and storage policy.
    fn within(&self, available: u64) -> u64 {
        let stride = u64::from(self.stride.get());
        if u64::from(self.count.0.get() - 1) * stride < available {
            return u64::from(self.count.0.get());
        }
        available.div_ceil(stride)
    }

    fn append_count(&self, existing: u64) -> u64 {
        if self.stride.get() == 1 { u64::from(self.count.0.get()) - existing } else { 0 }
    }
}

/// The maximal prefix this backing accepts without guest code,
/// allocation or an exit. The writable proof expires on return. Existing
/// slots (including holes) use the same accounting as a strided replacement.
/// Appends never read the uninitialized suffix.
#[inline]
pub(super) fn fill_prefix(
    stage: &mut Concrete,
    records: u64,
    chain: u64,
    base: u64,
    element: Immediate,
    range: FillRange,
) -> Option<FillRange<Stored>> {
    let (backing, [double, origin, flagged]) =
        super::write::fillable_backing(stage, records, chain, base, ())?;
    let value = element.word();
    if double != 0 || (origin != 0 && value.is_undefined()) {
        return None;
    }
    let start = u64::from(range.first).checked_sub(origin)?;
    let existing = range.within(backing.length.checked_sub(start)?);
    // SAFETY: fillable_backing proved a plain, unique wide run with
    // no inherited key or hook. The whole range lies below its length.
    if existing != 0 {
        let repeated = std::iter::repeat_n(value, existing as usize);
        unsafe {
            concrete_replace_elements(backing.values as *mut crate::Value, start as isize, range.stride.get() as isize, repeated);
        }
    }
    let extra = range.append_count(existing);
    let appended = super::write::append_run(stage, backing, flagged, element, extra);
    range.stored(existing + appended)
}
