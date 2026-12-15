//! CLI eval's lazy builtin globals, using the original Module loader and VM properties.
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, Key, Member, MethodData, install_members,
};
use crate::modules::host_members::define_data;
use crate::modules::js::{Context, get, node_state};
use quench_runtime::{RootId, RootedError, Value};

pub(crate) fn install(c: &mut Context<'_>) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let module = crate::host::shared_vm::commonjs::module_module(c)?;
    let id = c.string_rooted("<eval>");
    let dummy = c.construct_rooted(module, module, &[id])?;
    let delete = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let reflect = get(c, global, "Reflect")?;
        get(c, reflect, "deleteProperty")
    })?;
    for name in super::module_shared_vm::BUILTIN_MODULES.iter().copied() {
        if name.starts_with('_') || name.contains('/') {
            continue;
        }
        let key = c.string_rooted(name);
        let own = c.own_property_descriptor_rooted(global, key)?;
        if !c.rooted_value(own).is_some_and(Value::is_undefined) {
            continue;
        }
        install_lazy_builtin(c, global, key, dummy, delete)?;
    }
    Ok(())
}

/// Makes a builtin's global property lazy: its getter loads the builtin, and its setter
/// replaces the getter with the user's value.
fn install_lazy_builtin(
    c: &mut Context<'_>,
    global: RootId,
    key: RootId,
    dummy: RootId,
    delete: RootId,
) -> Result<(), RootedError> {
    let binding = builtin_binding(c, global, key, delete)?;
    // Setter data does not retain the dummy module after the initial getter
    // is replaced. Saved initial getters retain their original loader.
    let data = c.null_object_rooted()?;
    define_data(
        c,
        data,
        &[(Key::Name("binding"), binding), (Key::Name("module"), dummy)],
        Attrs::ENUMERABLE,
    )?;
    let lazy = Member::Accessor(Accessor {
        key: Key::Rooted(key),
        getter: marked_operation!("nodeEvalBuiltinGet"),
        setter: Some(marked_operation!("nodeEvalBuiltinSet")),
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Capture(1),
        naming: AccessorName::Split {
            get: "get",
            set: "setReal",
        },
    });
    install_members(
        c,
        global,
        &[lazy],
        Attrs::CONFIGURABLE,
        &[data, binding],
    )?;
    record_setter(c, global, key, binding)
}

/// The binding a lazy builtin's accessors read: the global `target`, its `key` and `delete`.
fn builtin_binding(
    c: &mut Context<'_>,
    global: RootId,
    key: RootId,
    delete: RootId,
) -> Result<RootId, RootedError> {
    let binding = c.null_object_rooted()?;
    define_data(
        c,
        binding,
        &[
            (Key::Name("target"), global),
            (Key::Name("key"), key),
            (Key::Name("delete"), delete),
        ],
        Attrs::ENUMERABLE,
    )?;
    Ok(binding)
}

/// Keeps the global's setter for the key on the binding, for `load` to reinstall.
fn record_setter(c: &mut Context<'_>, global: RootId, key: RootId, binding: RootId) -> Result<(), RootedError> {
    let setter = c
        .own_property_fields_rooted(global, key)?
        .and_then(|fields| fields.set)
        .ok_or_else(|| RootedError::host("a lazy builtin has no setter"))?;
    define_data(c, binding, &[(Key::Name("setter"), setter)], Attrs::ENUMERABLE)
}

pub(crate) fn load(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let binding = get(c, data, "binding")?;
    let module = get(c, data, "module")?;
    let key = get(c, binding, "key")?;
    let require = get(c, module, "require")?;
    let value = c.call_rooted(require, module, &[key])?;
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("nodeEvalBuiltinCachedGet"),
        "get",
        value,
    )?;
    let setter = get(c, binding, "setter")?;
    let target = get(c, binding, "target")?;
    // Node returns the loaded value even if user code made the property
    // nonconfigurable while the initial getter was still installed.
    let defined = install_members(
        c,
        target,
        &[Member::AccessorValues {
            key: Key::Rooted(key),
            get: Some(0),
            set: Some(1),
        }],
        Attrs::CONFIGURABLE,
        &[getter, setter],
    );
    if let Err(error) = defined {
        if let Some(exception) = error.exception {
            c.release_root(exception);
        }
    }
    Ok(value)
}

pub(crate) fn cached(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    c.host_function_data()
}

pub(crate) fn replace(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let binding = c.host_function_data()?;
    let target = get(c, binding, "target")?;
    let key = get(c, binding, "key")?;
    let delete = get(c, binding, "delete")?;
    let receiver = c.undefined();
    let deleted = c.call_rooted(delete, receiver, &[target, key])?;
    if !c.truthy_rooted(deleted)? {
        let name = c.to_string(key)?;
        let error =
            c.type_error_rooted(&format!("Cannot delete property '{name}' of #<Object>"))?;
        return Err(c.throw(error));
    }
    let value = args.first().copied().unwrap_or_else(|| c.undefined());
    if !c.set_property_rooted(target, key, value, target)? {
        let name = c.to_string(key)?;
        let error = c.type_error_rooted(&format!(
            "Cannot assign to read only property '{name}' of object '#<Object>'"
        ))?;
        return Err(c.throw(error));
    }
    Ok(c.undefined())
}

const CRYPTO: &str = "crypto";

/// Whether CommonJS eval source has its `crypto` bound to `node:crypto` while
/// `globalThis.crypto` stays WebCrypto: Node binds it around source naming `crypto` as a
/// word (`/\bcrypto\b/`), and source declaring its own top-level `crypto` shadows that.
pub(crate) fn binds_crypto(source: &str) -> bool {
    let word = |character: Option<char>| {
        character.is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
    };
    let names = source.match_indices(CRYPTO).any(|(index, _)| {
        !word(source[..index].chars().next_back())
            && !word(source[index + CRYPTO.len()..].chars().next())
    });
    names && {
        let allocator = oxc_allocator::Allocator::default();
        let parsed =
            oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::cjs()).parse();
        let semantic = oxc_semantic::SemanticBuilder::new().build(&parsed.program);
        semantic
            .semantic
            .scoping()
            .get_root_binding(CRYPTO.into())
            .is_none()
    }
}

/// Binds the eval script's `crypto` to `node:crypto`, as Node's `let crypto =
/// require("node:crypto")` ahead of the eval source does.
#[cfg(quench_openssl_provider)]
pub(crate) fn bind_crypto(c: &mut Context<'_>) -> Result<(), RootedError> {
    let crypto = crate::host::shared_vm::commonjs::crypto_module(c)?;
    c.define_global_lexical_rooted(CRYPTO, crypto)
}

/// `--print`: evaluates the eval source as a Script and logs its completion value when the
/// process exits, as Node's `evalScript` does.
pub(crate) fn print(c: &mut Context<'_>, source: &str, name: &str) -> Result<(), RootedError> {
    let result = c.evaluate_script_rooted(source, name)?;
    let log = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        // A lazy global read by name: its initializer is linked with this read.
        let _ = crate::host::shared_vm::operation!("consoleGlobalInitialize");
        let console = get(c, global, "console")?;
        get(c, console, "log")
    })?;
    let data = c.array_rooted(&[log, result])?;
    let listener = c.host_function_with_data(
        crate::host::shared_vm::operation!("nodePrintEvalResult"),
        data,
    )?;
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let on = get(c, process, "on")?;
    let exit = c.string_rooted("exit");
    c.call_rooted(on, process, &[exit, listener])?;
    Ok(())
}

/// The `--print` exit listener: `log(result)`.
pub(crate) fn print_result(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let log = get(c, data, "0")?;
    let result = get(c, data, "1")?;
    let undefined = c.undefined();
    c.call_rooted(log, undefined, &[result])?;
    Ok(undefined)
}
