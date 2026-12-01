//! The lane body's callouts: the out-of-line helpers generated code calls for an instruction it does not run natively, each the rule the lane's handlers run. Every helper here is named in the lane helper table (`lane_helpers`).

use super::*;

/// A lane body's callout. Every unsupported instruction and failed guard leaves native
/// code here, with nothing of that instruction done; the lane executes it next.
pub(super) unsafe extern "C" fn method_exit_in_lane(
    _context: u64,
    pc: u64,
    result: u64,
    _unused: u64,
) -> i64 {
    // SAFETY: the body passes the entry's result word, which `run_lane_method` owns.
    unsafe { (result as *mut u64).write(pc) };
    i64::from(NATIVE_JS_STOPPED)
}

/// A lane body's field read where its own-slot path does not apply: the VM's cache probe
/// (`Vm::cached_field_hit`), which reads prototype holders too; `DELETED` on any miss, which
/// leaves native code for the lane's full read.
pub(super) unsafe extern "C" fn field_get_in_lane(
    vm: u64,
    residual: u64,
    receiver: Value,
    read: u64,
) -> u64 {
    #[cfg(test)]
    FIELD_HELPER_CALLS.with(|counts| {
        let mut values = counts.get();
        values[0] += 1;
        counts.set(values);
    });
    // SAFETY: the payload holds the running VM and residual, live and unborrowed while the
    // body runs; the probe reads caches and never allocates.
    unsafe { cached_field_read(vm, residual, receiver, read) }
}

/// The VM's cached read of the field `read` names (its atom above its cache site): an array's
/// `length`, a proved inherited entry, else the site's caches; `Value::DELETED` for a miss.
///
/// # Safety
/// `vm` and `residual` are the running VM and residual, live and unborrowed for the call.
pub(super) unsafe fn cached_field_read(vm: u64, residual: u64, receiver: Value, read: u64) -> u64 {
    let (atom, site) = ((read >> u16::BITS) as Atom, read as u16);
    // SAFETY: as the caller promises; the probe reads caches and never allocates.
    let (vm, residual) = unsafe {
        (
            &mut *(vm as *mut Vm),
            &*(residual as *const ResidualProgram),
        )
    };
    // An array's `length`, an own data property no shape holds, answers first: a loop's
    // condition reads it every iteration (`Vm::array_length_field`).
    if let Some(length) = vm.array_length_field(receiver, atom) {
        return length.to_bits();
    }
    // A string primitive reads as the lane's does: its `length`, else `String.prototype`.
    if let Some(value) = vm.cached_string_field_hit(residual, receiver, atom, site) {
        return value.to_bits();
    }
    // A typed array's geometry, which no field cache records, as the lane's (`LaneFrame::cached_read`).
    if vm
        .atom_class(atom)
        .contains(quench_runtime::vm::object::AtomClass::VIRTUAL_FIELD)
        && let Some(value) = vm.typed_array_geometry_read(receiver, atom)
    {
        return value.to_bits();
    }
    // A read native code has no descriptor for is mostly an inherited method's: its proved
    // entry answers without a walk (`Vm::proved_inherited_field_hit`), before the other tiers.
    if let Some(value) = vm.proved_inherited_field_hit(residual, receiver, site) {
        return value.to_bits();
    }
    // A miss reads a data property as the lane's does (`Vm::field_miss_data_value`).
    match vm.compiled_field_hit(residual, receiver, site) {
        quench_runtime::vm::object::FieldCacheProbe::Hit(value) => value.to_bits(),
        quench_runtime::vm::object::FieldCacheProbe::OrdinaryMiss => vm
            .field_miss_data_value(receiver, atom, vm.field_cache_index(site))
            .unwrap_or(Value::DELETED)
            .to_bits(),
        _ => Value::DELETED.to_bits(),
    }
}

/// ToBoolean of `bits`, a value whose cell decides it (`Vm::truthy`): a read, which neither
/// allocates nor runs guest code.
pub(super) unsafe extern "C" fn truthy_in_lane(vm: u64, _residual: u64, bits: Value) -> u64 {
    // SAFETY: the payload holds the running VM, live and unborrowed while the body runs.
    u64::from(unsafe { &*(vm as *const Vm) }.heap_cell_truthy(bits))
}

/// Admit a bound slot's write domain before any guest effect or raw store.
pub(super) unsafe extern "C" fn field_write_admission_in_lane(
    vm: u64,
    _residual: u64,
    shape: u64,
    slot: u64,
    domain: u64,
) -> u64 {
    #[cfg(test)]
    FIELD_WRITE_ADMISSIONS.with(|count| count.set(count.get() + 1));
    let raw_double = domain & RAW_DOUBLE_WRITES != 0;
    let Some(domain) =
        quench_runtime::typed_ir::SlotType::ALL.get((domain & !RAW_DOUBLE_WRITES) as usize)
    else {
        return 0;
    };
    // SAFETY: the shared native entry owns the VM; admission neither allocates nor reenters.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    u64::from(vm.admit_slot_writes_as(shape as u32, slot as usize, domain.ty(), raw_double))
}

/// The bit of a write admission's domain word (`field_write_admission_in_lane`) that says the
/// writer stores a slot of raw doubles as raw doubles (`StoreArm::raw_double`).
pub(crate) const RAW_DOUBLE_WRITES: u64 = 1 << 16;

/// A logged own-field store that preserves every native storage projection.
/// Migration or observed type widening declines before writing, leaving the full
/// store to the lane at its original PC after retiring dependent native entries.
pub(super) unsafe extern "C" fn field_set_in_lane(
    vm: u64,
    residual: u64,
    receiver: Value,
    atom: u64,
    site: u64,
    value: Value,
) -> u64 {
    #[cfg(test)]
    FIELD_HELPER_CALLS.with(|counts| {
        let mut values = counts.get();
        values[1] += 1;
        counts.set(values);
    });
    // SAFETY: as `field_get_in_lane`; a hit stores into an existing slot and allocates nothing.
    let (vm, residual) = unsafe {
        (
            &mut *(vm as *mut Vm),
            &*(residual as *const ResidualProgram),
        )
    };
    #[cfg(feature = "profile-native-ops")]
    let storage = {
        use quench_runtime::vm::native_op_profile::StoreStorage;
        match receiver.direct_object_index() {
            None => StoreStorage::NonRecord,
            Some(id) => {
                let object = vm.heap_reads().object_record_by_id(id);
                if object.plain_storage_start().is_some() {
                    StoreStorage::Arena
                } else if object.properties().has_inline_property_storage() {
                    StoreStorage::Inline
                } else {
                    StoreStorage::OtherRecord
                }
            }
        }
    };
    // A receiver of another shape the site met stores through its polymorphic entries, as
    // long as the store keeps the record's layout, which the caller's proofs rely on.
    let (receiver, value, layout) = (
        receiver,
        value,
        quench_runtime::tier_surface::PropertyStoreLayout::PreserveNative,
    );
    // Only the primary entry's hit proves its slot's representation (`general_store`).
    let primary = vm.primary_own_field_store_hit::<true>(
        residual,
        receiver,
        atom as Atom,
        value,
        site as u16,
        layout,
    );
    if primary {
        general_store::record_store_class(vm, site as u16, value);
    }
    let hit = primary
        || vm
            .polymorphic_own_field_store_hit(
                residual,
                receiver,
                atom as Atom,
                value,
                site as u16,
                layout,
            )
            .is_some();
    #[cfg(feature = "profile-native-ops")]
    quench_runtime::vm::native_op_profile::record_store(storage, hit);
    u64::from(hit)
}

/// Available guest activations, stable until guest reentry. Closed native regions
/// bind this at entry; regions with calls read it at each binding edge.
pub(super) unsafe extern "C" fn call_budget_in_lane(_vm: u64, _residual: u64) -> u64 {
    #[cfg(test)]
    CALL_BUDGET_READS.with(|count| count.set(count.get() + 1));
    quench_runtime::stack::GuestCallGuard::remaining() as u64
}

/// The word naming the record a lane body's `throw` raised at: its function above the record.
pub(crate) fn raise_site(function: u32, record: u32) -> u64 {
    u64::from(function) << u32::BITS | u64::from(record)
}

/// The function and record `raise_site` names.
pub(crate) fn raise_site_parts(site: u64) -> (u32, u32) {
    ((site >> u32::BITS) as u32, site as u32)
}

/// A lane body's `throw` of `value` that no handler of its function takes: the exception in
/// `Vm::lane_raised`, with where it was thrown, for native callers and then the lane to find.
/// The interpreter's `Throw` makes the same error; its source location is captured only if it
/// escapes native code (`dispatch_fast::raised_exit_in_lane`).
pub(super) unsafe extern "C" fn compiled_raise(
    vm: u64,
    _residual: u64,
    value: Value,
    site: u64,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; the message of a value reads no guest code.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    let message = vm.detail_string(value);
    vm.lane_completion.raise(JsError::thrown(value, message));
    vm.lane_raise_site = site;
    0
}

/// The exception a callee's body raised (`compiled_raise`), taken from `Vm::lane_raised` for the
/// handler of the caller that catches it.
pub(super) unsafe extern "C" fn take_raised_in_lane(vm: u64, _residual: u64) -> u64 {
    // SAFETY: as `field_get_in_lane`.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    let error = vm
        .lane_completion
        .take_raised()
        .expect("a raised call left its exception");
    error
        .thrown_value()
        .expect("a body raises a thrown value")
        .to_bits()
}

/// A lane body's global name read (`Vm::global_read_in_lane`): its value, or `Value::DELETED` for one the lane's own read would not take.
pub(super) unsafe extern "C" fn global_get_in_lane(
    vm: u64,
    residual: u64,
    atom: u64,
    site: u64,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; the read runs no guest code and allocates nothing.
    let (vm, residual) = unsafe {
        (
            &mut *(vm as *mut Vm),
            &*(residual as *const ResidualProgram),
        )
    };
    vm.global_read_in_lane(residual, atom as Atom, site as u16)
        .unwrap_or(Value::DELETED)
        .to_bits()
}

/// A lane body's strict equality of two distinct heap values of one content-compared family
/// (`Vm::heap_values_strictly_equal`): 1 for equal strings or BigInts, else 0.
pub(super) unsafe extern "C" fn strict_equal_cells_in_lane(
    vm: u64,
    _residual: u64,
    left: Value,
    right: Value,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; the comparison reads the heap and allocates nothing.
    let vm = unsafe { &*(vm as *const Vm) };
    u64::from(vm.heap_values_strictly_equal(left, right))
}

/// A lane body's `value instanceof constructor`, decided as the interpreter's own record
/// decides it (`lane_instanceof_value`): the constructor's proof (`Vm::record_instanceof`),
/// else the ordinary walk (`Vm::ordinary_instanceof`), which calls nothing. 1 or 0, or
/// `Value::DELETED` where only the full algorithm decides, which leaves the body at the test.
pub(super) unsafe extern "C" fn instance_of_in_lane(
    vm: u64,
    _residual: u64,
    value: Value,
    constructor: Value,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; both reads walk the heap, call nothing and allocate nothing
    // (the walk only fills the constructor-layout memo).
    let vm = unsafe { &mut *(vm as *mut Vm) };
    vm.record_instanceof(value, constructor)
        .or_else(|| vm.ordinary_instanceof(value, constructor))
        .map_or_else(|| Value::DELETED.to_bits(), u64::from)
}

/// A lane body's fused `typeof` test of a heap value (`Vm::typeof_test_value`): 1 where its
/// name is the one at `index` of `bytecode::TYPEOF_NAMES`, else 0.
/// The tagged Number of the double `bits` (`Value::number`): a leave's boxing of an unboxed
/// register, called from its cold block instead of the inline encoding's two blocks and
/// fifteen instructions per register.
pub(super) unsafe extern "C" fn box_number_in_lane(_vm: u64, _residual: u64, bits: u64) -> u64 {
    Value::number(f64::from_bits(bits)).to_bits()
}

pub(super) unsafe extern "C" fn typeof_is_in_lane(
    vm: u64,
    _residual: u64,
    value: Value,
    index: u64,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; the test reads the value's cell and allocates nothing.
    let vm = unsafe { &*(vm as *const Vm) };
    u64::from(vm.typeof_test_value(value, index as usize, false) == Value::TRUE)
}

/// The index in `bytecode::TYPEOF_NAMES` of `typeof value` (`Vm::typeof_index_value`): a heap value's by its
/// cell. Reads the cell and allocates nothing.
pub(super) unsafe extern "C" fn typeof_index_in_lane(vm: u64, _residual: u64, value: Value) -> u64 {
    // SAFETY: as `typeof_is_in_lane`.
    let vm = unsafe { &*(vm as *const Vm) };
    vm.typeof_index_value(value)
        .as_int()
        .map_or(0, |index| index as u64)
}

/// A lane body's store of `value` to the field the packed `write` names (its atom above its
/// cache site) of `receiver`, as the lane's own store at an adding site: into a slot the
/// object has (`Vm::primary_own_field_store_hit`, or a polymorphic site's
/// `Vm::polymorphic_own_field_store_hit`), else the cached add of the property
/// (`Vm::primary_field_add_hit`), which may change the object's shape and move the
/// property arena, whose base and length the dispatch reads again. Zero where neither hits,
/// or a collection is due, which the body leaves for.
pub(super) unsafe extern "C" fn field_add_in_lane(
    vm: u64,
    residual: u64,
    payload: u64,
    receiver: Value,
    write: u64,
    value: Value,
) -> u64 {
    // SAFETY: as `compiled_new_object`; the residual is the running one.
    let (vm, residual, dispatch) = unsafe {
        (
            &mut *(vm as *mut Vm),
            &*(residual as *const ResidualProgram),
            &mut *(payload as *mut JsStepDispatch),
        )
    };
    let (atom, site) = ((write >> u16::BITS) as Atom, write as u16);
    if vm.primary_own_field_store_hit::<true>(
        residual,
        receiver,
        atom,
        value,
        site,
        quench_runtime::tier_surface::PropertyStoreLayout::Preserve,
    ) {
        return 1;
    }
    if vm.collection_due() {
        return 0;
    }
    // A site past one shape stores through its megamorphic own entries, which may widen the
    // object's storage; the body retires its proofs after this store either way.
    if vm
        .polymorphic_own_field_store_hit(
            residual,
            receiver,
            atom,
            value,
            site,
            quench_runtime::tier_surface::PropertyStoreLayout::MayWiden,
        )
        .is_none()
        && !vm.primary_field_add_hit(residual, receiver, atom, value, site)
    {
        return 0;
    }
    crate::dispatch_fast::note_allocation(vm);
    dispatch.refresh_object_bases(vm);
    1
}

/// The slow arm of a loop's hoisted typed array view proof (`Vm::publish_typed_view`): publishes
/// the typed array's elements in its record, which the proof then reads; zero where the loop
/// cannot address them in place, which leaves at the loop's header. The count is below 2^31
/// (`staged::typed_elements::TypedView`): a longer array leaves too.
pub(super) unsafe extern "C" fn typed_array_view_in_lane(
    vm: u64,
    _residual: u64,
    object: Value,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; the publication reads cells and allocates nothing.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    u64::from(vm.publish_typed_view(object))
}

/// A lane body's element store: the lane's own in-place replacement of a record array's
/// element (`Vm::try_replace_record_element`) or fill of a hole it may take
/// (`Vm::try_add_record_element`), whose miss changes nothing and leaves the body at the store.
pub(super) unsafe extern "C" fn index_set_in_lane(
    vm: u64,
    _residual: u64,
    object: Value,
    key: Value,
    value: Value,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; a replacement allocates nothing.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    // Collection debt leaves before the store, as the verified lowering's Grow exit does:
    // the lane performs the store and the VM collects at its rooted safepoint.
    if vm.collection_due() {
        return 0;
    }
    u64::from(
        vm.try_replace_record_element(object, key, value)
            || vm.try_add_record_element(object, key, value),
    )
}

/// Retires the running lane's array storage proofs (`retire_array_storage_proofs`), which a
/// native `pop` calls once it has shortened an array, as a heap change does.
/// The return of an emitted call whose native header a nested entry to emitted code spilled
/// (`LaneStack::spill_plain`): the header is the innermost record now, and pops as one.
pub(super) unsafe extern "C" fn pop_observed_header_in_lane(vm: u64, _residual: u64) -> u64 {
    // SAFETY: as `field_get_in_lane`.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    // The run pops the native frame its own direct call pushed, back to the depth it was bound
    // at: the bound its pushes check (an absolute cap, `stack_entry_in_lane`) still holds, so
    // the pop keeps it rather than refusing every later direct call of the run to the helper row.
    let bound = vm.lane_stack.plain_depth_limit.get();
    vm.lane_stack.pop_observed_header();
    vm.lane_stack.plain_depth_limit.set(bound);
    0
}

pub(super) unsafe extern "C" fn retire_array_proofs_in_lane(_vm: u64, _residual: u64) -> u64 {
    quench_runtime::tier_surface::retire_array_storage_proofs();
    0
}

/// A lane loop's room for appending to the dense array `object` (`Vm::reserve_native_array_append`):
/// the room its backing holds, or zero, which leaves the append to `index_set_in_lane`.
pub(super) unsafe extern "C" fn array_append_room_in_lane(
    vm: u64,
    _residual: u64,
    object: Value,
) -> u64 {
    // SAFETY: as `field_get_in_lane`; a growth moves only this array's backing.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    vm.reserve_native_array_append(object)
        .map_or(0, |room| room as u64)
}

/// 1 where no prototype of the array `object` holds an index (`Vm::prototypes_hold_no_index`), else 0.
pub(super) unsafe extern "C" fn prototypes_hold_no_index_in_lane(
    vm: u64,
    _residual: u64,
    object: Value,
) -> u64 {
    // SAFETY: as `array_append_room_in_lane`; the check reads the heap and writes nothing.
    let vm = unsafe { &*(vm as *const Vm) };
    u64::from(vm.prototypes_hold_no_index(object))
}
/// Admit a depth-zero closure capture without walking, allocating or invoking
/// guest code. Owned slots and plain root projections use the lane's shared reads;
/// accessors, uninitialized bindings and other projections decline at the read.
pub(super) unsafe extern "C" fn function_capture_read_in_lane(
    vm: u64,
    callee: Value,
    slot: u64,
) -> u64 {
    // SAFETY: the lane owns this VM while generated code runs; no collection or
    // reentry occurs while it holds the closure's environment slots.
    let vm = unsafe { &*(vm as *const Vm) };
    let read = || {
        let env = vm.function_record(callee)?.env;
        let slot = u16::try_from(slot).ok()?;
        let (slots, root) = vm.environment_capture_slots(env, false, 0)?;
        vm.owned_capture(slots, root, slot)
            .or_else(|| vm.plain_projected_root_binding(env, slot))
    };
    read().unwrap_or(Value::DELETED).to_bits()
}
