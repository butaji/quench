//! `node:domain` (lib/domain.js): domains as a stack of entered `Domain` emitters, the
//! active one mirrored in `process.domain`; emitters, async resources and native callbacks
//! made in a domain run inside it, and an uncaught error reaches the active domain's
//! `'error'` listeners through the uncaught-exception capture callback.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{Context, arg, call_method, functions, get, put};
use quench_runtime::{RootId, RootedError};

use crate::{modules::js::node_state, modules::keys::STATE};

#[path = "domain_shared_vm/emitters.rs"]
mod emitters;
#[path = "domain_shared_vm/errors.rs"]
mod errors;
#[path = "domain_shared_vm/hooks.rs"]
mod hooks;
#[path = "domain_shared_vm/members.rs"]
mod members;

pub(crate) use emitters::{emitter_emit, emitter_init};
pub(crate) use errors::{
    capture, clear_operation, error_handler_method, process_new_listener, process_remove_listener,
    refuse_capture, update_capture_operation,
};
pub(crate) use hooks::{hook_after, hook_before, hook_destroy, hook_init, top_level_callback};
pub(crate) use members::{
    add, bind, construct, create, enter_method, exit_method, intercept, remove, run, run_bound,
    run_intercepted,
};

const STATE_STACK: &str = "stack";
const STATE_EXPORTS: &str = "exports";
const STATE_SET_CAPTURE: &str = "setCapture";
const STATE_CAPTURE: &str = "capture";
const STATE_CLEAR: &str = "clear";
const STATE_UPDATE: &str = "update";
const STATE_CLASS: &str = "Domain";
const STATE_PAIRING: &str = "pairing";
const STATE_EMIT: &str = "emit";
const STATE_INIT: &str = "init";
const STATE_HOOK: &str = "hook";
const STATE_REQUIRE_STACK: &str = "requireStack";
const STATE_DEPRECATED: &str = "makeCallbackDeprecated";

const DOMAIN: &str = "domain";
const ACTIVE: &str = "active";
pub(crate) use crate::modules::keys::ERROR_EVENT;
const UNCAUGHT_EXCEPTION: &str = "uncaughtException";

/// `Domain.prototype`'s methods (Node assigns anonymous functions) with their operations.
const PROTOTYPE_METHODS: [(&str, crate::host::shared_vm::MarkedOperation); 8] = [
    (
        "_errorHandler",
        crate::host::shared_vm::marked_operation!("domainErrorHandler"),
    ),
    (
        "enter",
        crate::host::shared_vm::marked_operation!("domainEnter"),
    ),
    (
        "exit",
        crate::host::shared_vm::marked_operation!("domainExit"),
    ),
    (
        "add",
        crate::host::shared_vm::marked_operation!("domainAdd"),
    ),
    (
        "remove",
        crate::host::shared_vm::marked_operation!("domainRemove"),
    ),
    (
        "run",
        crate::host::shared_vm::marked_operation!("domainRun"),
    ),
    (
        "intercept",
        crate::host::shared_vm::marked_operation!("domainIntercept"),
    ),
    (
        "bind",
        crate::host::shared_vm::marked_operation!("domainBind"),
    ),
];

/// The async hook that carries the active domain into the callbacks of resources made in it.
const HOOK_CALLBACKS: [(&str, crate::host::shared_vm::MarkedOperation); 4] = [
    (
        "init",
        crate::host::shared_vm::marked_operation!("domainHookInit"),
    ),
    (
        "before",
        crate::host::shared_vm::marked_operation!("domainHookBefore"),
    ),
    (
        "after",
        crate::host::shared_vm::marked_operation!("domainHookAfter"),
    ),
    (
        "destroy",
        crate::host::shared_vm::marked_operation!("domainHookDestroy"),
    ),
];

/// The `'-'.repeat(40)` rule between an error's stack and the `require('domain')` stack.
const STACK_RULE_WIDTH: usize = 40;

fn nullish(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .is_none_or(|value| value.is_null() || value.is_undefined())
}

fn process(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}

fn state(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(STATE)
        .copied()
        .ok_or_else(|| RootedError::host("node:domain is not loaded"))
}

fn intrinsic(c: &mut Context<'_>, constructor: &str, member: &str) -> Result<RootId, RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let constructor = get(c, global, constructor)?;
        let prototype = get(c, constructor, "prototype")?;
        get(c, prototype, member)
    })
}

fn stack(c: &mut Context<'_>, state: RootId) -> Result<Vec<RootId>, RootedError> {
    let stack = get(c, state, STATE_STACK)?;
    c.array_like_values_rooted(stack)
}

/// Truncates the domain stack to `length` entries in place.
fn truncate_stack(c: &mut Context<'_>, state: RootId, length: usize) -> Result<(), RootedError> {
    let stack = get(c, state, STATE_STACK)?;
    let length = c.number(length as f64);
    put(c, stack, "length", length)
}

/// `exports.active = process.domain = domain`.
fn set_active(c: &mut Context<'_>, state: RootId, domain: RootId) -> Result<(), RootedError> {
    let exports = get(c, state, STATE_EXPORTS)?;
    put(c, exports, ACTIVE, domain)?;
    let process = process(c)?;
    put(c, process, DOMAIN, domain)
}

/// Node's `updateExceptionCapture`: the capture callback is installed while some domain on
/// the stack has an `'error'` listener.
fn update_capture(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let set_capture = get(c, state, STATE_SET_CAPTURE)?;
    let process = process(c)?;
    let null = c.null();
    let mut listening = false;
    let event = c.string_rooted(ERROR_EVENT);
    for domain in stack(c, state)? {
        let count = call_method(c, domain, "listenerCount", &[event])?;
        if c.to_number(count)? != 0.0 {
            listening = true;
            break;
        }
    }
    c.call_rooted(set_capture, process, &[null])?;
    if listening {
        let capture = get(c, state, STATE_CAPTURE)?;
        c.call_rooted(set_capture, process, &[capture])?;
    }
    Ok(())
}

/// Node's `domainUncaughtExceptionClear`: no domain stays entered past an uncaught error.
fn clear(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    truncate_stack(c, state, 0)?;
    let null = c.null();
    set_active(c, state, null)?;
    update_capture(c, state)
}

fn enter(c: &mut Context<'_>, state: RootId, domain: RootId) -> Result<(), RootedError> {
    set_active(c, state, domain)?;
    let entries = stack(c, state)?;
    let stack = get(c, state, STATE_STACK)?;
    let index = c.number(entries.len() as f64);
    c.set_property_rooted(stack, index, domain, stack)?;
    update_capture(c, state)
}

/// Exits `domain` and every domain entered after it; a domain not on the stack is left be.
fn exit(c: &mut Context<'_>, state: RootId, domain: RootId) -> Result<(), RootedError> {
    let entries = stack(c, state)?;
    let mut index = None;
    for (position, entry) in entries.iter().enumerate().rev() {
        if c.strict_equal_rooted(*entry, domain)? {
            index = Some(position);
            break;
        }
    }
    let Some(index) = index else {
        return Ok(());
    };
    truncate_stack(c, state, index)?;
    let active = match index.checked_sub(1) {
        Some(top) => entries[top],
        None => c.undefined(),
    };
    set_active(c, state, active)?;
    update_capture(c, state)
}

fn is_domain(c: &mut Context<'_>, state: RootId, value: RootId) -> Result<bool, RootedError> {
    let class = get(c, state, STATE_CLASS)?;
    Ok(c.is_object_rooted(value)? && c.instance_of_rooted(value, class)?)
}

/// Marks an error as the domain's: a non-enumerable `domain` and `domainThrown`.
fn mark_error(
    c: &mut Context<'_>,
    error: RootId,
    domain: RootId,
    thrown: bool,
) -> Result<(), RootedError> {
    install_members(
        c,
        error,
        &[
            Member::Data(Key::Name(DOMAIN), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[domain],
    )?;
    let thrown = c.boolean(thrown);
    put(c, error, "domainThrown", thrown)
}

/// Refuses `node:domain` while a capture callback is registered, which the domain module needs.
fn ensure_no_capture_callback(c: &mut Context<'_>) -> Result<(), RootedError> {
    let process = process(c)?;
    let has_capture = call_method(c, process, "hasUncaughtExceptionCaptureCallback", &[])?;
    if c.truthy_rooted(has_capture)? {
        let error = c.error_rooted(
            "A callback was registered through process.setUncaughtExceptionCaptureCallback(), which is mutually exclusive with using the `domain` module",
        )?;
        super::node_errors_shared_vm::decorate_error(
            c,
            error,
            crate::modules::codes::DOMAIN_CALLBACK_NOT_AVAILABLE,
        )?;
        return Err(c.throw(error));
    }
    Ok(())
}

/// The domain module's state: a retained null object registered in the builtin cache, holding
/// the `exports` object and the empty domain stack. Returns `(state, exports)`.
fn create_state(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let state = c.null_object_rooted()?;
    let state = c.retain(state)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(STATE.into(), state);
    let exports = c.object_rooted()?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_EXPORTS), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[exports],
    )?;
    let stack = c.array_rooted(&[])?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_STACK), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[stack],
    )?;
    install_members(
        c,
        exports,
        &[
            Member::Data(Key::Name("_stack"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[stack],
    )?;
    Ok((state, exports))
}

/// Defines the prototype methods of `Domain` as the `class` of `emitter`'s subclass.
fn define_prototype(
    c: &mut Context<'_>,
    class: RootId,
    emitter: RootId,
    emitter_prototype: RootId,
) -> Result<(), RootedError> {
    c.set_prototype_rooted(class, emitter)?;
    let prototype = get(c, class, "prototype")?;
    c.set_prototype_rooted(prototype, emitter_prototype)?;
    let undefined = c.undefined();
    install_members(
        c,
        prototype,
        &[
            Member::Data(Key::Name("members"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[undefined],
    )?;
    for (name, operation_name) in PROTOTYPE_METHODS {
        let function = c.host_function_named(operation_name.id(), "")?;
        {
            let member_key = c.string_rooted(name);
            install_members(c, prototype, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[function])?;
        }
    }
    Ok(())
}

/// Defines `createDomain`, `create`, and `exports.active` starting unset.
fn define_create_helpers(c: &mut Context<'_>, exports: RootId) -> Result<(), RootedError> {
    let create = c.host_function_named(
        crate::host::shared_vm::operation!("domainCreate"),
        "createDomain",
    )?;
    install_members(
        c,
        exports,
        &[
            Member::Data(Key::Name("createDomain"), DataValue::Capture(0)),
            Member::Data(Key::Name("create"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[create, create],
    )?;
    let null = c.null();
    install_members(
        c,
        exports,
        &[
            Member::Data(Key::Name(ACTIVE), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[null],
    )
}

/// Defines `Domain` over the `events` emitter. Returns the emitter and its prototype.
fn define_domain_class(
    c: &mut Context<'_>,
    state: RootId,
    exports: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let emitter = crate::host::shared_vm::commonjs::events_module(c)?;
    let emitter_prototype = get(c, emitter, "prototype")?;
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("domainConstruct"),
        "Domain",
    )?;
    define_prototype(c, class, emitter, emitter_prototype)?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_CLASS), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[class],
    )?;
    install_members(
        c,
        exports,
        &[
            Member::Data(Key::Name("Domain"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[class],
    )?;
    define_create_helpers(c, exports)?;
    Ok((emitter, emitter_prototype))
}

/// Defines the capture, clear and update functions, the pairing map, and the async hook that
/// carries domains across the resources made in them.
fn define_state_machinery(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    for (name, operation_name, function_name) in [
        (
            STATE_CAPTURE,
            crate::host::shared_vm::operation!("domainCapture"),
            "",
        ),
        (
            STATE_CLEAR,
            crate::host::shared_vm::operation!("domainClear"),
            "domainUncaughtExceptionClear",
        ),
        (
            STATE_UPDATE,
            crate::host::shared_vm::operation!("domainUpdateCapture"),
            "updateExceptionCapture",
        ),
    ] {
        let function = c.host_function_named(operation_name, function_name)?;
        {
            let member_key = c.string_rooted(name);
            install_members(c, state, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[function])?;
        }
    }
    let map = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        get(c, global, "Map")
    })?;
    let pairing = c.construct_rooted(map, map, &[])?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_PAIRING), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[pairing],
    )?;
    let hooks = c.object_rooted()?;
    functions(c, hooks, &HOOK_CALLBACKS)?;
    let async_hooks = super::async_hooks_shared_vm::module(c)?;
    let hook = call_method(c, async_hooks, "createHook", &[hooks])?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_HOOK), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[hook],
    )
}

/// Subscribes to `process`'s `'newListener'` and `'removeListener'` to keep the clearer first.
fn observe_process(c: &mut Context<'_>) -> Result<(), RootedError> {
    let process = process(c)?;
    for (event, operation_name) in [
        (
            "newListener",
            crate::host::shared_vm::operation!("domainProcessNewListener"),
        ),
        (
            "removeListener",
            crate::host::shared_vm::operation!("domainProcessRemoveListener"),
        ),
    ] {
        let listener = c.host_function_named(operation_name, "")?;
        let event = c.string_rooted(event);
        call_method(c, process, "on", &[event, listener])?;
    }
    Ok(())
}

/// Records the original capture setter and refuses direct calls to it while domains own the
/// capture callback.
fn route_capture_through_domains(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let require_stack = c.error_rooted("require(`domain`) at this point")?;
    let require_stack = get(c, require_stack, "stack")?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_REQUIRE_STACK), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[require_stack],
    )?;
    let process = process(c)?;
    let set_capture = get(c, process, "setUncaughtExceptionCaptureCallback")?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_SET_CAPTURE), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[set_capture],
    )?;
    let refuse = c.host_function_named(
        crate::host::shared_vm::operation!("domainRefuseCapture"),
        "",
    )?;
    put(c, process, "setUncaughtExceptionCaptureCallback", refuse)?;
    let no = c.boolean(false);
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_DEPRECATED), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[no],
    )
}

/// Patches `EventEmitter` so emitters join the active domain, keeping the originals in the state.
fn install_emitter_overrides(
    c: &mut Context<'_>,
    state: RootId,
    emitter: RootId,
    emitter_prototype: RootId,
) -> Result<(), RootedError> {
    let yes = c.boolean(true);
    put(c, emitter, "usingDomains", yes)?;
    let init = get(c, emitter, "init")?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_INIT), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[init],
    )?;
    let init =
        c.host_function_named(crate::host::shared_vm::operation!("domainEmitterInit"), "")?;
    put(c, emitter, "init", init)?;
    let emit = get(c, emitter_prototype, "emit")?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_EMIT), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[emit],
    )?;
    let emit = c.host_function_named(
        crate::host::shared_vm::operation!("domainEmitterEmit"),
        "emit",
    )?;
    put(c, emitter_prototype, "emit", emit)
}

/// `node:domain`.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    ensure_no_capture_callback(c)?;
    let (state, exports) = create_state(c)?;
    let (emitter, emitter_prototype) = define_domain_class(c, state, exports)?;
    define_state_machinery(c, state)?;
    observe_process(c)?;
    route_capture_through_domains(c, state)?;
    install_emitter_overrides(c, state, emitter, emitter_prototype)?;
    let trampoline = c.host_function_named(
        crate::host::shared_vm::operation!("domainTopLevelCallback"),
        "topLevelDomainCallback",
    )?;
    super::domain_trampoline::register(c, trampoline)?;
    Ok(exports)
}
