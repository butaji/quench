//! The bindings that are not builders of the operation table: `constants`, the `tty_wrap`
//! handle and the module protocol binding.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The `constants` binding.
pub(crate) fn binding_constants(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    let fs = crate::modules::fs_shared_vm::fs_constants(context)?;
    put(context, binding, "fs", fs)?;
    #[cfg(unix)]
    {
        let os = crate::modules::os_binding_shared_vm::constants(context)?;
        put(context, binding, "os", os)?;
    }
    let zlib = crate::modules::zlib_constants::constants(context)?;
    put(context, binding, "zlib", zlib)?;
    let crypto = crate::modules::crypto_constants::binding(context)?;
    put(context, binding, "crypto", crypto)?;
    let trace = context.object_rooted()?;
    for (name, code) in [
        ("TRACE_EVENT_PHASE_BEGIN", b'B'),
        ("TRACE_EVENT_PHASE_END", b'E'),
        ("TRACE_EVENT_PHASE_INSTANT", b'I'),
        ("TRACE_EVENT_PHASE_NESTABLE_ASYNC_BEGIN", b'b'),
        ("TRACE_EVENT_PHASE_NESTABLE_ASYNC_END", b'e'),
        ("TRACE_EVENT_PHASE_NESTABLE_ASYNC_INSTANT", b'n'),
        ("TRACE_EVENT_PHASE_COUNTER", b'C'),
    ] {
        let code = context.number(f64::from(code));
        put(context, trace, name, code)?;
    }
    put(context, binding, "trace", trace)?;
    Ok(binding)
}

/// `tty_wrap`'s handle members: (name, operation, length).
const TTY_METHODS: [(&str, MarkedOperation, f64); 2] = [
    (
        "getWindowSize",
        marked_operation!("ttyWrapGetWindowSize"),
        1.0,
    ),
    ("setRawMode", marked_operation!("ttyWrapSetRawMode"), 1.0),
];

/// The status libuv's tty calls report: success.
pub(super) const UV_OK: f64 = 0.0;

/// Node's `tty_wrap` binding: `isTTY(fd)` as the `tty` module answers it, and a `TTY` handle
/// with no terminal of its own, whose window has no size and whose mode changes succeed.
pub(super) fn tty_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    let is_tty =
        context.host_function_named(crate::host::shared_vm::operation!("ttyIsatty"), "isTTY")?;
    put(context, binding, "isTTY", is_tty)?;
    let class = context.host_constructor_named(
        crate::host::shared_vm::operation!("ttyWrapConstructor"),
        "TTY",
    )?;
    let prototype = get(context, class, "prototype")?;
    for (name, operation, length) in TTY_METHODS {
        let function = context.host_function_named(operation.id(), name)?;
        let length = context.number(length);
        install_members(
            context,
            function,
            &[Member::Data(Key::Name("length"), DataValue::Capture(0))],
            Attrs::CONFIGURABLE,
            &[length],
        )?;
        let install_key = context.string_rooted(name);
        install_members(
            context,
            prototype,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::HIDDEN,
            &[function],
        )?;
    }
    put(context, binding, "TTY", class)?;
    Ok(binding)
}

pub(crate) fn tty_wrap_constructor(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.undefined())
}

pub(crate) fn tty_wrap_set_raw_mode(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.number(UV_OK))
}

pub(super) fn required_string(
    context: &mut NativeContext<'_>,
    value: RootId,
    description: &str,
) -> Result<String, RootedError> {
    if let Some(text) = context.string_text(value)? {
        return Ok(text);
    }
    let error =
        context.type_error_rooted(&format!("Trace event {description} must be a string."))?;
    Err(context.throw(error))
}

pub(super) fn int32(
    context: &mut NativeContext<'_>,
    value: RootId,
    description: &str,
) -> Result<i32, RootedError> {
    if context
        .rooted_value(value)
        .and_then(|v| v.as_number())
        .is_none()
    {
        let error =
            context.type_error_rooted(&format!("Trace event {description} must be a number."))?;
        return Err(context.throw(error));
    }
    let zero = context.number(0.0);
    let converted = context.bitwise_or_rooted(value, zero)?;
    Ok(context
        .rooted_value(converted)
        .and_then(|v| v.as_number())
        .unwrap_or(0.0) as i32)
}

pub(super) fn module_protocol_binding(
    context: &mut NativeContext<'_>,
) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    let statuses = crate::modules::node_protocol_constants::COMPILE_CACHE_STATUS
        .iter()
        .map(|status| context.string_rooted(status))
        .collect::<Vec<_>>();
    let statuses = context.array_rooted(&statuses)?;
    put(context, binding, "compileCacheStatus", statuses)?;
    let types = context.null_object_rooted()?;
    for &(name, value) in crate::modules::node_protocol_constants::CACHED_CODE_TYPES {
        let value = context.number(f64::from(value));
        put(context, types, name, value)?;
    }
    put(context, binding, "cachedCodeTypes", types)?;
    Ok(binding)
}
