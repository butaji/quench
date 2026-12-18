//! The lane context's erased hosts: what a staged row calls back into (allocation, names, decisions and field stores).

use super::*;

/// The lane context and optional resolved name binding for a staged row.
#[derive(Clone, Copy)]
pub(super) struct LaneHost {
    pub(super) cx: *mut LaneContext,
    /// What the by-name load the frame runs resolved its name to, if it runs one.
    pub(super) name: Option<NameBinding>,
}

/// The lane's environment clone for a `CloneEnv` row (`clone_environment_of`): the lane context and the
/// register count of the environment window the record names (0 where it names none).
#[derive(Clone, Copy)]
pub(super) struct EnvironmentClones {
    pub(super) context: *mut LaneContext,
    pub(super) window: Register,
}

/// The window scope a row of a window activation whose names resolve through its scope reads and
/// writes through (`FLAG_SCOPE`, `FLAG_SCOPE_ENVIRONMENT`, `FLAG_WINDOW_CLOSURE`): the lane context,
/// record ip (`window_scope`), closure function and window register count, global-read cache site,
/// and whether closures capture the window directly rather than walking a `with` scope.
#[derive(Clone, Copy)]
pub(super) struct ScopeReads {
    pub(super) context: *mut LaneContext,
    pub(super) ip: super::super::Ip,
    /// The closure's function, and its window's register count (`environment_window_fields`).
    pub(super) function: u32,
    pub(super) window: Register,
    /// The name load's global-read cache site (`LOAD_NAME`'s `c`), which its `name` reads at.
    pub(super) site: u16,
    /// Whether `FLAG_WINDOW_CLOSURE` uses `window_closure_into` instead of `scoped_closure_into`.
    pub(super) window_closure: bool,
}

/// The lane context's capture stores (`store_to_capture`).
#[derive(Clone, Copy)]
pub(super) struct CaptureStores {
    pub(super) registers: Registers,
}

impl CaptureStores {
    /// The running function's own initialized slot written directly through its dense slots,
    /// tagged in the register file `r` at the run's first store (`admit_own_capture_stores`);
    /// an outer slot by the VM's direct store (`outer_capture_store`); any other store is the
    /// row's miss (`row_miss`: the general step).
    #[inline]
    pub(super) fn own(registers: Registers) -> Self {
        Self { registers }
    }

    #[inline]
    pub(super) fn store(self, depth: u16, slot: u16, value: Value) -> bool {
        if depth != 0 {
            return super::super::lane_reads::outer_capture_store(depth, slot, value);
        }
        super::super::capture_stores(self.registers.capture())
            .or_else(|| super::super::admit_own_capture_stores(self.registers))
            // SAFETY: the running function's dense capture slots, which admit this write
            // (`CAPTURE_STORES`); no collection runs in the lane.
            .and_then(|slots| unsafe {
                quench_runtime::tier_surface::EnvironmentRuns::write_storage(
                    slots,
                    usize::from(slot),
                    value,
                )
            })
            .is_some()
    }
}

/// The lane context's steady decisions of a pair the words leave (`Vm::relation_without_guest`), each a direct
/// call of the VM's answer in the running lane's context: none runs guest code.
#[derive(Clone, Copy)]
pub(super) struct Decisions(pub(super) *mut LaneContext);

impl Decisions {
    /// The relation `operator` of `left` and `right` the VM decides without guest code. Out of line, over
    /// values: the row's leaving path, which takes no frame.
    #[cold]
    #[inline(never)]
    pub(super) fn decide(self, operator: u32, left: Value, right: Value) -> Option<bool> {
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { vm(self.0) }.relation_without_guest(operator, left, right)
    }

    /// The equality `operator` of two strings their records' heads decide (`Vm::string_equality_by_heads`),
    /// in the row: a character or a key against another leaves no row. `None` for any other pair.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn strings(self, operator: u32, left: Value, right: Value) -> Option<bool> {
        // SAFETY: as `decide`.
        unsafe { vm(self.0) }.string_equality_by_heads(operator, left, right)
    }

    /// The encoded `prototype` link of a constructor the VM proved Stable (`Vm::instanceof_fact`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn prototype(self, constructor: Value) -> Option<u32> {
        // SAFETY: as `decide`.
        unsafe { vm(self.0) }
            .instanceof_fact(constructor)
            .map(|fact| fact.link)
    }

    /// `value instanceof constructor` by the VM's published proof of the constructor's chain
    /// (`Vm::record_instanceof`), recorded here as well as read (`proved_instanceof`) since the lane decides every
    /// steady `instanceof`, else the ordinary walk (`Vm::ordinary_instanceof`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn instance(self, value: Value, constructor: Value) -> Option<bool> {
        // SAFETY: as `decide`.
        let machine = unsafe { vm(self.0) };
        machine
            .record_instanceof(value, constructor)
            .or_else(|| machine.proved_instanceof(value, constructor))
            .or_else(|| machine.ordinary_instanceof(value, constructor))
    }
}

/// The lane context's own-field store and add hits:
/// what `StorePlan::Layout` joins to (`field_store_host`), and what `StorePlan::Add` joins to (`field_add`).
#[derive(Clone, Copy)]
pub(super) struct FieldStores {
    pub(super) context: *mut LaneContext,
    /// The program keys its tables by value (`KeyRule::TypedValue`): the row's `TYPED`, fixed at install.
    pub(super) typed: bool,
}

/// The VM's Math calls of Number arguments a Math row computes in place (`PropertyFrame::math_call`).
#[derive(Clone, Copy)]
pub(super) struct MathCalls {
    pub(super) context: *mut LaneContext,
}

impl MathCalls {
    /// The Math calls of the running lane's `cx`.
    #[inline]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self { context: cx }
    }

    #[inline]
    pub(super) fn call(self, callee: Value, arguments: &[Value]) -> Option<Value> {
        let vm = unsafe { vm(self.context) };
        let Some(FunctionKind::Native(native)) = vm.function_record(callee).map(FunctionRecord::kind)
        else {
            return None;
        };
        super::super::number::math_inline_call(native, arguments)
    }
}

impl FieldStores {
    /// The stores and adds of the running lane's `cx`, for a row of key rule `TYPED`.
    #[inline]
    pub(super) fn of<const TYPED: bool>(cx: *mut LaneContext) -> Self {
        Self { context: cx, typed: TYPED }
    }
}

/// The VM's own-field store of `value` through `site` (`FieldStores`).
#[inline]
pub(super) fn field_own_store(
    cx: *mut LaneContext,
    object: Value,
    site: u16,
    value: Value,
) -> Option<quench_runtime::vm::FieldCache> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if !vm.primary_own_field_store_hit::<true>(
        code,
        object,
        value,
        site,
        quench_runtime::tier_surface::PropertyStoreLayout::MayWiden,
    ) {
        return None;
    }
    Some(vm.form_hint(vm.field_cache_entry(site), object))
}

/// The VM's add the proved chain makes (`FieldStores`), noting its allocation.
#[inline]
pub(super) fn field_proved_store(
    cx: *mut LaneContext,
    typed: bool,
    object: Value,
    atom: Atom,
    site: u16,
    value: Value,
) -> bool {
    if typed && value.is_undefined() {
        return false;
    }
    let vm = unsafe { vm(cx) };
    let added = vm.proved_field_add_hit(object, atom, value, site);
    if added {
        // Adding a property can allocate.
        note_allocation(vm);
    }
    added
}

/// The VM's cached add (`FieldStores`), noting its allocation.
#[inline]
pub(super) fn field_primary_store(
    cx: *mut LaneContext,
    typed: bool,
    object: Value,
    atom: Atom,
    site: u16,
    value: Value,
) -> bool {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if typed && value.is_undefined() {
        return false;
    }
    let added = vm.primary_field_add_hit(code, object, atom, value, site);
    if added {
        note_allocation(vm);
    }
    added
}

/// The VM's store through the record's hint (`FieldStores`), in the row: the narrow and tracked
/// stores are a few loads and tests, which a call doubled (save, restore and the hint spilled).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn field_hinted_store(
    cx: *mut LaneContext,
    object: Value,
    value: Value,
    hint: quench_runtime::vm::FieldCache,
    narrow: bool,
) -> bool {
    let vm = unsafe { vm(cx) };
    if narrow {
        vm.hinted_narrow_field_store_hit(hint, object, value)
    } else {
        vm.hinted_primary_field_store_hit::<true>(hint, object, value)
    }
}

/// The VM's store through the record's own hint (`FieldStores`).
#[inline]
pub(super) fn field_hinted_own_store(
    cx: *mut LaneContext,
    object: Value,
    value: Value,
    hint: quench_runtime::vm::FieldCache,
) -> bool {
    let vm = unsafe { vm(cx) };
    vm.hinted_own_field_store_hit(hint, object, value)
}

/// The VM's store through the site's polymorphic entries (`FieldStores`).
#[inline]
pub(super) fn field_polymorphic_store(
    cx: *mut LaneContext,
    object: Value,
    site: u16,
    value: Value,
) -> Option<quench_runtime::vm::FieldCache> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    vm.polymorphic_own_field_store_hit(
        code,
        object,
        value,
        site,
        quench_runtime::tier_surface::PropertyStoreLayout::MayWiden,
    )
}

/// The VM's general cached write (`FieldStores`), noting its allocation; a private name's
/// store of a field the running function's brand holds (`private_store_in_lane`).
#[inline]
pub(super) fn field_general_store(
    cx: *mut LaneContext,
    object: Value,
    atom: Atom,
    site: u16,
    value: Value,
) -> bool {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if vm.is_private_name(atom) {
        return private_store_in_lane(cx, code, object, atom, value);
    }
    let stored = vm.cached_field_write_hit(code, object, atom, value, site);
    if stored {
        // Adding a property can allocate.
        note_allocation(vm);
    }
    stored
}

/// The store of the private field `atom` of `object` under the running function's brand
/// (`private_site_in_lane`), as `private_miss_value` reads it: `false`, nothing written, for an
/// object without the field or a method or accessor of the name, which the general store decides.
#[inline(never)]
fn private_store_in_lane(
    cx: *mut LaneContext,
    code: &ResidualProgram,
    object: Value,
    atom: Atom,
    value: Value,
) -> bool {
    let Some((environment, function, frame)) = crate::dispatch_fast::private_site_in_lane(cx)
    else {
        return false;
    };
    let vm = unsafe { vm(cx) };
    if frame {
        return vm.set_private_field_value(code, object, atom, value);
    }
    vm.memoized_private_field_store(code, environment, function, (object, atom), value)
}

/// The VM's own-field store a sinking read makes to `this` (`FieldStores`).
#[inline]
pub(super) fn field_sink_store(
    cx: *mut LaneContext,
    object: Value,
    site: u16,
    value: Value,
) -> bool {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    vm.primary_own_field_store_hit::<false>(
        code,
        object,
        value,
        site,
        quench_runtime::tier_surface::PropertyStoreLayout::Preserve,
    )
}
