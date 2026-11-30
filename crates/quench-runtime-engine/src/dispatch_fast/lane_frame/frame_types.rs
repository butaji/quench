use super::*;

/// The maker of a frame's heap values: allocates in the lane context it is given and runs no
/// guest code; `None` leaves the instruction to the general path.
pub(super) type AllocationMaker = unsafe fn(*mut (), Registers, Allocation) -> Option<Value>;

/// The definer of a frame's array literal element (`define_element_in_lane`): the VM's definition of
/// `value` at `index` into the literal array `array`; false leaves the definition to the general path.
pub(super) type ElementDefiner = unsafe fn(*mut (), u64, u32, u64) -> bool;

/// The deleter of a frame's own `delete base[key]` hit: the `true` of a deletion that runs no
/// guest code; `None` leaves the instruction to the general path.
pub(super) type PropertyDeleter = unsafe fn(*mut (), Value, Value) -> Option<Value>;

/// The reader of a frame's by-name load: the value of `atom` under a binding the record's first
/// run resolved, which runs no guest code; `None` leaves the instruction to the residual.
pub(super) type NameReader = unsafe fn(*mut (), NameRead, u32) -> Option<Value>;

/// The fast answer of a `Names` row's iteration or for-in call-out over its operands (`fast_names_step`),
/// which runs no guest code; `None` leaves the call to the row's miss.
pub(super) type NamesStep = unsafe fn(*mut (), CallOut, [Option<Value>; 2]) -> Option<Value>;

/// The values a keeping activation kept (`kept_values`).
pub(super) type KeptValues = unsafe fn(*mut ()) -> Option<(u16, *const Value)>;

/// The test of a receiver's constant fields through a cache site (`constant_fields_value`), which
/// reads one entry and a shape.
pub(super) type ConstantFieldsTest = unsafe fn(*mut (), Value, u16) -> bool;

/// How a by-name load's record reads its name once resolved (`name_resolution`).
#[derive(Clone, Copy)]
pub(crate) enum NameRead {
    /// The active realm's function for the native the name stands for (`Vm::intrinsic_natives`).
    Native,
    /// An intrinsic name's value (`Vm::intrinsic_name_value`).
    Intrinsic,
    /// The global object's own data field the record's hint names.
    Field(quench_runtime::vm::FieldCache),
    /// The active realm's global lexical binding the record's hint locates by index (`slot`), taken
    /// only while it is the name's and initialized (`Vm::global_lexical_at`). Subsumes the hand
    /// `lane_load_name_lexical`.
    Lexical(quench_runtime::vm::FieldCache),
}

/// What a by-name load's record resolved its name to: the global `undefined`, a constant no
/// binding changes, or a read of the VM's heap.
#[derive(Clone, Copy)]
pub(crate) enum NameBinding {
    Undefined,
    Read(NameRead),
}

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
    pub(super) type_of: unsafe fn(*mut (), Value) -> Option<quench_runtime::staged::value::TypeofKind>,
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
    pub(super) name: unsafe fn(*mut (), Registers, super::super::Ip, u32, Register, Option<Register>, u16) -> bool,
    /// The store of a word to the atom's `with` object.
    pub(super) store: unsafe fn(*mut (), Registers, super::super::Ip, u32, u64) -> bool,
    /// The store of a word to the window's local slot's `with` object.
    pub(super) local: unsafe fn(*mut (), Registers, super::super::Ip, u16, u64) -> bool,
    /// The closure of the function, over the window's scope.
    pub(super) closure: unsafe fn(*mut (), Registers, super::super::Ip, u32, u16) -> Option<Value>,
}

/// The lane context's capture stores, erased of its host so the frame names no `H`
/// (`store_to_capture`).
#[derive(Clone, Copy)]
pub(super) struct CaptureStores {
    pub(super) context: *mut (),
    pub(super) store: fn(*mut (), u16, u16, Value) -> bool,
}

impl CaptureStores {
    /// The stores of the running lane's `cx` (`store_to_capture`).
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self { context: cx.cast(), store: |context, depth, slot, value| store_to_capture(context.cast::<LaneContext>(), depth, slot, value) }
    }

    /// The running function's own initialized slot written directly through its dense slots
    /// (`store_own_capture`), over the register file `r`; any other store is the row's miss
    /// (`row_miss`: the lane's walking store).
    #[inline(always)]
    pub(super) fn own(r: Registers) -> Self {
        Self { context: r.0.cast(), store: |context, depth, slot, value| depth == 0
            && super::super::capture_stores(Registers(context.cast()).capture())
                // SAFETY: the running function's dense capture slots, which admit this write
                // (`CAPTURE_STORES`); no collection runs in the lane.
                .and_then(|slots| unsafe { quench_runtime::tier_surface::EnvironmentSlots::write_storage(slots, usize::from(slot), value) })
                .is_some() }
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
        Self { context: cx.cast(), decide: |context, operator, left, right|
            super::super::vm_steps::comparison_decision(unsafe { vm(context.cast::<LaneContext>()) }, operator, left, right),
            prototype: |context, constructor| unsafe { vm(context.cast::<LaneContext>()) }.instanceof_fact(constructor)
                .map(|fact| fact.link),
            records: |context| unsafe { vm(context.cast::<LaneContext>()) }.heap_reads().object_record_base().map(|base| base as u64),
            instance: instance_decision }
    }
}

/// `Decisions::instance`, recorded here as well as read (`proved_instanceof`) since the lane decides every steady `instanceof`. A named fn, not a closure, so rows in every shard inline it (earley-boyer +2.4% Ir otherwise).
#[inline(always)]
pub(super) fn instance_decision(context: *mut (), value: Value, constructor: Value) -> Option<bool> {
    let machine = unsafe { vm(context.cast::<LaneContext>()) };
    machine.record_instanceof(value, constructor).or_else(|| machine.proved_instanceof(value, constructor)).or_else(|| machine.ordinary_instanceof(value, constructor))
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
    pub(super) polymorphic: fn(*mut (), Value, u32, u16, Value) -> Option<quench_runtime::vm::FieldCache>,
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
        Self { context: cx.cast(), call: |context, callee, arguments| {
            let vm = unsafe { vm(context.cast::<LaneContext>()) };
            let Some(FunctionRecord { kind: FunctionKind::Native(native), .. }) = vm.function_record(callee) else { return None };
            super::super::number::math_inline_call(*native, arguments)
        } }
    }
}

impl FieldStores {
    /// The stores and adds of the running lane's `cx`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self { context: cx.cast(),
            own: |context, object, atom, site, value| {
                let cx = context.cast::<LaneContext>();
                let vm = unsafe { vm(cx) };
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*cx).code };
                if !vm.primary_own_field_store_hit::<true>(code, object, atom, value, site, quench_runtime::tier_surface::PropertyStoreLayout::MayWiden) {
                    return None;
                }
                Some(vm.form_hint(vm.field_cache_entry(site), object))
            },
            proved: |context, object, atom, site, value| {
                let vm = unsafe { vm(context.cast::<LaneContext>()) };
                let added = vm.proved_field_add_hit(object, atom, value, site);
                if added {
                    // Adding a property can allocate.
                    note_allocation(vm);
                }
                added
            },
            primary: |context, object, atom, site, value| {
                let cx = context.cast::<LaneContext>();
                let vm = unsafe { vm(cx) };
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*cx).code };
                let added = vm.primary_field_add_hit(code, object, atom, value, site);
                if added {
                    note_allocation(vm);
                }
                added
            },
            hinted: |context, object, atom, value, hint, narrow| {
                let vm = unsafe { vm(context.cast::<LaneContext>()) };
                if narrow { vm.hinted_narrow_field_store_hit(hint, object, atom, value) }
                else { vm.hinted_primary_field_store_hit::<true>(hint, object, atom, value) }
            },
            hinted_own: |context, object, atom, value, hint| {
                let vm = unsafe { vm(context.cast::<LaneContext>()) };
                vm.hinted_own_field_store_hit(hint, object, atom, value)
            },
            polymorphic: |context, object, atom, site, value| {
                let cx = context.cast::<LaneContext>();
                let vm = unsafe { vm(cx) };
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*cx).code };
                vm.polymorphic_own_field_store_hit(code, object, atom, value, site, quench_runtime::tier_surface::PropertyStoreLayout::MayWiden)
            },
            general: |context, object, atom, site, value| {
                let cx = context.cast::<LaneContext>();
                let vm = unsafe { vm(cx) };
                if vm.is_private_name(atom) { return false; }
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*cx).code };
                let stored = vm.cached_field_write_hit(code, object, atom, value, site);
                if stored {
                    // Adding a property can allocate.
                    note_allocation(vm);
                }
                stored
            },
            sink: |context, object, atom, site, value| {
                let cx = context.cast::<LaneContext>();
                let vm = unsafe { vm(cx) };
                // SAFETY: the context's program outlives the lane run.
                let code = unsafe { &*(*cx).code };
                vm.primary_own_field_store_hit::<false>(code, object, atom, value, site, quench_runtime::tier_surface::PropertyStoreLayout::Preserve)
            },
        }
    }
}

/// The hand-off of a call the lane frame admitted (`LaneCall::activate`): over the lane context
/// (erased), the caller's registers, the call record and where it is, the admitted entry, the plain
/// depth the room was admitted at, and the bound `this`, the callee's window filled and its plain
/// header pushed or its leaf entered: the callee's registers and first record, the context already
/// switched to them.
pub(crate) type CallActivation =
    unsafe fn(*mut (), Registers, Ip, *const LaneInstruction, *const ScriptCallTarget, usize, Value) -> Resumed;

/// The static form of a call row (`protocol_row` of `MISS`, `call_form`): its leaf form (`NOT_LEAF`
/// for a plain activation), its argument count (`ANY_ARGC` where the record's immediate holds it),
/// whether its receiver is its function's `undefined` register (`script_call_prove_miss`'s `PLAIN`), and
/// whether it returns its callee's completion (`protocol_misses::script_call::RETURNS`).
#[derive(Clone, Copy)]
pub(crate) struct CallForm {
    pub(super) leaf: LeafForm,
    pub(super) argc: u16,
    pub(super) plain: bool,
    pub(super) returns: bool,
}

/// The call record a call row runs (`protocol_row`), erased of its host so the frame names no `H`:
/// what `CallFrame`'s hooks read of the lane (`lane_frame::staged_ops`), and what `call_entry` and
/// `call_room` admitted, for the hooks past them.
pub(crate) struct LaneCall {
    /// The lane context (`*mut LaneContext`), which `activate` takes.
    pub(super) context: *mut (),
    /// The running lane's stack (`Vm::lane_stack`) and the realm's global object, which a sloppy
    /// callee binds for `undefined` and `null`.
    pub(super) stack: *const LaneStack,
    pub(super) globals: *const Value,
    /// The call record and where it is.
    pub(super) record: *const LaneInstruction,
    pub(super) ip: Ip,
    pub(super) form: CallForm,
    /// The entry `call_entry` admitted.
    pub(super) target: std::cell::Cell<*const ScriptCallTarget>,
    /// The plain depth `call_room` admitted the call at (`LaneStack::plain_room`), which the plain
    /// header's push writes past.
    pub(super) depth: usize,
    pub(super) activate: CallActivation,
    /// The base a getter's call binds (`Receiver::Base`, `getters::invoke_getter`); `undefined` for a call record.
    pub(super) base: Value,
}
