//! Public async-hooks classes over the shared context and hook engines.
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attr, Attrs, DataValue, Key, Member as TableMember, Method,
    MethodData, install_members,
};
use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::js::{arg, call_method, get, node_state, put, Context};
use quench_runtime::{RootId, RootedError};

#[path = "public/resources.rs"]
mod resources;
pub(crate) use resources::{
    bound_dynamic, bound_fixed, resource, resource_bind, resource_destroy, resource_finalize,
    resource_id, resource_run, resource_static_bind, resource_trigger,
};

/// The function data's private keys of an instance's fields.
const PRIVATE_FIELDS: [&str; 4] = ["localId", "defaultValue", "name", "scopeState"];
/// The hook engine's operations the AsyncHook class calls, by their data names.
const HOOK_OPERATIONS: [(&str, MarkedOperation); 3] = [
    ("initializeHook", marked_operation!("asyncHookInit")),
    ("enableHook", marked_operation!("asyncHookEnable")),
    ("disableHook", marked_operation!("asyncHookDisable")),
];

/// A prototype member: a method's operation, or the `name` accessor.
#[derive(Clone, Copy)]
enum Member {
    Method(MarkedOperation),
    NameGetter,
}

/// A public class: its name, constructor operation, prototype members, and whether the
/// module exports it.
struct Class {
    name: &'static str,
    operation: MarkedOperation,
    members: &'static [(&'static str, Member)],
    exported: bool,
}

const CLASSES: [Class; 4] = [
    Class {
        name: "AsyncResource",
        operation: marked_operation!("asyncPublicResource"),
        members: &[
            (
                "runInAsyncScope",
                Member::Method(marked_operation!("asyncPublicResourceRun")),
            ),
            (
                "emitDestroy",
                Member::Method(marked_operation!("asyncPublicResourceDestroy")),
            ),
            (
                "asyncId",
                Member::Method(marked_operation!("asyncPublicResourceId")),
            ),
            (
                "triggerAsyncId",
                Member::Method(marked_operation!("asyncPublicResourceTrigger")),
            ),
            (
                "bind",
                Member::Method(marked_operation!("asyncPublicResourceBind")),
            ),
        ],
        exported: true,
    },
    Class {
        name: "AsyncLocalStorage",
        operation: marked_operation!("asyncPublicStorage"),
        members: &[
            ("name", Member::NameGetter),
            (
                "disable",
                Member::Method(marked_operation!("asyncLocalStorageDisable")),
            ),
            (
                "enterWith",
                Member::Method(marked_operation!("asyncLocalStorageEnterWith")),
            ),
            (
                "run",
                Member::Method(marked_operation!("asyncPublicStorageRun")),
            ),
            (
                "exit",
                Member::Method(marked_operation!("asyncPublicStorageExit")),
            ),
            (
                "getStore",
                Member::Method(marked_operation!("asyncPublicStorageGet")),
            ),
            (
                "withScope",
                Member::Method(marked_operation!("asyncPublicStorageScope")),
            ),
        ],
        exported: true,
    },
    Class {
        name: "AsyncHook",
        operation: marked_operation!("asyncPublicHook"),
        members: &[
            (
                "enable",
                Member::Method(marked_operation!("asyncPublicHookEnable")),
            ),
            (
                "disable",
                Member::Method(marked_operation!("asyncPublicHookDisable")),
            ),
        ],
        exported: false,
    },
    Class {
        name: "RunScope",
        operation: marked_operation!("asyncPublicScope"),
        members: &[(
            "dispose",
            Member::Method(marked_operation!("asyncPublicScopeDispose")),
        )],
        exported: false,
    },
];

/// Static methods: class, name and operation.
const STATICS: [(&str, &str, MarkedOperation); 3] = [
    (
        "AsyncResource",
        "bind",
        marked_operation!("asyncPublicResourceStaticBind"),
    ),
    (
        "AsyncLocalStorage",
        "bind",
        marked_operation!("asyncPublicStorageBind"),
    ),
    (
        "AsyncLocalStorage",
        "snapshot",
        marked_operation!("asyncPublicStorageSnapshot"),
    ),
];

/// Module functions over the public classes' data.
const PUBLIC_FUNCTIONS: [(&str, MarkedOperation); 4] = [
    ("createHook", marked_operation!("asyncPublicCreateHook")),
    ("executionAsyncId", marked_operation!("asyncExecutionId")),
    ("triggerAsyncId", marked_operation!("asyncTriggerId")),
    (
        "executionAsyncResource",
        marked_operation!("asyncExecutionResource"),
    ),
];

/// Module functions over the engine's API, including the host's private entries.
const ENGINE_FUNCTIONS: [(&str, MarkedOperation); 4] = [
    ("enabledHooksExist", marked_operation!("asyncHooksEnabled")),
    (
        "\0quench:async_hooks:emit_init",
        marked_operation!("asyncExternalInit"),
    ),
    (
        "\0quench:async_hooks:defaultTriggerScope",
        marked_operation!("asyncDefaultTriggerScope"),
    ),
    (
        "\0quench:async_hooks:getDefaultTriggerAsyncId",
        marked_operation!("asyncGetDefaultTrigger"),
    ),
];

pub(crate) fn private(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let key = get(c, data, name)?;
    c.get_property_rooted(object, key)
}
pub(crate) fn set_private(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let data = c.host_function_data()?;
    let key = get(c, data, name)?;
    install_members(
        c,
        object,
        &[
            TableMember::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::of(&[Attr::Writable]),
        &[value],
    )?;
    Ok(())
}
pub(crate) use crate::modules::util_shared_vm::require_new as new_only;
pub(crate) fn validate_function(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<(), RootedError> {
    if c.is_callable_rooted(value)? {
        return Ok(());
    }
    let error = crate::modules::util_shared_vm::argument_type_error(c, value, name, "function")?;
    if let Some(exception) = error.exception {
        crate::modules::node_errors_shared_vm::hide_type_error(
            c,
            exception,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?;
    }
    Err(error)
}
/// Whether a microtask queued now must carry async context: Node's
/// `AsyncContextFrame.current() || enabledHooksExist()`, which `queueMicrotask` tests.
pub(crate) fn microtask_carries_context(c: &mut Context<'_>) -> Result<bool, RootedError> {
    let store = node_state(c).borrow().async_hooks.has_visible_store();
    Ok(store || crate::modules::async_hook_registry_shared_vm::hooks_exist(c)?)
}
fn method(
    c: &mut Context<'_>,
    holder: RootId,
    name: &'static str,
    op: MarkedOperation,
    data: RootId,
) -> Result<(), RootedError> {
    let member = TableMember::Method(Method::named(name, op, MethodData::Capture(0)));
    install_members(c, holder, &[member], Attrs::HIDDEN, &[data])
}
/// Module functions, enumerable, each with `data`.
fn module_functions(
    c: &mut Context<'_>,
    module: RootId,
    functions: &[(&'static str, MarkedOperation)],
    data: RootId,
) -> Result<(), RootedError> {
    let members: Vec<TableMember> = functions
        .iter()
        .map(|&(name, op)| TableMember::Method(Method::named(name, op, MethodData::Capture(0))))
        .collect();
    install_members(c, module, &members, Attrs::ENUMERABLE, &[data])
}

pub(crate) fn build(c: &mut Context<'_>, api: RootId) -> Result<RootId, RootedError> {
    let data = class_data(c, api)?;
    let module = c.object_rooted()?;
    for class in &CLASSES {
        install_class(c, module, data, class)?;
    }
    for (class, name, op) in STATICS {
        let constructor = get(c, data, class)?;
        method(c, constructor, name, op, data)?;
    }
    install_scope_dispose(c, data)?;
    install_finalizer(c, api, data)?;
    module_functions(c, module, &PUBLIC_FUNCTIONS, data)?;
    module_functions(c, module, &ENGINE_FUNCTIONS, api)?;
    install_providers(c, module)?;
    Ok(module)
}

/// The classes' shared function data: the private field keys and the hook operations.
fn class_data(c: &mut Context<'_>, api: RootId) -> Result<RootId, RootedError> {
    let data = c.null_object_rooted()?;
    for field in PRIVATE_FIELDS {
        let key = c.private_symbol_rooted(Some(field));
        put(c, data, field, key)?;
    }
    for (name, op) in HOOK_OPERATIONS {
        let function = c.host_function_with_data(op.id(), api)?;
        put(c, data, name, function)?;
    }
    Ok(data)
}

fn install_class(
    c: &mut Context<'_>,
    module: RootId,
    data: RootId,
    class: &Class,
) -> Result<(), RootedError> {
    let constructor = c.host_constructor_named_with_data(class.operation.id(), class.name, data)?;
    let prototype = get(c, constructor, "prototype")?;
    install_members(
        c,
        constructor,
        &[
            TableMember::Data(Key::Name("prototype"), DataValue::Capture(0)),
        ],
        Attrs::of(&[]),
        &[prototype],
    )?;
    put(c, data, class.name, constructor)?;
    if class.exported {
        let export = TableMember::Data(Key::Name(class.name), DataValue::Capture(0));
        install_members(c, module, &[export], Attrs::ENUMERABLE, &[constructor])?;
    }
    for &(name, member) in class.members {
        match member {
            Member::Method(op) => method(c, prototype, name, op, data)?,
            Member::NameGetter => {
                let getter = TableMember::Accessor(Accessor {
                    key: Key::Name(name),
                    getter: crate::host::shared_vm::marked_operation!("asyncPublicStorageName"),
                    setter: None,
                    getter_data: MethodData::Capture(0),
                    setter_data: MethodData::Capture(0),
                    naming: AccessorName::Exact("get name"),
                });
                install_members(c, prototype, &[getter], Attrs::CONFIGURABLE, &[data])?;
            }
        }
    }
    Ok(())
}

/// `RunScope.prototype[Symbol.dispose]`.
fn install_scope_dispose(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let scope = get(c, data, "RunScope")?;
    let prototype = get(c, scope, "prototype")?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let dispose = get(c, symbol, "dispose")?;
    let callback = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("asyncPublicScopeSymbolDispose"),
        "[Symbol.dispose]",
        data,
    )?;
    install_members(
        c,
        prototype,
        &[
            TableMember::Data(Key::Rooted(dispose), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[callback],
    )?;
    Ok(())
}

/// The FinalizationRegistry that destroys collected AsyncResources, shared with the engine.
fn install_finalizer(c: &mut Context<'_>, api: RootId, data: RootId) -> Result<(), RootedError> {
    let finalize = c.host_function_with_data(
        crate::host::shared_vm::operation!("asyncPublicResourceFinalize"),
        data,
    )?;
    let global = c.global_root()?;
    let registry = get(c, global, "FinalizationRegistry")?;
    let registry = c.construct_rooted(registry, registry, &[finalize])?;
    put(c, data, "finalizer", registry)?;
    let resource = get(c, data, "AsyncResource")?;
    put(c, api, "resourceClass", resource)?;
    put(c, api, "resourceFinalizer", registry)
}

/// `asyncWrapProviders`: each provider type's code, frozen.
fn install_providers(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    let providers = c.null_object_rooted()?;
    for (code, name) in crate::modules::native_async_wrap::PROVIDER_TYPES.iter().enumerate() {
        let code = c.number(code as f64);
        put(c, providers, name, code)?;
    }
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    call_method(c, object, "freeze", &[providers])?;
    put(c, module, "asyncWrapProviders", providers)
}

pub(crate) fn hook(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "AsyncHook", None)?;
    let options = arg(c, args, 0);
    let mut values = vec![this];
    for name in [
        "init",
        "before",
        "after",
        "destroy",
        "promiseResolve",
        "trackPromises",
    ] {
        values.push(get(c, options, name)?);
    }
    let data = c.host_function_data()?;
    let initialize = get(c, data, "initializeHook")?;
    let undefined = c.undefined();
    c.call_rooted(initialize, undefined, &values)?;
    Ok(this)
}
pub(crate) fn create_hook(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let constructor = get(c, data, "AsyncHook")?;
    c.construct_rooted(constructor, constructor, args)
}
/// Calls the hook engine's operation named `name` in the class data on `this`.
fn hook_operation(c: &mut Context<'_>, this: RootId, name: &str) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let function = get(c, data, name)?;
    let undefined = c.undefined();
    c.call_rooted(function, undefined, &[this])
}
pub(crate) fn hook_enable(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    hook_operation(c, this, "enableHook")
}
pub(crate) fn hook_disable(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    hook_operation(c, this, "disableHook")
}
