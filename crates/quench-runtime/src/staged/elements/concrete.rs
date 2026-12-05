//! The interpreter's readings of the element operations on `Concrete`: the runtime's callers
//! and the tests run the same staged rows the specializer emits.

use super::super::Concrete;
use super::backing::{any_backing_element, array_backing, array_length, writable_backing};
use super::write::{append_in_room, other, recount, replace_uncounted_element};
#[cfg(any(test, feature = "test-support"))]
use super::write::replace_element;
use super::*;

#[cfg(any(test, feature = "test-support"))]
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
    // A value of the old one's kind (both int32, or both others) leaves the count as it is,
    // exact or unknown, so only the element is written: a double over a double (V8-v7
    // NavierStokes) skips the count's load, recount and store.
    if other(&mut stage, value.to_bits()) == other(&mut stage, old.to_bits()) {
        replace_uncounted_element(&mut stage, address as u64, value.to_bits());
        return;
    }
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
        crate::heap::OTHERS_FROM_VALUES,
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
            crate::heap::OTHERS_FROM_VALUES,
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
        crate::heap::OTHERS_FROM_VALUES,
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
                crate::heap::OTHERS_FROM_VALUES,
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
    record_base: *const crate::heap::ArrayObject,
    array: crate::Value,
    value: crate::Value,
) -> bool {
    if value.heap_index().is_some() || value.is_deleted() {
        return false;
    }
    let mut stage = Concrete::new(std::ptr::null());
    array_backing(&mut stage, record_base as u64, array.to_bits(), ()).is_some_and(|backing| {
        writable_backing(&mut stage, backing, ()).is_some()
            && append_in_room(&mut stage, backing, value.to_bits(), ()).is_some()
    })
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
    record_base: *const crate::heap::ArrayObject,
    base: crate::Value,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(std::ptr::null());
    array_length(&mut stage, record_base as u64, base.to_bits(), ()).map(crate::Value::from_bits)
}

/// `any_backing_element` on `Concrete`: the interpreter's read of element `index` of `base`.
#[inline(always)]
pub(crate) fn concrete_record_element(
    record_base: *const crate::heap::ArrayObject,
    base: crate::Value,
    index: usize,
) -> Option<crate::Value> {
    let mut stage = Concrete::new(std::ptr::null());
    any_backing_element(
        &mut stage,
        record_base as u64,
        base.to_bits(),
        index as u64,
        (),
    )
    .map(crate::Value::from_bits)
}
