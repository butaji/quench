//! Element arrays a loop region reads: the array loads its entry takes and the sampling that types them.

use super::*;
use std::ops::ControlFlow;
use std::ptr::NonNull;

/// The element views of `region`'s arrays on entry (`ElementViews`), each pushed to `entry`:
/// every one a record array, each written one a dense array whose elements a store replaces
/// in place (`Vm::try_replace_record_element`), no prototype claiming an index of it; or every
/// one a typed array a register holds whose elements the loop may address in place
/// (`Vm::typed_array_elements_in_lane`), which its code views at the loop's header. A mix, or
/// any other value, declines the entry. In particular a string has no backing header
/// for a dense row to read, even when the index would be out of bounds.
pub(crate) fn loop_arrays_in_lane(
    vm: &mut Vm,
    r: Registers,
    region: &LoopRegion,
    entry: &mut LoopEntry,
) -> Option<ElementViews> {
    let doubles = all_arrays_double(vm, r, region, &*entry);
    if !doubles && mixes_double_arrays(vm, r, region, &*entry) {
        return None;
    }
    let mut views = None;
    for array in &region.arrays {
        let value = array_read_value(r, region, &*entry, (array.register, array.field));
        let found = push_array_view(vm, value, array.written, doubles, entry)?;
        views = Some(views.map_or(Some(found), |seen: ElementViews| seen.common(found))?);
    }
    Some(views.unwrap_or_default())
}

/// The value an array of `region` is read from: a register, or the field of the entry's receiver
/// the region names (`LoopEntry::field_value`).
fn array_read_value(
    r: Registers,
    region: &LoopRegion,
    entry: &LoopEntry,
    (register, field): (quench_runtime::bytecode::Register, Option<usize>),
) -> Value {
    match field {
        None => r.get(register),
        Some(index) => entry.field_value(region, index),
    }
}

/// Whether every array of `region` is a record array with a double backing.
fn all_arrays_double(vm: &mut Vm, r: Registers, region: &LoopRegion, entry: &LoopEntry) -> bool {
    !region.arrays.is_empty()
        && region.arrays.iter().all(|array| {
            let value = array_read_value(r, region, entry, (array.register, array.field));
            vm.heap_reads().array_packed_doubles(value).is_some()
        })
}

/// Whether some array of `region` is a record array with a double backing while another is not:
/// the view is per region, and a `Dense` view reads and writes `Value`s, which a double backing's
/// words are not. Such a region declines the entry rather than widen the double one for good (a
/// `Dense` view widens its encoded arrays at entry); a region of double arrays alone takes `Double`.
fn mixes_double_arrays(vm: &mut Vm, r: Registers, region: &LoopRegion, entry: &LoopEntry) -> bool {
    region.arrays.iter().any(|array| {
        let value = array_read_value(r, region, entry, (array.register, array.field));
        vm.heap_reads().array_is_double(value)
    })
}

/// Pushes the element view of the array `value` to `entry`, as a double backing, a dense record
/// array or a typed array's elements, and says which one it is.
fn push_array_view(
    vm: &mut Vm,
    value: Value,
    written: bool,
    doubles: bool,
    entry: &mut LoopEntry,
) -> Option<ElementViews> {
    let record = vm.heap_reads().record_array(value).is_some();
    let found = if record && doubles {
        push_double_array(vm, value, written, entry)?;
        ElementViews::Double
    } else if record {
        push_dense_array(vm, value, written, entry)?;
        ElementViews::Dense
    } else if let ControlFlow::Break(pushed) = push_object_elements(vm, value, written, entry) {
        pushed?;
        ElementViews::Dense
    } else {
        // A typed array read through a field the region never stores holds its view for the run, as a
        // record array's does (`field_value` answers the entry's read).
        let (elements, length, kind) = vm.typed_array_elements_in_lane(value, written)?;
        entry.push_array(NonNull::new(elements)?, length, length)?;
        ElementViews::Typed(Some(kind))
    };
    Some(found)
}

/// Pushes the raw doubles of the record array `value`, whose backing is double
/// (`ElementViews::Double`), read in place; a `written` one must be dense, its backing owned
/// alone, and no prototype may claim an index of it, as `push_dense_array` requires.
pub(super) fn push_double_array(
    vm: &mut Vm,
    value: Value,
    written: bool,
    entry: &mut LoopEntry,
) -> Option<()> {
    if written && (vm.dense_array_length(value).is_none() || !vm.prototypes_hold_no_index(value)) {
        return None;
    }
    if written && vm.heap_reads().array_owner_count(value)? != 1 {
        return None;
    }
    let words = vm.heap_reads().array_packed_doubles(value)?;
    entry.push_slice(words)
}
/// Pushes the record array `value`'s elements; a `written` one must be dense, its backing
/// owned alone, and no prototype may claim an index of it: a store below the length or an
/// append at it then defines or replaces an own data element and nothing else
/// (`append_dense_element`, `fill_dense_hole`).
pub(super) fn push_dense_array(
    vm: &mut Vm,
    value: Value,
    written: bool,
    entry: &mut LoopEntry,
) -> Option<()> {
    if !written {
        // A region reads the values in place: a narrow backing widens first.
        vm.widen_array_elements(value);
        let elements = vm.heap_reads().array_wide_values(value)?;
        return entry.push_slice(elements);
    }
    if vm.dense_array_length(value).is_none() || !vm.prototypes_hold_no_index(value) {
        return None;
    }
    vm.record_array_wide_view(value, |view| {
        // SAFETY: the loop region stores through this base only while the view's edge is alive, which
        // the region's entry guarantees: a change that retires the proofs ends the entry first.
        let base = unsafe { view.base() };
        push_run(entry, base, view.len(), view.capacity())
    })?
}

/// Pushes the indexed store of the record object `value`, which is no array: read in place, or
/// when `written`, viewed for its stores. An ordinary object's indexed store is the same dense
/// backing; no store appends to it in the region (its capacity is its length), as appending
/// defines a key past it. `Continue` where the object has no such view; `Break` carries the push's
/// outcome once it has one.
fn push_object_elements(
    vm: &mut Vm,
    value: Value,
    written: bool,
    entry: &mut LoopEntry,
) -> ControlFlow<Option<()>> {
    if !written {
        let Some((elements, length)) = vm.object_elements_view(value) else {
            return ControlFlow::Continue(());
        };
        return ControlFlow::Break(push_run(entry, elements, length, length));
    }
    // Pushes a writable wide view of an exclusive backing to `entry`, as its raw run.
    let pushed = vm.object_elements_store_view(value, |view| {
        // SAFETY: the loop region stores through this base only while the view's edge is alive, which
        // the region's entry guarantees: a change that retires the proofs ends the entry first.
        let base = unsafe { view.base() };
        push_run(entry, base, view.len(), view.capacity())
    });
    match pushed {
        Some(pushed) => ControlFlow::Break(pushed),
        None => ControlFlow::Continue(()),
    }
}

/// Pushes the raw run of `len` values at `elements`, with `capacity`, to `entry`.
fn push_run(entry: &mut LoopEntry, elements: *mut Value, len: usize, capacity: usize) -> Option<()> {
    entry.push_array(NonNull::new(elements)?, len, capacity)
}
