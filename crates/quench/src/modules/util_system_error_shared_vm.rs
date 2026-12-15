//! Target libuv protocol facts shared by Node utility and host I/O errors.
use crate::modules::event_target_shared_vm::{
    install_members, Attr, Attrs, DataValue, Key, Member,
};
use crate::modules::js::{get, node_state, Context};
use crate::modules::node_errors_shared_vm::codes::Code;
use quench_runtime::{HostFunctionId, RootId, RootedError};

include!("uv_errors.rs");

pub(crate) fn system_error_number(name: &str) -> Option<i32> {
    UV_ERRORS.iter().find(|row| row.1 == name).map(|row| row.0)
}
pub(crate) fn system_error_code(number: f64) -> Option<&'static str> {
    UV_ERRORS
        .iter()
        .find(|row| f64::from(row.0) == number)
        .map(|row| row.1)
}
pub(crate) fn system_error_name(number: f64) -> String {
    system_error_code(number)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Unknown system error {number}"))
}
// libuv's UDP protocol flag, also consumed by the native datagram transport.
pub(crate) const UV_UDP_REUSEADDR: i32 = 4;

pub(crate) fn uv_binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(context, "\0binding:uv", |context| {
        let binding = context.object_rooted()?;
        let warning_state = context.null_object_rooted()?;
        let errname = context.host_function_named_with_data(
            crate::host::shared_vm::operation!("uvErrName"),
            "errname",
            warning_state,
        )?;
        let key = context.string_rooted("errname");
        install_members(
            context,
            binding,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[errname],
        )?;
        for &(code, name, _) in UV_ERRORS {
            let key = context.string_rooted(&format!("UV_{name}"));
            let value = context.number(f64::from(code));
            install_members(
                context,
                binding,
                &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::of(&[Attr::Enumerable]),
                &[value],
            )?;
        }
        method(
            context,
            binding,
            "getErrorMap",
            crate::host::shared_vm::operation!("uvGetErrorMap"),
        )?;
        method(
            context,
            binding,
            "getErrorMessage",
            crate::host::shared_vm::operation!("uvGetErrorMessage"),
        )?;
        Ok(binding)
    })
}
fn method(
    c: &mut Context<'_>,
    binding: RootId,
    name: &str,
    operation: HostFunctionId,
) -> Result<(), RootedError> {
    let function = c.host_function_named(operation, name)?;
    let key = c.string_rooted(name);
    install_members(
        c,
        binding,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[function],
    )?;
    Ok(())
}
fn number(c: &mut Context<'_>, args: &[RootId]) -> Result<f64, RootedError> {
    let missing = c.undefined();
    c.to_number(args.first().copied().unwrap_or(missing))
}
pub(crate) fn errname(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    pending_errname_warning(c)?;
    let value = number(c, args)?;
    Ok(c.string_rooted(&system_error_name(value)))
}
pub(crate) fn error_message(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = number(c, args)?;
    let message = UV_ERRORS
        .iter()
        .find(|row| f64::from(row.0) == value)
        .map(|row| row.2.to_owned())
        .unwrap_or_else(|| format!("Unknown system error {value}"));
    Ok(c.string_rooted(&message))
}
pub(crate) fn error_map(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    c.with_startup_intrinsics(|c| {
        let mut entries = Vec::with_capacity(UV_ERRORS.len());
        for &(code, name, message) in UV_ERRORS {
            let code = c.number(f64::from(code));
            let name = c.string_rooted(name);
            let message = c.string_rooted(message);
            let pair = c.array_rooted(&[name, message])?;
            entries.push(c.array_rooted(&[code, pair])?);
        }
        let entries = c.array_rooted(&entries)?;
        let global = c.global_root()?;
        let key = c.string_rooted("Map");
        let constructor = c.get_property_rooted(global, key)?;
        c.construct_rooted(constructor, constructor, &[entries])
    })
}

// The SDK uv.cc emits once per environment, before validating the error number.
fn pending_errname_warning(c: &mut Context<'_>) -> Result<(), RootedError> {
    let state = node_state(c);
    if !state.borrow().config.cli.enabled("--pending-deprecation") {
        return Ok(());
    }
    let data = c.host_function_data()?;
    let warned = get(c, data, "warned")?;
    if c.rooted_value(warned)
        .is_some_and(|value| value.as_bool() == Some(true))
    {
        return Ok(());
    }
    let key = c.string_rooted("warned");
    let yes = c.boolean(true);
    install_members(
        c,
        data,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[Attr::Writable]),
        &[yes],
    )?;
    let process = state
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let emit = get(c, process, "emitWarning")?;
    if !c.is_callable_rooted(emit)? {
        return Ok(());
    }
    let message = c.string_rooted("Directly calling process.binding('uv').errname(<val>) is being deprecated. Please make sure to use util.getSystemErrorName() instead.");
    let kind = c.string_rooted("DeprecationWarning");
    let code = c.string_rooted("DEP0119");
    c.call_rooted(emit, process, &[message, kind, code])?;
    Ok(())
}

/// The cache key of the `SystemError` class.
const SYSTEM_ERROR_CLASS: &str = "\0node/errors/SystemError";

/// `new ERR_SYSTEM_ERROR(ctx)` (Node's `SystemError`), thrown: a message naming the
/// syscall, code and message, `info` holding `ctx`, and `errno`, `syscall`, `path` and
/// `dest` reading and writing it.
pub(crate) fn system_error(c: &mut Context<'_>, ctx: RootId) -> Result<RootedError, RootedError> {
    coded_system_error(
        c,
        ctx,
        crate::modules::codes::SYSTEM_ERROR,
        "A system error occurred",
    )
}

/// A `SystemError` of Node's coded subclass `code`, its message led by `prefix`.
pub(crate) fn coded_system_error(
    c: &mut Context<'_>,
    ctx: RootId,
    code: Code,
    prefix: &str,
) -> Result<RootedError, RootedError> {
    let (message, extras) = system_error_message(c, ctx, prefix)?;
    let error = c.error_rooted(&message)?;
    let prototype = system_error_prototype(c)?;
    c.set_prototype_rooted(error, prototype)?;
    name_stack(c, error, code)?;
    let message_key = c.string_rooted("message");
    c.delete_property_rooted(error, message_key)?;
    let code = c.string_rooted(code.as_str());
    c.assign_named_property_rooted(error, "code", code)?;
    let name = c.string_rooted("SystemError");
    let key = c.string_rooted("name");
    install_members(
        c,
        error,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[name],
    )?;
    let message = c.string_rooted(&message);
    install_members(
        c,
        error,
        &[Member::Data(
            Key::Rooted(message_key),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[message],
    )?;
    let key = c.string_rooted("info");
    install_members(
        c,
        error,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[Attr::Enumerable, Attr::Configurable]),
        &[ctx],
    )?;
    for name in ["errno", "syscall"].into_iter().chain(extras) {
        define_field_accessor(c, error, ctx, name)?;
    }
    Ok(c.throw(error))
}

/// `prefix: syscall returned code (message)`, then ` path` and ` => dest` for each of those
/// fields that is set; also returns the names of those extra fields.
fn system_error_message(
    c: &mut Context<'_>,
    ctx: RootId,
    prefix: &str,
) -> Result<(String, Vec<&'static str>), RootedError> {
    let field = |c: &mut Context<'_>, name: &str| c.get_named_property_rooted(ctx, name);
    let mut message = format!("{prefix}: ");
    for (name, prefix, suffix) in [
        ("syscall", "", " returned "),
        ("code", "", " ("),
        ("message", "", ")"),
    ] {
        let value = field(c, name)?;
        message.push_str(prefix);
        message.push_str(&c.to_string(value)?);
        message.push_str(suffix);
    }
    let mut extras = Vec::new();
    for (name, separator) in [("path", " "), ("dest", " => ")] {
        let value = field(c, name)?;
        if c.rooted_value(value)
            .is_some_and(|value| !value.is_undefined())
        {
            message.push_str(separator);
            message.push_str(&c.to_string(value)?);
            extras.push(name);
        }
    }
    Ok((message, extras))
}

/// Rewrites the stack's `Error` header to `SystemError [code]`.
fn name_stack(c: &mut Context<'_>, error: RootId, code: Code) -> Result<(), RootedError> {
    let stack = c.get_named_property_rooted(error, "stack")?;
    if let Some(stack) = c.string_text(stack)? {
        let stack = c.string_rooted(&stack.replacen(
            "Error",
            &format!("SystemError [{}]", code.as_str()),
            1,
        ));
        let key = c.string_rooted("stack");
        install_members(
            c,
            error,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::HIDDEN,
            &[stack],
        )?;
    }
    Ok(())
}

/// Defines the `name` field of a system error as an accessor over its `info`.
fn define_field_accessor(
    c: &mut Context<'_>,
    error: RootId,
    ctx: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    let data = c.array_rooted(&[ctx, key])?;
    let accessor =
        c.host_function_with_data(crate::host::shared_vm::operation!("systemErrorField"), data)?;
    let descriptor = c.null_object_rooted()?;
    c.assign_named_property_rooted(descriptor, "get", accessor)?;
    c.assign_named_property_rooted(descriptor, "set", accessor)?;
    let yes = c.boolean(true);
    c.assign_named_property_rooted(descriptor, "enumerable", yes)?;
    c.assign_named_property_rooted(descriptor, "configurable", yes)?;
    c.define_property_descriptor_rooted(error, key, descriptor)?;
    Ok(())
}

/// `SystemError.prototype`: an `Error` whose `toString` names the code.
fn system_error_prototype(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let state = node_state(c);
    if let Some(prototype) = state
        .borrow()
        .apis
        .builtin_cache
        .get(SYSTEM_ERROR_CLASS)
        .copied()
    {
        return Ok(prototype);
    }
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("systemErrorConstructor"),
        "SystemError",
    )?;
    let prototype = c.get_named_property_rooted(class, "prototype")?;
    let global = c.global_root()?;
    let error = c.get_named_property_rooted(global, "Error")?;
    let error_prototype = c.get_named_property_rooted(error, "prototype")?;
    c.set_prototype_rooted(prototype, error_prototype)?;
    c.set_prototype_rooted(class, error)?;
    let code = c.string_rooted(crate::modules::codes::SYSTEM_ERROR.as_str());
    let to_string = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("nodeErrorToString"),
        "toString",
        code,
    )?;
    let key = c.string_rooted("toString");
    install_members(
        c,
        prototype,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[to_string],
    )?;
    let prototype = c.retain(prototype)?;
    state
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(SYSTEM_ERROR_CLASS.to_owned(), prototype);
    Ok(prototype)
}

/// `new SystemError()` from script: Node's class takes a key and context; script code
/// cannot reach it except through an instance's constructor.
pub(crate) fn system_error_constructor(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let _ = c;
    Ok(this)
}

/// A system error's `errno`, `syscall`, `path` or `dest` accessor over its `info`: a call
/// with a value sets the field.
pub(crate) fn system_error_field(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let ctx = c.get_named_property_rooted(data, "0")?;
    let key = c.get_named_property_rooted(data, "1")?;
    match args.first() {
        Some(&value) => {
            c.set_property_rooted(ctx, key, value, ctx)?;
            Ok(c.undefined())
        }
        None => c.get_property_rooted(ctx, key),
    }
}
