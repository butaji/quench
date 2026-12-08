//! The lane context's erased hosts: what a staged row calls back into (allocation, names, decisions and field stores).

use super::*;

/// The lane context (type-erased, so the frame is one type for every host) and what it makes
/// for a staged row: an allocation, a property deletion or a by-name load's value.
#[derive(Clone, Copy)]
pub(super) struct LaneHost {
    pub(super) cx: *mut (),
    pub(super) allocate: AllocationMaker,
    pub(super) define: ElementDefiner,
    pub(super) delete: PropertyDeleter,
    pub(super) read_name: NameReader,
    /// The `typeof` kind of a heap value, as the VM names it (`typeof_kind`), for a staged `typeof` row.
    pub(super) type_of:
        unsafe fn(*mut (), Value) -> Option<quench_runtime::staged::value::TypeofKind>,
    /// The interned `typeof` result string of a name index in `TYPEOF_NAMES` (`typeof_names`).
    pub(super) typeof_name: unsafe fn(*mut (), u64) -> Option<Value>,
    /// SetFunctionName of a function to a program atom through a cache site (`Vm::set_function_name`).
    pub(super) set_name: unsafe fn(*mut (), Value, u32, u16) -> Option<()>,
    /// The values a keeping activation kept (`kept_values`): their count and the register
    /// that holds the first, past the function's registers.
    pub(super) kept_values: KeptValues,
    /// What an `await`'s source conversion asks (`staged::await_source`, `AwaitSource::of`).
    pub(super) awaits: AwaitSource,
    /// Whether a receiver already holds its constructor's run of constant fields
    /// (`Vm::constant_fields_held`).
    pub(super) constant_fields: ConstantFieldsTest,
    /// What the by-name load the frame runs resolved its name to, if it runs one.
    pub(super) name: Option<NameBinding>,
    /// The VM's `is_object_like` of a heap value, for a staged object test (`RequireIteratorResult`).
    pub(super) object_like: unsafe fn(*mut (), Value) -> bool,
}

impl LaneHost {
    /// The hosts of the lane context `cx`, which runs no by-name load.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self {
            cx: cx.cast(),
            allocate: allocation_in_lane,
            define: define_element_in_lane,
            delete: delete_value_in_lane,
            read_name: name_value_in_lane,
            type_of: type_of_in_lane,
            typeof_name: typeof_string_in_lane,
            set_name: set_function_name_in_lane,
            kept_values,
            name: None,
            object_like: object_like_in_lane,
            awaits: AwaitSource::of(),
            constant_fields: constant_fields_value,
        }
    }
}

/// The lane's environment clone for a `CloneEnv` row (`clone_environment_of`): the lane context, the
/// register count of the environment window the record names (0 where it names none), and the clone.
#[derive(Clone, Copy)]
pub(super) struct EnvironmentClones {
    pub(super) context: *mut (),
    pub(super) window: u16,
    pub(super) run: unsafe fn(*mut (), Registers, u16, u32) -> bool,
}

/// The window scope a row of a window activation whose names resolve through its scope reads and
/// writes through (`FLAG_SCOPE`, `FLAG_SCOPE_ENVIRONMENT`, `FLAG_WINDOW_CLOSURE`): the lane context and
/// the record's ip, which the scope's lookup takes (`window_scope`), the closure's function and window
/// register count, and the lane's callouts for each answer.
#[derive(Clone, Copy)]
pub(super) struct ScopeReads {
    pub(super) context: *mut (),
    pub(super) ip: super::super::Ip,
    /// The closure's function, and its window's register count (`environment_window_fields`).
    pub(super) function: u32,
    pub(super) window: u16,
    /// The name load's global-read cache site (`LOAD_NAME`'s `c`), which its `name` reads at.
    pub(super) site: u16,
    /// The by-name read of the atom into the destination and, for a call, its receiver; the load's
    /// global-read cache site (`site`).
    pub(super) name: unsafe fn(
        *mut (),
        Registers,
        super::super::Ip,
        u32,
        Register,
        Option<Register>,
        u16,
    ) -> bool,
    /// The store of a word to the atom's `with` object.
    pub(super) store: unsafe fn(*mut (), Registers, super::super::Ip, u32, u64) -> bool,
    /// The store of a word to the window's local slot's `with` object.
    pub(super) local: unsafe fn(*mut (), Registers, super::super::Ip, u16, u64) -> bool,
    /// The closure of the function, over the window's scope.
    pub(super) closure: unsafe fn(*mut (), Registers, super::super::Ip, u32, u16) -> Option<Value>,
}

/// The lane context's capture stores, erased of its host so the frame names no `H`.
#[derive(Clone, Copy)]
pub(super) struct CaptureStores {
    pub(super) context: *mut (),
    pub(super) store: fn(*mut (), u16, u16, Value) -> bool,
}

impl CaptureStores {
    /// The running function's own initialized slot written directly through its dense slots,
    /// tagged in the register file `r` at the run's first store (`admit_own_capture_stores`);
    /// an outer slot, or an own one the dense write declines (an iteration copy's slot shared with
    /// its owner), by the VM's direct store (`outer_capture_store`); any other store is the row's
    /// miss (`row_miss`: the general step).
    #[inline(always)]
    pub(super) fn own(r: Registers) -> Self {
        Self {
            context: r.0.cast(),
            store: |context, depth, slot, value| {
                if depth != 0 {
                    return super::super::lane_reads::outer_capture_store(depth, slot, value);
                }
                let registers = Registers(context.cast());
                super::super::capture_stores(registers.capture())
                    .or_else(|| super::super::admit_own_capture_stores(registers))
                    // SAFETY: the running function's dense capture slots, which admit this write
                    // (`CAPTURE_STORES`); no collection runs in the lane.
                    .and_then(|slots| unsafe {
                        quench_runtime::tier_surface::EnvironmentSlots::write_storage(
                            slots,
                            usize::from(slot),
                            value,
                        )
                    })
                    .is_some()
                    || super::super::lane_reads::outer_capture_store(depth, slot, value)
            },
        }
    }
}

/// The lane context's steady decisions of a pair the words leave, erased of its host so the frame
/// names no `H` (`comparison_decision`).
#[derive(Clone, Copy)]
pub(super) struct Decisions {
    pub(super) context: *mut (),
    pub(super) decide: fn(*mut (), u32, Value, Value) -> Option<bool>,
    /// The encoded `prototype` link of a constructor the VM proved Stable (`Vm::instanceof_fact`).
    pub(super) prototype: fn(*mut (), Value) -> Option<u32>,
    /// The base of the object record table.
    pub(super) records: fn(*mut ()) -> Option<u64>,
    /// `value instanceof constructor` by the VM's published proof of the constructor's chain (`Vm::record_instanceof`),
    /// else the ordinary walk (`Vm::ordinary_instanceof`): neither runs guest code.
    pub(super) instance: fn(*mut (), Value, Value) -> Option<bool>,
}

impl Decisions {
    /// The decisions of the running lane's `cx`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self {
            context: cx.cast(),
            decide: |context, operator, left, right| {
                super::super::vm_steps::comparison_decision(
                    unsafe { vm(context.cast::<LaneContext>()) },
                    operator,
                    left,
                    right,
                )
            },
            prototype: |context, constructor| {
                unsafe { vm(context.cast::<LaneContext>()) }
                    .instanceof_fact(constructor)
                    .map(|fact| fact.link)
            },
            records: |context| {
                unsafe { vm(context.cast::<LaneContext>()) }
                    .heap_reads()
                    .object_record_base()
                    .map(|base| base as u64)
            },
            instance: instance_decision,
        }
    }
}

/// `Decisions::instance`, recorded here as well as read (`proved_instanceof`) since the lane decides every steady `instanceof`. A named fn, not a closure, so rows in every shard inline it (earley-boyer +2.4% Ir otherwise).
#[inline(always)]
pub(super) fn instance_decision(
    context: *mut (),
    value: Value,
    constructor: Value,
) -> Option<bool> {
    let machine = unsafe { vm(context.cast::<LaneContext>()) };
    machine
        .record_instanceof(value, constructor)
        .or_else(|| machine.proved_instanceof(value, constructor))
        .or_else(|| machine.ordinary_instanceof(value, constructor))
}

/// The lane context's own-field store and add hits, erased of its host so the frame names no `H`:
/// what `StorePlan::Layout` joins to (`field_store_host`), and what `StorePlan::Add` joins to
/// (`field_add`).
#[derive(Clone, Copy)]
pub(super) struct FieldStores {
    pub(super) context: *mut (),
    /// The VM's own-field store of `value` to `atom` through `site`, which takes the form hint it
    /// leaves for the record (`primary_own_field_store_hit`); `None` where the VM declines.
    pub(super) own: fn(*mut (), Value, u32, u16, Value) -> Option<quench_runtime::vm::FieldCache>,
    /// The VM's add the proved chain makes (`proved_field_add_hit`), noting its allocation.
    pub(super) proved: fn(*mut (), Value, u32, u16, Value) -> bool,
    /// The VM's cached add (`primary_field_add_hit`), noting its allocation.
    pub(super) primary: fn(*mut (), Value, u32, u16, Value) -> bool,
    /// The VM's store through the record's hint (`hinted_primary_field_store_hit::<true>`, or the
    /// narrow store `hinted_narrow_field_store_hit` when `narrow`).
    pub(super) hinted: fn(*mut (), Value, u32, Value, quench_runtime::vm::FieldCache, bool) -> bool,
    /// The VM's store through the record's own hint (`hinted_own_field_store_hit`).
    pub(super) hinted_own: fn(*mut (), Value, u32, Value, quench_runtime::vm::FieldCache) -> bool,
    /// The VM's store through the site's polymorphic entries (`polymorphic_own_field_store_hit`),
    /// the own entry it hit, which the record's hint takes.
    pub(super) polymorphic:
        fn(*mut (), Value, u32, u16, Value) -> Option<quench_runtime::vm::FieldCache>,
    /// The VM's general cached write (`cached_field_write_hit`) of a public name, noting its
    /// allocation; a private name leaves to its own path.
    pub(super) general: fn(*mut (), Value, u32, u16, Value) -> bool,
    /// The VM's own-field store a sinking read makes to `this` (`primary_own_field_store_hit`
    /// without widening); a refusal is the general path's.
    pub(super) sink: fn(*mut (), Value, u32, u16, Value) -> bool,
}

/// The VM's Math calls of Number arguments a Math row computes in place, erased of its host
/// so the frame names no `H` (`PropertyFrame::math_call`).
#[derive(Clone, Copy)]
pub(super) struct MathCalls {
    pub(super) context: *mut (),
    /// `number::math_inline_call` of the callee's native, the callee's identity read from its
    /// function record; `None` for any other callee or argument.
    pub(super) call: fn(*mut (), Value, &[Value]) -> Option<Value>,
}

impl MathCalls {
    /// The Math calls of the running lane's `cx`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self {
            context: cx.cast(),
            call: |context, callee, arguments| {
                let vm = unsafe { vm(context.cast::<LaneContext>()) };
                let Some(FunctionRecord {
                    kind: FunctionKind::Native(native),
                    ..
                }) = vm.function_record(callee)
                else {
                    return None;
                };
                super::super::number::math_inline_call(*native, arguments)
            },
        }
    }
}

impl FieldStores {
    /// The stores and adds of the running lane's `cx`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self {
            context: cx.cast(),
            own: field_own_store,
            proved: field_proved_store,
            primary: field_primary_store,
            hinted: field_hinted_store,
            hinted_own: field_hinted_own_store,
            polymorphic: field_polymorphic_store,
            general: field_general_store,
            sink: field_sink_store,
        }
    }
}

/// The VM's own-field store of `value` to `atom` through `site` (`FieldStores::own`).
#[inline]
fn field_own_store(
    context: *mut (),
    object: Value,
    atom: u32,
    site: u16,
    value: Value,
) -> Option<quench_runtime::vm::FieldCache> {
    let cx = context.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if !vm.primary_own_field_store_hit::<true>(
        code,
        object,
        atom,
        value,
        site,
        quench_runtime::tier_surface::PropertyStoreLayout::MayWiden,
    ) {
        return None;
    }
    Some(vm.form_hint(vm.field_cache_entry(site), object))
}

/// The VM's add the proved chain makes (`FieldStores::proved`), noting its allocation.
#[inline]
fn field_proved_store(context: *mut (), object: Value, atom: u32, site: u16, value: Value) -> bool {
    let vm = unsafe { vm(context.cast::<LaneContext>()) };
    let added = vm.proved_field_add_hit(object, atom, value, site);
    if added {
        // Adding a property can allocate.
        note_allocation(vm);
    }
    added
}

/// The VM's cached add (`FieldStores::primary`), noting its allocation.
#[inline]
fn field_primary_store(
    context: *mut (),
    object: Value,
    atom: u32,
    site: u16,
    value: Value,
) -> bool {
    let cx = context.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let added = vm.primary_field_add_hit(code, object, atom, value, site);
    if added {
        note_allocation(vm);
    }
    added
}

/// The VM's store through the record's hint (`FieldStores::hinted`).
#[inline]
fn field_hinted_store(
    context: *mut (),
    object: Value,
    atom: u32,
    value: Value,
    hint: quench_runtime::vm::FieldCache,
    narrow: bool,
) -> bool {
    let vm = unsafe { vm(context.cast::<LaneContext>()) };
    if narrow {
        vm.hinted_narrow_field_store_hit(hint, object, atom, value)
    } else {
        vm.hinted_primary_field_store_hit::<true>(hint, object, atom, value)
    }
}

/// The VM's store through the record's own hint (`FieldStores::hinted_own`).
#[inline]
fn field_hinted_own_store(
    context: *mut (),
    object: Value,
    atom: u32,
    value: Value,
    hint: quench_runtime::vm::FieldCache,
) -> bool {
    let vm = unsafe { vm(context.cast::<LaneContext>()) };
    vm.hinted_own_field_store_hit(hint, object, atom, value)
}

/// The VM's store through the site's polymorphic entries (`FieldStores::polymorphic`).
#[inline]
fn field_polymorphic_store(
    context: *mut (),
    object: Value,
    atom: u32,
    site: u16,
    value: Value,
) -> Option<quench_runtime::vm::FieldCache> {
    let cx = context.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    vm.polymorphic_own_field_store_hit(
        code,
        object,
        atom,
        value,
        site,
        quench_runtime::tier_surface::PropertyStoreLayout::MayWiden,
    )
}

/// The VM's general cached write of a public name (`FieldStores::general`), noting its allocation.
#[inline]
fn field_general_store(
    context: *mut (),
    object: Value,
    atom: u32,
    site: u16,
    value: Value,
) -> bool {
    let cx = context.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    if vm.is_private_name(atom) {
        return false;
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let stored = vm.cached_field_write_hit(code, object, atom, value, site);
    if stored {
        // Adding a property can allocate.
        note_allocation(vm);
    }
    stored
}

/// The VM's own-field store a sinking read makes to `this` (`FieldStores::sink`).
#[inline]
fn field_sink_store(context: *mut (), object: Value, atom: u32, site: u16, value: Value) -> bool {
    let cx = context.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    vm.primary_own_field_store_hit::<false>(
        code,
        object,
        atom,
        value,
        site,
        quench_runtime::tier_surface::PropertyStoreLayout::Preserve,
    )
}
