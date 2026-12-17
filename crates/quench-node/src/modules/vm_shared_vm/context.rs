//! Contexts of `node:vm`: `createContext`, `isContext`, and the context `runInNewContext`
//! makes. Each reads its options into a `ContextOptions`; the binding makes the context.
use super::args::{is_undefined, kind, option, options_object, validate_import_callback};
use super::*;
use crate::modules::contextify_shared_vm as contextify;
use crate::modules::js::{arg, get, node_state, Context};
use crate::modules::node_errors_shared_vm::ensure_built;
use crate::modules::util_shared_vm::{
    argument_type_error, argument_value_error, validate_boolean, validate_object, validate_string,
};
use quench_runtime::{RootId, RootedError, ValueType};

const CONTEXT_NAME_PREFIX: &str = "VM Context ";
const MICROTASK_MODE_AFTER_EVALUATE: &str = "afterEvaluate";

/// What a new context is made with.
struct ContextOptions {
    name: Option<RootId>,
    origin: RootId,
    strings: bool,
    wasm: bool,
    own_microtask_queue: bool,
    import: RootId,
}

/// `{ strings, wasm }` of a `codeGeneration` option, each true unless given.
fn code_generation(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<(bool, bool), RootedError> {
    if is_undefined(c, value) {
        return Ok((true, true));
    }
    validate_object(c, value, name)?;
    let strings = code_generation_flag(c, value, name, "strings")?;
    let wasm = code_generation_flag(c, value, name, "wasm")?;
    Ok((strings, wasm))
}

/// One `codeGeneration` flag: true unless given, validated as a boolean when given.
fn code_generation_flag(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    member: &str,
) -> Result<bool, RootedError> {
    let given = get(c, value, member)?;
    if is_undefined(c, given) {
        return Ok(true);
    }
    validate_boolean(c, given, &format!("{name}.{member}"))
}

fn microtask_mode(c: &mut Context<'_>, value: RootId, name: &str) -> Result<bool, RootedError> {
    if is_undefined(c, value) {
        return Ok(false);
    }
    if c.string_text(value)?.as_deref() == Some(MICROTASK_MODE_AFTER_EVALUATE) {
        return Ok(true);
    }
    let reason = format!("must be one of: '{MICROTASK_MODE_AFTER_EVALUATE}', undefined");
    Err(argument_value_error(c, value, name, &reason)?)
}

/// `isContext(object)`'s validation: any object, arrays and functions included.
fn validate_context_object(c: &mut Context<'_>, value: RootId) -> Result<(), RootedError> {
    ensure_built(c.is_object_rooted(value)?, || {
        argument_type_error(c, value, "object", "Object")
    })?;
    Ok(())
}

/// `sandbox` when it already is a context; any other value but `DONT_CONTEXTIFY` must be
/// an object.
fn existing_context(c: &mut Context<'_>, sandbox: RootId) -> Result<Option<RootId>, RootedError> {
    let no_contextify = constant_symbol(c, constant::DONT_CONTEXTIFY.0)?;
    if c.strict_equal_rooted(sandbox, no_contextify)? {
        return Ok(None);
    }
    validate_context_object(c, sandbox)?;
    Ok(contextify::find_record(c, sandbox)?.map(|_| sandbox))
}

/// `sandbox`, or a new object when it is undefined.
fn sandbox_or_new(c: &mut Context<'_>, sandbox: RootId) -> Result<RootId, RootedError> {
    if is_undefined(c, sandbox) {
        c.object_rooted()
    } else {
        Ok(sandbox)
    }
}

/// The name of a context created without one: `VM Context <n>`, numbered in creation order.
fn next_context_name(c: &mut Context<'_>) -> RootId {
    let index = {
        let shared = node_state(c);
        let mut shared = shared.borrow_mut();
        let index = shared.modules.vm_scripts.next_context_name;
        shared.modules.vm_scripts.next_context_name += 1;
        index
    };
    c.string_rooted(&format!("{CONTEXT_NAME_PREFIX}{index}"))
}

/// `createContext(contextObject, options)` once its options are read.
fn make_context(
    c: &mut Context<'_>,
    sandbox: RootId,
    options: ContextOptions,
) -> Result<RootId, RootedError> {
    if let Some(context) = existing_context(c, sandbox)? {
        return Ok(context);
    }
    let name = match options.name {
        Some(name) => name,
        None => next_context_name(c),
    };
    let [strings, wasm, queue] =
        [options.strings, options.wasm, options.own_microtask_queue].map(|flag| c.boolean(flag));
    let undefined = c.undefined();
    contextify::make_context(
        c,
        undefined,
        &[
            sandbox,
            name,
            options.origin,
            strings,
            wasm,
            queue,
            options.import,
        ],
    )
}

/// `vm.createContext(contextObject = {}, options = {})`.
pub(crate) fn create_context(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let sandbox = arg(c, args, 0);
    let sandbox = sandbox_or_new(c, sandbox)?;
    if let Some(context) = existing_context(c, sandbox)? {
        return Ok(context);
    }
    let options = arg(c, args, 1);
    let options = create_context_options(c, options)?;
    make_context(c, sandbox, options)
}

/// `createContext`'s options, read and validated.
fn create_context_options(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<ContextOptions, RootedError> {
    let options = options_object(c, options)?;
    let name = option(c, options, "name")?;
    let name = if is_undefined(c, name) {
        None
    } else {
        validate_string(c, name, "options.name")?;
        Some(name)
    };
    let origin = option(c, options, "origin")?;
    if !is_undefined(c, origin) {
        validate_string(c, origin, "options.origin")?;
    }
    let generation = option(c, options, "codeGeneration")?;
    let (strings, wasm) = code_generation(c, generation, "options.codeGeneration")?;
    let mode = option(c, options, "microtaskMode")?;
    let own_microtask_queue = microtask_mode(c, mode, "options.microtaskMode")?;
    let import = option(c, options, "importModuleDynamically")?;
    validate_import_callback(c, import, "options.importModuleDynamically")?;
    Ok(ContextOptions {
        name,
        origin,
        strings,
        wasm,
        own_microtask_queue,
        import,
    })
}

/// `getContextOptions(options)` applied: the context `runInNewContext` makes for `sandbox`.
pub(super) fn new_context(
    c: &mut Context<'_>,
    sandbox: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let sandbox = sandbox_or_new(c, sandbox)?;
    let options = if is_undefined(c, options) || kind(c, options) != ValueType::Object {
        None
    } else {
        Some(options)
    };
    let options = new_context_options(c, options)?;
    make_context(c, sandbox, options)
}

/// The `contextName`, `contextOrigin` and `contextCodeGeneration` options, read and validated.
fn new_context_options(
    c: &mut Context<'_>,
    options: Option<RootId>,
) -> Result<ContextOptions, RootedError> {
    let name = option(c, options, "contextName")?;
    let name = if is_undefined(c, name) {
        None
    } else {
        validate_string(c, name, "options.contextName")?;
        Some(name)
    };
    let origin = option(c, options, "contextOrigin")?;
    if !is_undefined(c, origin) {
        validate_string(c, origin, "options.contextOrigin")?;
    }
    let generation = option(c, options, "contextCodeGeneration")?;
    let (strings, wasm) = code_generation(c, generation, "options.contextCodeGeneration")?;
    let mode = option(c, options, "microtaskMode")?;
    if !is_undefined(c, mode) {
        validate_string(c, mode, "options.microtaskMode")?;
    }
    let own_microtask_queue = microtask_mode(c, mode, "options.microtaskMode")?;
    let import = c.undefined();
    Ok(ContextOptions {
        name,
        origin,
        strings,
        wasm,
        own_microtask_queue,
        import,
    })
}

/// `vm.isContext(object)`.
pub(crate) fn is_context(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let object = arg(c, args, 0);
    validate_context_object(c, object)?;
    contextify::is_context(c, receiver, args)
}
