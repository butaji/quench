//! The environment and global-name hosts of the lane frame: environment slots, `GlobalFrame`, and global lexical access.

use super::*;

/// The running frame's environment storage and the environment that holds it, where a staged
/// environment row may read its slots: a captured frame of a non-root function, or the run's
/// environment window, whose `arguments` alias no parameter. `store` names the slot a write targets,
/// which must be one the function keeps there and not its self binding. A selective frame's reads
/// take the slot read (`environment_slot_read`): its iteration copies share their unrenewed slots
/// with their owner, which the slot read reaches in one hop where the storage holds a marker.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn environment_of(
    cx: *mut LaneContext,
    store: Option<u16>,
) -> Option<(*mut quench_runtime::tier_surface::EnvironmentSlots, Value)> {
    let window = !unsafe { (*cx).registers }.env().is_deleted();
    let (storage, environment, function) = if window {
        unsafe { window_storage(cx) }?
    } else {
        let storage = super::super::frame_storage_in_lane(cx)?;
        let vm = unsafe { vm(cx) };
        let frame = &vm.frames[unsafe { (*cx).frame() }];
        let function = unsafe { &*(*cx).code }.function(frame.function as usize);
        (storage, frame.env, function)
    };
    let keeps_store = |slot: u16| {
        function.local_slot_uses_environment(usize::from(slot))
            && !function.is_self_binding_slot(usize::from(slot))
    };
    let answers = match store {
        Some(slot) => keeps_store(slot),
        None => window || function.selective_capture_slots.is_none(),
    };
    (answers && !aliases_arguments(function)).then_some((storage, environment))
}

/// Whether a parameter's binding may live in the function's `arguments` object
/// (`mapped_arguments_slot`): a mapped object the function binds. A sloppy function that rebinds a
/// parameter (`var l1`) but never names `arguments` has none.
#[inline(always)]
pub(super) fn aliases_arguments(function: &quench_runtime::bytecode::Function) -> bool {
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
        return unsafe { window_slot_read(cx, slot) };
    }
    let vm = unsafe { vm(cx) };
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    unsafe { frame_slot_function(cx, frame.function, slot) }?;
    if !frame.captured {
        return unpromoted_slot(&mut frame.locals, slot, false).copied();
    }
    let env = frame.env;
    let storage = super::super::frame_storage_in_lane(cx)?;
    let mut stage = Concrete::new(std::ptr::null());
    if let Some(value) =
        quench_runtime::staged::environment::environment_slot(&mut stage, storage as u64, slot, ())
    {
        return Some(Value::from_bits(value));
    }
    // A per-iteration copy shares every slot it does not renew with the slot's owner, which holds it
    // (`EnvironmentSlots::iteration_copy`): one hop, not the general path's binding search.
    vm.environment_slot_ordinary(env, usize::from(slot))
}

/// `environment_slot_read` for an activation that is an environment window: the slot of the storage the
/// window keeps.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn window_slot_read(cx: *mut LaneContext, slot: u16) -> Option<Value> {
    let (storage, _, function) = unsafe { window_storage(cx) }?;
    if !function.local_slot_uses_environment(usize::from(slot)) || aliases_arguments(function) {
        return None;
    }
    let mut stage = Concrete::new(std::ptr::null());
    quench_runtime::staged::environment::environment_slot(&mut stage, storage as u64, slot, ())
        .map(Value::from_bits)
}

/// Slot `slot` of an activation whose environment is not yet made, which keeps it in its `locals`
/// (`Vm::owner_binding`): a live binding, or for an initializing store (`define`) one in its dead zone too.
fn unpromoted_slot(locals: &mut [Value], slot: u16, define: bool) -> Option<&mut Value> {
    locals
        .get_mut(usize::from(slot))
        .filter(|binding| define || !binding.is_deleted())
}

/// The running frame's function `function` where its environment rows may answer slot `slot`
/// (`environment_slot_read`, `environment_slot_write`): not the root body, keeping the slot in its
/// environment, with no `arguments` that alias a parameter.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn frame_slot_function<'a>(
    cx: *mut LaneContext,
    function: u32,
    slot: u16,
) -> Option<&'a quench_runtime::bytecode::Function> {
    // SAFETY: the context's program outlives the lane run.
    let function = (function != quench_runtime::vm::ROOT_FUNCTION_ID)
        .then(|| unsafe { &*(*cx).code }.function(function as usize))?;
    (function.local_slot_uses_environment(usize::from(slot)) && !aliases_arguments(function))
        .then_some(function)
}

/// `EnvironmentReads::slot_write`: the store to slot `slot` of the frame's environment where its function
/// keeps that slot there, as `environment_slot_read` reads it, through the owner of a shared slot past the
/// owner's barrier; an `initialize` store defines the binding, which only an activation whose environment
/// is not yet made answers, in its locals. `false` (the general path's binding rules) at a binding in its
/// dead zone, the function's own name, or any function `environment_slot_read` declines.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(never)]
pub(super) unsafe fn environment_slot_write(
    cx: *mut (),
    slot: u16,
    value: Value,
    initialize: bool,
) -> bool {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    if vm.scope.with_entered {
        return false;
    }
    if !unsafe { (*cx).registers }.env().is_deleted() {
        return !initialize && unsafe { window_slot_write(vm, cx, slot, value) };
    }
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    let Some(function) = (unsafe { frame_slot_function(cx, frame.function, slot) }) else {
        return false;
    };
    if function.is_self_binding_slot(usize::from(slot)) {
        return false;
    }
    if !frame.captured {
        return unpromoted_slot(&mut frame.locals, slot, initialize)
            .map(|binding| *binding = value)
            .is_some();
    }
    let env = frame.env;
    !initialize && vm.store_environment_slot_ordinary(env, usize::from(slot), value)
}

/// `environment_slot_write` for an activation that is an environment window: the store into the storage the
/// window keeps, which takes no barrier while the storage is held in place and the made environment's after.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn window_slot_write(vm: &mut Vm, cx: *mut LaneContext, slot: u16, value: Value) -> bool {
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
) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots> {
    unsafe { environment_of(cx.cast(), None) }.map(|(storage, _)| storage)
}

/// `EnvironmentReads::write`: the storage `environment_of` finds for a store to `slot`, after the
/// environment's write barrier (`Heap::remember_cell`), as the general store takes it.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn environment_write_storage(
    cx: *mut (),
    slot: u16,
) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots> {
    let (storage, environment) = unsafe { environment_of(cx.cast(), Some(slot)) }?;
    unsafe { vm(cx.cast::<LaneContext>()) }.write_barrier(environment);
    Some(storage)
}

/// The by-name load's binding as the row asks for it: the global `undefined` is a constant; any
/// other is the lane's own read (`GlobalFrame::global_read`) of what its record resolved.
impl<const ACC: u8> quench_runtime::staged::GlobalFrame<Concrete> for LaneFrame<ACC> {
    #[inline(always)]
    fn global_binding(&mut self, _proof: ()) -> GlobalBinding {
        match self.capabilities().host().and_then(|host| host.name) {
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
        let host = self.capabilities().host()?;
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
        let host = self.capabilities().host()?;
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
        let GlobalStore { cx, hint, store } = self.capabilities().global_store()?;
        // SAFETY: the store was made for the lane context this frame runs in.
        unsafe { store(cx, hint, atom, Value::from_bits(value)) }.then_some(())
    }

    /// `LoadGlobalLexical`'s read in the lane context (`global_lexical_in_lane`).
    #[inline]
    fn global_lexical_declared(
        &mut self,
        _stage: &mut Concrete,
        declaration: u32,
    ) -> Option<(u64, Boxing)> {
        let host = self.capabilities().host()?;
        // SAFETY: the host's context is the running lane's.
        let value = unsafe { global_lexical_in_lane(host.cx.cast(), declaration) }?;
        Some((value.to_bits(), Boxing::Value))
    }

    /// A non-initializing `StoreGlobalLexical`'s write in the lane context (`global_lexical_assign_in_lane`).
    #[inline]
    fn global_lexical_assign(
        &mut self,
        _stage: &mut Concrete,
        declaration: u32,
        source: Register,
    ) -> Option<u64> {
        let host = self.capabilities().host()?;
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
