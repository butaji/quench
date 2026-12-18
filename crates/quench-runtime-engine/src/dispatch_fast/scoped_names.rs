//! Names a window activation resolves through its scope: the `with` objects of its chain
//! (`LaneStack::with_chain`) and the dynamic bindings of its record (`FrameRecord`), which only a
//! suspended function has. A function that reaches names this way (`CallPlan::holds_window_scope`) runs
//! its by-name loads and stores, local stores and closures here instead of in a frame, where
//! `Vm::find_with_binding`, `Vm::load_name_call` and `Vm::closure_in_realm` make them. A lookup
//! the shapes of the objects alone do not decide, or that no `with` object, dynamic binding or
//! global read past every scope (`Vm::read_past_scopes`) answers, leaves the instruction to the
//! general path before any effect.
use super::window_owner::WindowScope;
use super::with_scopes::WithChain;
use super::*;
use quench_runtime::bytecode::Atom;

/// The `with` objects of the activation at `depth`'s chain (`LaneStack::with_chain`), which only a `with` statement
/// that has been entered leaves; none before that.
fn entered_with_chain(vm: &Vm, depth: usize) -> WithChain {
    if vm.scope.with_entered {
        WithChain::from_iter(vm.lane_stack.with_chain(depth))
    } else {
        WithChain::new()
    }
}

/// The scope of the innermost activation, when it is an environment window: registers `r` and
/// the record at `ip` of its function are the access's. `at_site` where the access is an
/// instruction a binding site scopes (`Frame::binding_site_pc`). `None` in a frame's run.
pub(crate) fn window_scope(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    at_site: bool,
) -> Option<WindowScope> {
    let vm = unsafe { vm(cx) };
    let depth = vm.lane_stack.activation_count().checked_sub(1)?;
    let activation = vm.lane_stack.top_frame()?;
    let script = activation.script().filter(|script| script.environment)?;
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the running
    // function's view.
    let (code, pc) = unsafe { (&*(*cx).code, record_pc(cx, ip)) };
    let body = code.function(activation.function() as usize);
    // SAFETY: the activation's window follows its registers (`activate_environment_in_lane`).
    let entries = unsafe { r.0.add(usize::from(body.registers)) };
    let (env, captured) = capture_environment(r, Register::from_raw(body.registers));
    Some(WindowScope {
        function: activation.function(),
        program: unsafe { (*cx).program },
        this: unsafe { (*cx).registers }.this(),
        env,
        captured,
        record: script.record,
        site: at_site.then_some(pc as u32 + 1),
        chain: entered_with_chain(vm, depth),
        registers: r,
        locals: unsafe { entries.add(usize::from(WINDOW_LOCALS)) },
        local_count: usize::from(body.locals),
        kept: script.argc,
    })
}

/// The environment an environment window's captures read from, and whether it is the window's own (made
/// when a closure captured its locals) rather than its closure's: registers `r` of a function of `registers`.
fn capture_environment(r: Registers, registers: Register) -> (Value, bool) {
    let own = r.get(registers.offset(WINDOW_ENVIRONMENT));
    match own.is_deleted() {
        false => (own, true),
        true => (r.env(), false),
    }
}

/// The environment the captures of the running activation read from and whether it is its own, as the scope
/// its owner steps take finds it (`Vm::running_owner`: `window_scope`, `plain_scope`, else the running
/// frame), read without building that scope. `cx` holds the innermost body's state
/// (`native_frames::in_innermost_frame`).
pub(crate) fn running_environment(cx: *mut LaneContext) -> (Value, bool) {
    let vm = unsafe { vm(cx) };
    let r = unsafe { (*cx).registers };
    let Some(activation) = vm.lane_stack.top_frame() else {
        let frame = &vm.frames[unsafe { (*cx).frame() }];
        return (frame.env, frame.captured);
    };
    match activation.script().filter(|script| script.environment) {
        // SAFETY: the context's program outlives the lane run.
        Some(_) => capture_environment(
            r,
            Register::from_raw(
                unsafe { &*(*cx).code }
                    .function(activation.function() as usize)
                    .registers,
            ),
        ),
        None => (r.env(), false),
    }
}

/// The innermost activation as the owner of its steps where it is a plain one (registers only, no locals window): its
/// closure's environment is the one its captures read, it has no locals, no record and no `with` objects. `None` in an
/// environment window (`window_scope`) or a frame's run.
pub(crate) fn plain_scope(cx: *mut LaneContext, r: Registers) -> Option<WindowScope> {
    let vm = unsafe { vm(cx) };
    let activation = vm.lane_stack.top_frame()?;
    let script = activation.script().filter(|script| !script.environment)?;
    Some(WindowScope {
        function: activation.function(),
        program: unsafe { (*cx).program },
        this: unsafe { (*cx).registers }.this(),
        env: unsafe { (*cx).registers }.env(),
        captured: false,
        record: script.record,
        site: None,
        chain: WithChain::new(),
        registers: r,
        locals: r.0,
        local_count: 0,
        kept: 0,
    })
}

#[quench_macros::ext(DispatchFastScopedNamesVm)]
impl Vm {
    /// The innermost object of `scope`'s chain that has `atom`, with its value there, as
    /// `find_with_binding` finds it for a frame: `Some(None)` where none does, `None` where the
    /// objects' shapes alone do not decide. The lookup reads the scope as a frame's and runs
    /// no guest code.
    fn window_with_binding(
        &self,
        scope: &WindowScope,
        atom: Atom,
    ) -> Option<Option<(Value, Value)>> {
        if scope.chain.is_empty() || self.atom_class(atom).contains(AtomClass::INTERNAL) {
            return Some(None);
        }
        let objects = self.with_objects_before_binding(scope, atom);
        self.plain_first_with_binding(&objects, atom)
    }
}

/// The read of `atom` the window activation at `ip` makes by name, as `Vm::load_name_call`
/// makes it: its value and its call's receiver, the `with` object that has it, else the dynamic
/// binding it resolves (`Vm::dynamic_binding`): its own, which a direct eval declared in its record's
/// environment, or an enclosing activation's; else, where no scope binds it, the global read
/// (`Vm::read_past_scopes`, its cached field at `site`), as a direct eval's `eval` or a global's
/// name is read. `None`, before any effect, leaves it to the general path.
fn scoped_name_read(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    atom: Atom,
    site: u16,
) -> Option<(Value, Value)> {
    let vm = unsafe { vm(cx) };
    if vm.atom_class(atom).contains(AtomClass::INTERNAL) {
        return (atom == vm.atom.runtime.new_target)
            .then(|| innermost_new_target(cx))
            .flatten()
            .map(|value| (value, Value::UNDEFINED));
    }
    let scope = window_scope(cx, r, ip, true)?;
    if let Some((object, value)) = vm.window_with_binding(&scope, atom)? {
        return Some((value, object));
    }
    if let Some(value) = vm.dynamic_binding(&scope, atom) {
        return (!value.is_deleted()).then_some((value, Value::UNDEFINED));
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    vm.read_past_scopes(code, &scope, atom, site)
        .map(|value| (value, Value::UNDEFINED))
}

/// `new.target` of the innermost lane activation (`activation_new_target`); `None` with no lane
/// activation, or where it does not answer, leaving the read to the frame.
fn innermost_new_target(cx: *mut LaneContext) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let activation = vm.lane_stack.top_frame()?;
    // SAFETY: the context's program outlives the lane run.
    activation_new_target(vm, unsafe { &*(*cx).code }, &activation)
}

/// The value `new.target` has in the activation `activation` runs, as the frame it would be
/// answers it (`initialize_activation_bindings`): for a `new F` (`Completion::Constructs`,
/// `CrossConstructs`) it is the callee `F`; for a `super(...)` chain (`Completion::SuperConstructs`)
/// it walks to the enclosing `new F` (`lane_new_target`); for a plain call (`Plain`, `Cross`) it is
/// `undefined`. `None` where the completion does not carry it, and for an arrow or the program's
/// root, whose `new.target` is the enclosing one's.
fn activation_new_target(vm: &Vm, code: &ResidualProgram, activation: &ActivationView) -> Option<Value> {
    let script = activation.script()?;
    let function = activation.function();
    if function == quench_runtime::vm::ROOT_FUNCTION_ID
        || code.function_get(function as usize)?.kind.is_arrow()
    {
        return None;
    }
    match script.completion {
        Completion::Constructs | Completion::CrossConstructs => Some(script.callee),
        Completion::SuperConstructs => super::derived_frames::lane_new_target(vm),
        Completion::Plain | Completion::Cross => Some(Value::UNDEFINED),
        _ => None,
    }
}

/// How a store by name of a window activation went among its `with` objects.
enum ScopedStore {
    /// The object that has the name took it, as `Vm::store_with_binding` stores to it.
    Stored,
    /// No object has the name: the store is the activation's own.
    Unscoped,
    /// The objects' shapes alone do not decide, or the store is not a plain one: it is left to
    /// the general path before any effect.
    Undecided,
}

/// `value` stored to `atom` in the scope `scope` of the window activation.
fn scoped_store(vm: &mut Vm, scope: &WindowScope, atom: Atom, value: Value) -> ScopedStore {
    match vm.window_with_binding(scope, atom) {
        None => ScopedStore::Undecided,
        Some(None) => ScopedStore::Unscoped,
        Some(Some((object, _))) if vm.set_plain_named_property(object, atom, value).is_some() => {
            ScopedStore::Stored
        }
        Some(Some(_)) => ScopedStore::Undecided,
    }
}

/// The environment a window activation's closure is made over: its entries at `registers` make it, with the record's
/// dynamic bindings, which the environment takes over as a frame's promotion takes its own (`window_environment`).
fn window_closure_environment(
    vm: &mut Vm,
    code: &ResidualProgram,
    cx: *mut LaneContext,
    r: Registers,
    registers: Register,
    scope: &mut WindowScope,
) -> Value {
    let bindings = scope.record_bindings_mut().map(std::mem::take);
    // SAFETY: the running window activation's entries start at `registers`, and its
    // environment's parent is the context's.
    unsafe {
        window_environment(
            vm,
            code,
            r.0.add(registers.index()),
            scope.function,
            (*cx).registers.env(),
            scope.program,
            (*cx).registers.this(),
            bindings,
        )
    }
}

/// The closure of `function` over `environment` at the window's binding site, if it is at one (`site_environment`),
/// capturing the `with` objects it entered (`closure_over_scope`). `None` where either fails.
fn closure_in_scope(
    vm: &mut Vm,
    code: &ResidualProgram,
    function: u32,
    environment: Value,
    scope: &WindowScope,
) -> Option<Value> {
    let site = scope
        .site
        .filter(|pc| vm.site_has_bindings(scope.program, scope.function, *pc));
    vm.site_environment(environment, site)
        .and_then(|environment| {
            vm.closure_over_scope(code, function, environment, vm.realm.globals, &scope.chain)
        })
        .ok()
}

/// The closure of `function` a window activation makes at `ip`: over its environment, which a
/// frame's promotion would make, carrying the activation's dynamic bindings
/// (`window_environment`) and, at a binding site, the site's scope
/// (`Vm::site_environment`), and capturing the `with` objects it entered
/// (`Vm::closure_over_scope`). Out of line, as `window_closure_value_in_lane`.
#[inline(never)]
fn scoped_closure_value(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    function: u32,
    registers: Register,
) -> Option<Value> {
    let mut scope = window_scope(cx, r, ip, true)?;
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let environment = window_closure_environment(vm, code, cx, r, registers, &mut scope);
    let value = closure_in_scope(vm, code, function, environment, &scope);
    note_allocation(vm);
    value
}

/// `ScopeReads::name` of the lane: the by-name read of `atom` through the window's scope into
/// `destination` and, for a call, `receiver`; `false` where the scope does not answer it. `site` is
/// the load's global-read cache field (`LOAD_NAME`'s `c`).
///
/// # Safety
/// `cx` is the running lane's context, and `r` its register file, live for the row's step.
pub(crate) unsafe fn scoped_name_into(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    atom: Atom,
    destination: Register,
    receiver: Option<Register>,
    site: u16,
) -> bool {
    let Some((value, receiver_value)) = scoped_name_read(cx, r, ip, atom, site) else {
        return false;
    };
    r.set(destination, value);
    if let Some(receiver) = receiver {
        r.set(receiver, receiver_value);
    }
    true
}

/// `ScopeReads::store` of the lane: `value` stored to `atom` in the `with` object the window's scope holds it in.
///
/// # Safety
/// As `scoped_name_into`.
pub(crate) unsafe fn scoped_store_into(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    atom: Atom,
    value: u64,
) -> bool {
    let vm = unsafe { vm(cx) };
    let Some(scope) = window_scope(cx, r, ip, true) else {
        return false;
    };
    matches!(
        scoped_store(vm, &scope, atom, Value::from_bits(value)),
        ScopedStore::Stored
    )
}

/// `ScopeReads::local` of the lane: `value` stored to local `slot` in the `with` object that has the local's name.
///
/// # Safety
/// As `scoped_name_into`.
pub(crate) unsafe fn scoped_local_store_into(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    slot: u16,
    value: u64,
) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let Some(scope) = window_scope(cx, r, ip, false) else {
        return false;
    };
    let Some(&atom) = code
        .function(scope.function as usize)
        .local_atoms
        .get(usize::from(slot))
    else {
        return false;
    };
    matches!(
        scoped_store(vm, &scope, atom, Value::from_bits(value)),
        ScopedStore::Stored
    )
}

/// `ScopeReads::closure` of the lane: the closure of `function` over the window's scope, as a frame's
/// run makes it where the running activation keeps no environment of its own.
///
/// # Safety
/// As `scoped_name_into`.
pub(crate) unsafe fn scoped_closure_into(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    function: u32,
    window: Register,
) -> Option<Value> {
    if unsafe { (*cx).registers }.env().is_deleted() {
        return closure_value_of_in_lane(cx, function);
    }
    scoped_closure_value(cx, r, ip, function, window)
}
