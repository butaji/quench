//! dispatch_fast: window environments.
#![allow(unused_imports)]
use super::*;

/// The environment of the environment window whose entries start at `entries`
/// (`WINDOW_ENVIRONMENT`): the one already made, or a new environment of `function` of
/// `program` under `parent` that takes over the slots the window held in place, its
/// captured ones from the locals, which then hold `DELETED` for them as a frame's do. The
/// window reaches the new storage from then on. The environment binds the activation's
/// `this`, where its closures' arrows find it (`Vm::captured_lexical_this`), as a frame's
/// promotion carries its bindings; an arrow's own `this` is that same lexical value. The
/// environment of a window over a record also takes over the activation's dynamic `bindings`
/// (`FrameRecord::dynamic_bindings`, `Activation::take_record_bindings`), as a frame's
/// promotion takes its own (`Vm::promote_frame_environment`); any other passes none.
///
/// # Safety
/// `entries` starts the entries of a live environment window (`activate_environment_in_lane`).
pub(super) unsafe fn window_environment(
    vm: &mut Vm,
    code: &ResidualProgram,
    entries: *mut Value,
    function: u32,
    parent: Value,
    program: ProgramId,
    this: Value,
    bindings: Option<Vec<(quench_runtime::bytecode::Atom, Value)>>,
) -> Value {
    // SAFETY: as the caller guarantees.
    unsafe {
        let made = *entries.add(usize::from(WINDOW_ENVIRONMENT));
        if !made.is_deleted() {
            return made;
        }
        let slots = window_slots_taken(entries);
        let bindings = window_bindings(vm, code, function, this, bindings);
        let scope = window_scope_ref(program, bindings);
        let (environment, storage) = vm.allocate_environment(parent, function, slots, scope);
        link_parent_storage(vm, parent, storage);
        write_window_environment(entries, environment, storage);
        environment
    }
}

/// The bindings the environment of a window takes: a non-arrow binds its `this` where its closures'
/// arrows find it (`Vm::captured_lexical_this`), as a frame does when a closure or the body itself
/// can observe its implicit bindings (`Function::activation_bindings_observable`); any other scope
/// names only its program, which needs no allocation.
fn window_bindings(
    vm: &Vm,
    code: &ResidualProgram,
    function: u32,
    this: Value,
    bindings: Option<Vec<(quench_runtime::bytecode::Atom, Value)>>,
) -> Vec<(quench_runtime::bytecode::Atom, Value)> {
    let mut bindings = bindings.unwrap_or_default();
    let body = code.function(function as usize);
    if !body.is_arrow && body.activation_bindings_observable(code) && body.maker_bindings_read(code)
    {
        bindings.insert(0, (vm.atom.runtime.lexical_this, this));
    }
    bindings
}

/// Links the storage of a new environment to its parent's for its closures' outer captures
/// (`EnvironmentSlots::link`), as a capture walk would find the parent's.
///
/// # Safety
/// `storage` is the live storage `allocate_environment` made.
unsafe fn link_parent_storage(
    vm: &Vm,
    parent: Value,
    storage: *const quench_runtime::tier_surface::EnvironmentSlots,
) {
    // SAFETY: as the caller guarantees.
    unsafe {
        if let Some(quench_runtime::tier_surface::EnvironmentRecord {
            function: owner,
            slots: parent_slots,
            ..
        }) = vm.heap_reads().environment(parent)
            && *owner != u32::MAX
            && *owner != quench_runtime::vm::ROOT_FUNCTION_ID
            && let Some(parent_storage) = parent_slots.dense_storage()
            && let Some(own) = (*storage).dense_storage()
        {
            quench_runtime::tier_surface::EnvironmentSlots::link(
                own,
                parent_storage,
                vm.heap_reads().collection_epoch(),
            );
        }
    }
}

/// Writes the environment and its storage into the window's entries.
///
/// # Safety
/// `entries` starts the entries of a live environment window (`activate_environment_in_lane`).
unsafe fn write_window_environment(
    entries: *mut Value,
    environment: Value,
    storage: *const quench_runtime::tier_surface::EnvironmentSlots,
) {
    // SAFETY: as the caller guarantees.
    unsafe {
        entries
            .add(usize::from(WINDOW_ENVIRONMENT))
            .write(environment);
        entries
            .add(usize::from(WINDOW_SLOTS))
            .write(std::mem::transmute::<u64, Value>(storage as u64));
    }
}

/// The slots of an environment made from the window whose entries are `entries`: the locals a
/// closure captured, each cleared in the window, which the environment owns from then on.
///
/// # Safety
/// `entries` starts the entries of a live environment window (`activate_environment_in_lane`).
pub(super) unsafe fn window_slots_taken(
    entries: *mut Value,
) -> quench_runtime::tier_surface::EnvironmentSlots {
    // SAFETY: as the caller guarantees.
    unsafe {
        let captured =
            std::mem::transmute::<Value, u64>(*entries.add(usize::from(WINDOW_CAPTURED)));
        let in_place = &*(std::mem::transmute::<Value, u64>(*entries.add(usize::from(WINDOW_SLOTS)))
            as *const quench_runtime::tier_surface::EnvironmentSlots);
        let locals = entries.add(usize::from(WINDOW_LOCALS));
        let window = EnvironmentWindow {
            locals: in_place.len() as u16,
            captured,
            rest: false,
            self_binding: None,
            parameter_registers: 0,
            arguments: None,
        };
        // SAFETY: the mask names locals of the window, which hold owned values.
        let slots = quench_runtime::tier_surface::EnvironmentSlots::from_captured(
            in_place.len(),
            window.captured,
            locals,
        );
        // Each captured local, one per bit of the mask, which names no slot past the locals.
        debug_assert_eq!(
            captured.checked_shr(u32::from(window.locals)).unwrap_or(0),
            0
        );
        delete_captured_locals(locals, captured);
        slots
    }
}

/// Clears each captured local of the window's `locals`, one per bit of `captured`, to `DELETED`:
/// the environment owns those values from then on.
///
/// # Safety
/// `locals` holds the window's locals, and each bit of `captured` names one of them.
unsafe fn delete_captured_locals(locals: *mut Value, mut remaining: u64) {
    // SAFETY: as the caller guarantees.
    unsafe {
        while remaining != 0 {
            locals
                .add(remaining.trailing_zeros() as usize)
                .write(Value::DELETED);
            remaining &= remaining - 1;
        }
    }
}

/// The scope of a window's environment: its program's alone, which needs no allocation, or
/// holding the dynamic `bindings` it takes over.
pub(super) fn window_scope_ref(
    program: ProgramId,
    bindings: Vec<(quench_runtime::bytecode::Atom, Value)>,
) -> quench_runtime::tier_surface::EnvironmentScopeRef {
    if bindings.is_empty() {
        return quench_runtime::tier_surface::EnvironmentScopeRef::of_program(program.raw());
    }
    quench_runtime::tier_surface::EnvironmentScopeRef::new(
        quench_runtime::tier_surface::EnvironmentScope {
            program: Some(program.raw()),
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: bindings.into(),
            with_objects: Box::default(),
        },
    )
}

/// The body of [[Construct]] for a constructor that only stores its parameters into fields
/// of `this` (`ScriptCallTarget::initializes`): its receiver
/// (`Vm::inline_construct_receiver`), and whether every store was a cached add
/// (`Vm::primary_field_add_hit`), which runs no guest code, so the body completed. After a
/// miss the constructor activates on the receiver: its body repeats the stores made so far
/// as stores of the same values to the own data properties they added, which leaves the
/// object as one activation would. A body whose adds all hit leaves its `ConstructPlan`,
/// with which a later construct allocates the finished object at once
/// (`planned_construction_in_lane`), which comes first. Out of line, so the construct keeps
/// its tail dispatch.
#[inline(never)]
pub(super) fn initialize_fields_in_lane(
    vm: &mut Vm,
    code: &ResidualProgram,
    callee: Value,
    constructor: Value,
    function: u32,
    argument: impl Fn(u16) -> Value,
) -> Option<(Value, bool)> {
    let stores = code
        .function(function as usize)
        .initializer_stores(&code.constants)?;
    let env = vm
        .same_realm_user_target(callee)
        .map_or(Value::UNDEFINED, |(_, _, env)| env);
    initialize_stores_in_lane(vm, callee, constructor, env, |vm, this, nested, each| {
        add_stores_in_lane(vm, code, env, this, stores, argument, nested, each)
    })
}

/// `this`, a fresh receiver of `callee`'s construction, with the storage its constructor's receivers
/// learned to reach (`Vm::reserve_learned_receiver`): every receiver takes it, as a forwarding
/// construction's fields arrive in the method it forwards to, so none moves from inline storage
/// to an arena run as they do.
#[inline(always)]
fn reserved_receiver(vm: &mut Vm, this: Value, callee: Value) -> Value {
    vm.reserve_learned_receiver(this, (callee, callee), 0);
    this
}

/// The receiver `Vm::inline_construct_receiver` allocates for a constructor that forwards its
/// arguments (`script_construct_keeping_miss`): from `callee`'s holding plan `plan` where it
/// has no fields, else from the template, which leaves that plan. `script_construct_miss` sends a
/// forwarding target here before it tests `ScriptCallTarget::initializes`, so a callee's plan
/// is only ever this one or `initialize_fields_in_lane`'s.
pub(super) fn planned_receiver_in_lane(
    vm: &mut Vm,
    callee: Value,
    plan: Option<&ConstructPlan>,
) -> Option<Value> {
    if let Some(plan) = plan.filter(|plan| plan.fields == 0) {
        let this = plan.allocate(vm, |_| Value::UNDEFINED);
        return Some(reserved_receiver(vm, this, callee));
    }
    let template = vm.inline_construct_template(callee)?;
    let (prototype, shape) = (template.proto(), template.shape());
    let this = vm.allocate_object(template);
    let this = reserved_receiver(vm, this, callee);
    if let Some(index) = construct_plan_index(callee)
        && let Some(callee_layout) = vm.function_prototype_layout(callee)
    {
        let plan = ConstructPlan {
            callee,
            callee_layout,
            prototype,
            shape,
            kind: ConstructPlanKind::Forwarding,
            ..EMPTY_CONSTRUCT_PLAN
        }
        .finish(vm);
        vm.lane_stack.construct_plans.install(index, plan);
        watch_construct_plan(vm, index, &[callee, prototype]);
    }
    Some(this)
}
