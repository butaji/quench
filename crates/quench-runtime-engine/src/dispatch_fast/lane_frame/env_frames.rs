//! The environment and global-name hosts of the lane frame: environment slots, `GlobalFrame`, and global lexical access.

use super::*;

/// The running frame's environment storage and the environment that holds it, where a staged
/// environment row may read its slots: a captured frame of a non-root function whose every local
/// lives in its environment and whose `arguments` alias no parameter, in a run that holds no
/// environment window. `store` names the slot a write targets, which the function's self binding
/// keeps from the row.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn environment_of(
    cx: *mut LaneContext,
    store: Option<u16>,
    window: u16,
) -> Option<(*mut quench_runtime::tier_surface::EnvironmentSlots, Value)> {
    let registers = unsafe { (*cx).registers };
    if !registers.env().is_deleted() {
        // A window's record of this row addresses a slot its environment holds, and its handler already
        // left for the general step where the function's `arguments` alias its parameters or the record
        // stores to its own name (`window_local_handler`): the window's storage answers every slot.
        if window == 0 {
            return None;
        }
        // SAFETY: the running environment activation's window starts `window` registers into its file.
        return unsafe {
            let entries = registers.0.add(usize::from(window));
            Some((
                (*entries.add(usize::from(WINDOW_SLOTS))).to_bits()
                    as *mut quench_runtime::tier_surface::EnvironmentSlots,
                *entries.add(usize::from(WINDOW_ENVIRONMENT)),
            ))
        };
    }
    let storage = super::super::frame_storage_in_lane(cx)?;
    let vm = unsafe { vm(cx) };
    let frame = &vm.frames[unsafe { (*cx).frame() }];
    let function = unsafe { &*(*cx).code }.function(frame.function as usize);
    // A selective layout's environment records are its captured slots (`rewrite_local_ownership`), at their
    // local indices in the same storage, so it reads as a whole-environment one does.
    if aliases_arguments(function)
        || store.is_some_and(|slot| function.is_self_binding_slot(usize::from(slot)))
    {
        return None;
    }
    Some((storage, frame.env))
}

/// Whether a parameter's binding may live in the function's `arguments` object
/// (`mapped_arguments_slot`): a mapped object the function binds. A sloppy function that rebinds a
/// parameter (`var l1`) but never names `arguments` has none.
#[inline(always)]
pub(crate) fn aliases_arguments(function: &quench_runtime::bytecode::Function) -> bool {
    function.arguments_slot.is_some() && function.arguments_alias_parameters()
}

/// The slot storage of the innermost activation where it is an environment window, its environment
/// (`DELETED` until a closure or frame makes one) and its function: the storage address the window
/// keeps (`WINDOW_SLOTS`) names its in-place storage before the environment is made and the
/// environment's after, so a captured slot reads the same way either side (`window_environment`).
///
/// # Safety
/// `cx` is the running lane's context, whose registers are the innermost activation's.
#[inline(always)]
unsafe fn window_storage<'a>(
    cx: *mut LaneContext,
) -> Option<(
    *mut quench_runtime::tier_surface::EnvironmentSlots,
    Value,
    &'a quench_runtime::bytecode::Function,
)> {
    let activation = unsafe { vm(cx) }.lane_stack.top_frame()?;
    activation.script().filter(|script| script.environment)?;
    let function = unsafe { &*(*cx).code }.function(activation.function() as usize);
    // SAFETY: the activation's window follows its registers (`activate_environment_in_lane`).
    let entries = unsafe { (*cx).registers.0.add(usize::from(function.registers)) };
    let (storage, environment) = unsafe {
        (
            *entries.add(usize::from(WINDOW_SLOTS)),
            *entries.add(usize::from(WINDOW_ENVIRONMENT)),
        )
    };
    let storage = storage.to_bits() as *mut quench_runtime::tier_surface::EnvironmentSlots;
    Some((storage, environment, function))
}

/// `EnvironmentReads::slot_read`: slot `slot` of the frame's environment storage where its function
/// keeps that slot there (`Function::local_slot_uses_environment`), as `Vm::load_local_binding`
/// reads it; a binding in its dead zone, or any other function `environment_of` declines, is the
/// general path's.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(never)]
pub(super) unsafe fn environment_slot_read(cx: *mut (), slot: u16) -> Option<Value> {
    let cx = cx.cast::<LaneContext>();
    if !unsafe { (*cx).registers }.env().is_deleted() {
        let (storage, _, function) = unsafe { window_storage(cx) }?;
        return staged_slot(storage, function, slot)?.map(Value::from_bits);
    }
    if let Some(read) = unsafe { uncaptured_read(cx, slot) } {
        return read;
    }
    let storage = super::super::frame_storage_in_lane(cx)?;
    let vm = unsafe { vm(cx) };
    let frame = &vm.frames[unsafe { (*cx).frame() }];
    let function = unsafe { &*(*cx).code }.function(frame.function as usize);
    if let Some(value) = staged_slot(storage, function, slot)? {
        return Some(Value::from_bits(value));
    }
    // A per-iteration copy shares every slot it does not renew with the slot's owner, which holds it
    // (`EnvironmentSlots::iteration_copy`): one hop, not the general path's binding search.
    vm.environment_slot_ordinary(frame.env, usize::from(slot))
}

/// The staged read of `function`'s local `slot` in `storage`: `None` where the slot is no
/// environment's or `arguments` aliases the parameters, else the read, absent where the
/// storage does not hold the slot densely.
fn staged_slot(
    storage: *mut quench_runtime::tier_surface::EnvironmentSlots,
    function: &quench_runtime::bytecode::Function,
    slot: u16,
) -> Option<Option<u64>> {
    if !function.local_slot_uses_environment(usize::from(slot)) || aliases_arguments(function) {
        return None;
    }
    let mut stage = Concrete::new(std::ptr::null());
    Some(quench_runtime::staged::environment::environment_slot(
        &mut stage,
        storage as u64,
        slot,
        (),
    ))
}

/// The local `slot` of the running frame where it holds the binding itself, and its function: a frame of a
/// non-root function whose environment it has not made yet (`captured`, as `Vm::slot_is_environment_owned`
/// reads it), so the slot an environment would keep is its own local, and whose `arguments` alias no
/// parameter. `None` for any other frame.
///
/// # Safety
/// `cx` is the running lane's context, running a frame (no environment window).
#[inline]
unsafe fn uncaptured_local(
    cx: *mut LaneContext,
    slot: u16,
) -> Option<(
    &'static mut Value,
    &'static quench_runtime::bytecode::Function,
)> {
    let vm = unsafe { vm(cx) };
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    if frame.captured || frame.function == quench_runtime::vm::ROOT_FUNCTION_ID {
        return None;
    }
    let function = unsafe { &*(*cx).code }.function(frame.function as usize);
    if aliases_arguments(function) {
        return None;
    }
    Some((frame.locals.get_mut(usize::from(slot))?, function))
}

/// `environment_slot_read` of an uncaptured frame's own local (`uncaptured_local`): `Some` of its value, or of
/// `None` at a binding in its dead zone (the general read raises); `None` for any other frame.
///
/// # Safety
/// As `uncaptured_local`.
unsafe fn uncaptured_read(cx: *mut LaneContext, slot: u16) -> Option<Option<Value>> {
    let (local, _) = unsafe { uncaptured_local(cx, slot) }?;
    Some(Some(*local).filter(|value| !value.is_deleted()))
}

/// `environment_slot_write` of an uncaptured frame's own local (`uncaptured_local`): `Some` of whether it
/// stored, which a binding in its dead zone (unless the store `define`s it) or the function's own name leaves
/// to the general store; `None` for any other frame.
///
/// # Safety
/// As `uncaptured_local`.
unsafe fn uncaptured_store(
    cx: *mut LaneContext,
    slot: u16,
    value: Value,
    define: bool,
) -> Option<bool> {
    let (local, function) = unsafe { uncaptured_local(cx, slot) }?;
    if (local.is_deleted() && !define) || function.is_self_binding_slot(usize::from(slot)) {
        return Some(false);
    }
    *local = value;
    Some(true)
}

/// `EnvironmentReads::slot_write`: the store to slot `slot` of the frame's environment where its function
/// keeps that slot there, as `environment_slot_read` reads it, through the owner of a shared slot past the
/// owner's barrier; `false` (the general path's binding rules) at a binding in its dead zone, the function's
/// own name, or any function `environment_slot_read` declines. A store that `define`s (a declaration's
/// first value, `InitializeTdz`'s hole) writes over the dead zone too.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(never)]
pub(super) unsafe fn environment_slot_write(
    cx: *mut (),
    slot: u16,
    value: Value,
    define: bool,
) -> bool {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    if vm.scope.with_entered {
        return false;
    }
    if !unsafe { (*cx).registers }.env().is_deleted() {
        return unsafe { window_slot_write(vm, cx, slot, value, define) };
    }
    if let Some(stored) = unsafe { uncaptured_store(cx, slot, value, define) } {
        return stored;
    }
    unsafe { owned_slot_write(vm, cx, slot, value, define) }
}

/// `environment_slot_write` for a frame's own made environment: the store where its function keeps the
/// slot there; `false` for an activation that does not own its environment or a slot it declines.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn owned_slot_write(
    vm: &mut Vm,
    cx: *mut LaneContext,
    slot: u16,
    value: Value,
    define: bool,
) -> bool {
    let frame = &vm.frames[unsafe { (*cx).frame() }];
    // Only an activation that owns its environment keeps its slots there: an uncaptured frame's
    // `env` is its closure's, whose slot of the same index is another function's binding.
    if !frame.captured || frame.function == quench_runtime::vm::ROOT_FUNCTION_ID {
        return false;
    }
    let function = unsafe { &*(*cx).code }.function(frame.function as usize);
    if !function.local_slot_uses_environment(usize::from(slot))
        || aliases_arguments(function)
        || function.is_self_binding_slot(usize::from(slot))
    {
        return false;
    }
    let env = frame.env;
    if define {
        return vm.define_environment_slot_ordinary(env, usize::from(slot), value);
    }
    vm.store_environment_slot_ordinary(env, usize::from(slot), value)
}

/// `InitializeTdz` of `slot` where the running activation's environment keeps it: the hole defined there
/// (`environment_slot_write`); `false`, nothing written, where the lane does not reach the slot.
///
/// # Safety
/// `cx` is the running lane's context.
pub(crate) unsafe fn open_environment_slot(cx: *mut LaneContext, slot: u16) -> bool {
    unsafe { environment_slot_write(cx.cast(), slot, Value::DELETED, true) }
}

/// `environment_slot_write` for an activation that is an environment window: the store into the storage the
/// window keeps, which takes no barrier while the storage is held in place and the made environment's after.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn window_slot_write(
    vm: &mut Vm,
    cx: *mut LaneContext,
    slot: u16,
    value: Value,
    define: bool,
) -> bool {
    let Some((storage, environment, function)) = (unsafe { window_storage(cx) }) else {
        return false;
    };
    if !function.local_slot_uses_environment(usize::from(slot))
        || aliases_arguments(function)
        || function.is_self_binding_slot(usize::from(slot))
    {
        return false;
    }
    if !environment.is_deleted() {
        vm.write_barrier(environment);
    }
    if define {
        return unsafe {
            quench_runtime::staged::environment::concrete_environment_slot_define(
                storage, slot, value,
            )
        };
    }
    unsafe {
        quench_runtime::staged::environment::concrete_environment_slot_store(storage, slot, value)
    }
}

/// `EnvironmentReads::read`: the storage `environment_of` finds for a read.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn environment_read(
    cx: *mut (),
    window: u16,
) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots> {
    unsafe { environment_of(cx.cast(), None, window) }.map(|(storage, _)| storage)
}

/// `EnvironmentReads::write`: the storage `environment_of` finds for a store to `slot`, after the
/// environment's write barrier (`Heap::remember_cell`), as the general store takes it.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn environment_write_storage(
    cx: *mut (),
    slot: u16,
    window: u16,
) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots> {
    let (storage, environment) = unsafe { environment_of(cx.cast(), Some(slot), window) }?;
    // Storage a window holds in place takes no barrier; a made environment's does.
    if !environment.is_deleted() {
        unsafe { vm(cx.cast::<LaneContext>()) }.write_barrier(environment);
    }
    Some(storage)
}

/// The by-name load's binding as the row asks for it: the global `undefined` is a constant; any
/// other is the lane's own read (`GlobalFrame::global_read`) of what its record resolved.
impl<const ACC: u8> quench_runtime::staged::GlobalFrame<Concrete> for LaneFrame<ACC> {
    #[inline(always)]
    fn global_binding(&mut self, _proof: ()) -> GlobalBinding {
        match self.host.and_then(|host| host.name) {
            Some(NameBinding::Undefined) => GlobalBinding::Constant(Value::UNDEFINED),
            _ => GlobalBinding::Dynamic,
        }
    }

    #[inline(always)]
    fn global_constant(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        value: Value,
    ) -> Option<()> {
        self.registers.set(destination, value);
        Some(())
    }

    #[inline(always)]
    fn global_read(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        atom: u32,
        _site: u16,
        _ty: Type,
        _proof: (),
    ) -> Option<()> {
        let host = self.host?;
        let Some(NameBinding::Read(read)) = host.name else {
            return None;
        };
        // SAFETY: the reader was made for the lane context this frame runs in.
        let value = unsafe { (host.read_name)(host.cx, read, atom) }?;
        self.registers.set(destination, value);
        Some(())
    }

    /// `LoadNameTypeof`'s read of the name: the binding's value, where the binding answers it. An
    /// absent name answers nothing, which the row's miss settles (`typeof` reads it as `undefined`).
    #[inline(always)]
    fn global_typeof(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        atom: u32,
        _site: u16,
    ) -> Option<()> {
        let host = self.host?;
        let value = match host.name? {
            NameBinding::Undefined => Value::UNDEFINED,
            // SAFETY: the reader was made for the lane context this frame runs in.
            NameBinding::Read(read) => unsafe { (host.read_name)(host.cx, read, atom) }?,
        };
        self.registers.set(destination, value);
        Some(())
    }
    #[inline(always)]
    fn global_write(
        &mut self,
        _stage: &mut Concrete,
        _source: Register,
        atom: u32,
        _site: u16,
        value: u64,
        _initialize: bool,
    ) -> Option<()> {
        let GlobalStore { cx, hint, store } = self.global_store?;
        // SAFETY: the store was made for the lane context this frame runs in.
        unsafe { store(cx, hint, atom, Value::from_bits(value)) }.then_some(())
    }

    /// `LoadGlobalLexical`'s read in the lane context (`global_lexical_in_lane`).
    #[inline(always)]
    fn global_lexical_declared(
        &mut self,
        _stage: &mut Concrete,
        declaration: u32,
    ) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: the host's context is the running lane's.
        let value = unsafe { global_lexical_in_lane(host.cx.cast(), declaration) }?;
        Some((value.to_bits(), Boxing::Value))
    }

    /// A non-initializing `StoreGlobalLexical`'s write in the lane context (`global_lexical_assign_in_lane`).
    #[inline(always)]
    fn global_lexical_assign(
        &mut self,
        _stage: &mut Concrete,
        declaration: u32,
        source: Register,
    ) -> Option<u64> {
        let host = self.host?;
        let value = self.read_value(source);
        // SAFETY: the host's context is the running lane's.
        unsafe { global_lexical_assign_in_lane(host.cx.cast(), declaration, value) }
            .then_some(value.to_bits())
    }
}

/// Whether the lane's running activation resolves its names statically to the global scope
/// (`Vm::names_resolve_globally`): the running function of the run's program, which every inline call stays within.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn names_resolve_globally_in_lane(cx: *mut LaneContext) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    unsafe { vm(cx) }.names_resolve_globally(
        code,
        program,
        super::super::running_function_in_lane(cx),
    )
}

/// The initialized binding of global lexical `declaration` (`Vm::global_lexical_declared`, the interpreter's
/// own fast read), under the running activation's resolution; `None` leaves the read to the row's miss.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn global_lexical_in_lane(
    cx: *mut LaneContext,
    declaration: u32,
) -> Option<Value> {
    let statics = unsafe { names_resolve_globally_in_lane(cx) };
    // SAFETY: as `names_resolve_globally_in_lane`.
    let code = unsafe { &*(*cx).code };
    unsafe { vm(cx) }.global_lexical_declared(code, declaration, statics)
}

/// The write of `value` to the initialized, mutable binding of global lexical `declaration`
/// (`Vm::global_lexical_assign_declared`); `false` leaves the store to the row's miss.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn global_lexical_assign_in_lane(
    cx: *mut LaneContext,
    declaration: u32,
    value: Value,
) -> bool {
    let statics = unsafe { names_resolve_globally_in_lane(cx) };
    // SAFETY: as `names_resolve_globally_in_lane`.
    let code = unsafe { &*(*cx).code };
    unsafe { vm(cx) }.global_lexical_assign_declared(code, declaration, statics, value)
}

/// The store of `value` to the global object's own writable data field `atom` that `hint` names
/// (`GlobalFrame::global_write`): it runs no guest code, and `false` where the hint misses.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn global_name_store(
    cx: *mut (),
    hint: quench_runtime::vm::FieldCache,
    atom: u32,
    value: Value,
) -> bool {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    vm.hinted_own_field_store_hit(hint, vm.realm.globals, atom, value)
}
