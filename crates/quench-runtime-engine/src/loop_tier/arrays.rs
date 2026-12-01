//! Element arrays a loop region reads: the array loads its entry takes and the sampling that types them.

use super::*;

/// The element views of `region`'s arrays on entry (`ElementViews`), each pushed to `entry`:
/// every one a record array, each written one a dense array whose elements a store replaces
/// in place (`Vm::try_replace_record_element`), no prototype claiming an index of it; or every
/// one a typed array a register holds whose elements the loop may address in place
/// (`Vm::typed_array_elements_in_lane`), which its code views at the loop's header. A mix, or
/// any other value, declines the entry; a string the loop only reads holds an empty slot.
pub(crate) fn loop_arrays_in_lane(
    vm: &mut Vm,
    r: Registers,
    region: &LoopRegion,
    entry: &mut LoopEntry,
) -> Option<ElementViews> {
    let value_of = |(register, field): (quench_runtime::bytecode::Register, Option<usize>),
                    entry: &LoopEntry| match field {
        None => r.get(register),
        Some(index) => entry.field_value(region, index),
    };
    let doubles = !region.arrays.is_empty()
        && region.arrays.iter().all(|array| {
            vm.heap_reads()
                .record_array(value_of((array.register, array.field), &*entry))
                .is_some_and(|object| object.elements().packed_double_values().is_some())
        });
    // The view is per region: a `Dense` view reads and writes `Value`s, which a double
    // backing's words are not. A region with one double array and one that is no double
    // declines the entry rather than widen the double one for good (a `Dense` view widens
    // its encoded arrays at entry); a region of double arrays alone takes `Double`.
    if !doubles
        && region.arrays.iter().any(|array| {
            vm.heap_reads()
                .record_array(value_of((array.register, array.field), &*entry))
                .is_some_and(|object| object.elements().is_double())
        })
    {
        return None;
    }
    let mut views = None;
    for array in &region.arrays {
        let value = value_of((array.register, array.field), &*entry);
        // A string the loop only reads is no array: its element reads take the string row
        // (`Lowering::string_or_row`), and its slot holds no view, so the others keep their places.
        if !array.written && vm.heap_reads().is_string(value) {
            entry.push_array(std::ptr::null_mut::<u64>(), 0, 0)?;
            continue;
        }
        let found = push_array_view(vm, value, array.written, doubles, entry)?;
        views = Some(views.map_or(Some(found), |seen: ElementViews| seen.common(found))?);
    }
    Some(views.unwrap_or_default())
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
    let found = if vm.heap_reads().record_array(value).is_some() && doubles {
        push_double_array(vm, value, written, entry)?;
        ElementViews::Double
    } else if vm.heap_reads().record_array(value).is_some() {
        push_dense_array(vm, value, written, entry)?;
        ElementViews::Dense
    } else {
        // A typed array read through a field the region never stores holds its view for the run, as a
        // record array's does (`field_value` answers the entry's read).
        let (elements, length, kind) = vm.typed_array_elements_in_lane(value, written)?;
        entry.push_array(elements, length, length)?;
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
    let elements = vm.heap_reads().record_array(value)?.elements();
    if written && elements.owner_count() != 1 {
        return None;
    }
    let words = elements.packed_double_values()?;
    entry.push_array(words.as_ptr().cast_mut(), words.len(), words.len())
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
        let elements = vm
            .heap_reads()
            .record_array(value)?
            .elements()
            .wide_values()?;
        return entry.push_array(elements.as_ptr().cast_mut(), elements.len(), elements.len());
    }
    if vm.dense_array_length(value).is_none() || !vm.prototypes_hold_no_index(value) {
        return None;
    }
    // A Number store logs nothing.
    let elements = vm
        .record_array_store_mut_unlogged(value, Value::integer(0))?
        .elements_mut();
    if elements.owner_count() != 1 {
        return None;
    }
    let elements = quench_runtime::vm::index::mutable_array_elements(elements);
    entry.push_array(elements.as_mut_ptr(), elements.len(), elements.capacity())
}
/// How many elements of an entry array are sampled for Numbers.
pub(super) const SAMPLED_ELEMENTS: usize = 64;

/// The registers of `region`'s arrays whose first elements, sampled on entry, are all int32s or all
/// Numbers (int32 or double, no hole), with that type: an observation (a guess the code checks at
/// every read), not a proof.
pub(crate) fn number_arrays(
    vm: &Vm,
    r: Registers,
    region: &LoopRegion,
) -> Vec<(Register, quench_runtime::typed_ir::Type)> {
    region
        .arrays
        .iter()
        .filter(|array| array.field.is_none())
        .filter_map(|array| sample_array(vm, r.get(array.register)).map(|ty| (array.register, ty)))
        .collect()
}

/// The type the first elements of the array `value` all have, int32 or Number (no hole), sampled:
/// an observation (a guess the code checks at every read), not a proof.
/// The array-typed values among `values` (register order), sampled: what a lane body's loops read typed.
pub(crate) fn sampled_arrays(
    vm: &Vm,
    values: impl Iterator<Item = Value>,
) -> Vec<(
    quench_runtime::bytecode::Register,
    quench_runtime::typed_ir::Type,
)> {
    values
        .enumerate()
        .filter_map(|(register, value)| {
            sample_array(vm, value).map(|ty| (register as quench_runtime::bytecode::Register, ty))
        })
        .collect()
}

pub(crate) fn sample_array(vm: &Vm, value: Value) -> Option<quench_runtime::typed_ir::Type> {
    use quench_runtime::typed_ir::Type;
    // A float typed array's kind fixes its elements as Numbers, as a C array's element type does.
    if let Some(kind) = vm.typed_array_kind(value) {
        use quench_runtime::tier_surface::TypedArrayKind as Kind;
        return matches!(kind, Kind::Float16 | Kind::Float32 | Kind::Float64)
            .then_some(Type::NUMBER);
    }
    let elements = vm.heap_reads().record_array(value)?.elements();
    if elements.len() == 0 {
        return None;
    }
    // A double backing's form is its element kind: Numbers where it holds no hole, read off
    // its header with no element touched (decoding it whole would cost a copy per entry).
    if elements.is_double() {
        return elements.packed_double_values().map(|_| Type::NUMBER);
    }
    let sample = || {
        (0..elements.len().min(SAMPLED_ELEMENTS))
            .map(|index| elements.get(index).unwrap_or(Value::DELETED))
    };
    if sample().all(|value| value.as_int().is_some()) {
        Some(Type::INT32)
    } else {
        sample()
            .all(|value| value.as_number().is_some())
            .then_some(Type::NUMBER)
    }
}

/// The registers of the running activation that hold int32s at entry and that the loop writes,
/// each with the range its value gives the entry (`IntRange::entering`): an observation the
/// compiled code's entry contract checks, as `number_arrays`'.
pub(crate) fn int_entries(
    r: Registers,
    region: &LoopRegion,
) -> Vec<(Register, quench_runtime::typed_ir::IntRange)> {
    region
        .entry_registers()
        .filter_map(|register| {
            r.get(register).as_int().map(|value| {
                (
                    register,
                    quench_runtime::typed_ir::IntRange::entering(value),
                )
            })
        })
        .collect()
}
