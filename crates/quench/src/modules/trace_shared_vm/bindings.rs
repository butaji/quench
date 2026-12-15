//! The internal bindings `internalBinding` names: one builder per binding, each a native object
//! of its operations, and the table that resolves a binding's name to its builder.

use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

pub(crate) fn internal_binding(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let absent = context.undefined();
    let name = context.to_string(args.first().copied().unwrap_or(absent))?;
    let key = format!("\0binding:{name}");
    let shared = node_state(context);
    if let Some(value) = shared.borrow().apis.builtin_cache.get(&key).copied() {
        return Ok(value);
    }
    let binding = build_internal_binding(context, &name)?;
    if !shared.borrow().apis.builtin_cache.contains_key(&key) {
        let retained = context.retain(binding)?;
        shared.borrow_mut().apis.builtin_cache.insert(key, retained);
    }
    Ok(binding)
}

/// The builder operation of the internal binding `name`, if any (`binding:NAME`): a binding is
/// found by name, and an image links the builders of the bindings its program names
/// (`aot::cli`).
pub(crate) fn binding_operation(name: &str) -> Option<quench_runtime::HostFunctionId> {
    crate::host::shared_vm::commonjs::named_operation(&format!("binding:{name}"))
}

pub(super) fn build_internal_binding(
    context: &mut NativeContext<'_>,
    name: &str,
) -> Result<RootId, RootedError> {
    let built = match binding_operation(name) {
        Some(operation) => crate::host::shared_vm::call_linked(context, operation, &[])?,
        None => None,
    };
    match built {
        Some(binding) => Ok(binding),
        None => Err(throw_plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::INVALID_MODULE,
            &format!("No such binding: {name}"),
        )),
    }
}

/// The `os` binding.
#[cfg(unix)]
pub(crate) fn binding_os(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::os_binding_shared_vm::os_binding(context)
}

/// The `credentials` binding.
/// Node's `lib/os.js` reads `getTempDir` from this binding at load time.
#[cfg(unix)]
pub(crate) fn binding_credentials(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::os_binding_shared_vm::credentials_binding(context)
}

/// The `fs` binding.
pub(crate) fn binding_fs(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::fs_directory_shared_vm::binding(context)
}

/// The `errors` binding.
pub(crate) fn binding_errors(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::node_errors_shared_vm::binding(context)
}

/// The `report` binding.
pub(crate) fn binding_report(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::report_configuration_shared_vm::binding(context)
}

/// The `process_methods` binding.
#[cfg(unix)]
pub(crate) fn binding_process_methods(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::process_metrics_shared_vm::binding(context)
}

/// The `modules` binding.
pub(crate) fn binding_modules(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        context,
        "\0binding:modules",
        module_protocol_binding,
    )
}

/// The `stream_wrap` binding.
pub(crate) fn binding_stream_wrap(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_binding::binding(context)
}

/// The `tty_wrap` binding.
pub(crate) fn binding_tty_wrap(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    tty_binding(context)
}

/// The `udp_wrap` binding.
pub(crate) fn binding_udp_wrap(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::udp_binding::binding(context)
}

/// The `pipe_wrap` binding.
pub(crate) fn binding_pipe_wrap(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::pipe_binding::binding(context)
}

/// The `tcp_wrap` binding.
pub(crate) fn binding_tcp_wrap(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::tcp_binding::binding(context)
}

/// The `contextify` binding.
pub(crate) fn binding_contextify(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::contextify_shared_vm::binding(context)
}

/// The `types` binding.
pub(crate) fn binding_types(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::types_binding(context)
}

/// The `messaging` binding.
pub(crate) fn binding_messaging(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::messaging_binding_shared_vm::binding(context)
}

/// The `crypto_keys` binding.
pub(crate) fn binding_crypto_keys(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::crypto_key_shared_vm::binding(context)
}

/// The `util` binding.
pub(crate) fn binding_util(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::key_binding(context)
}

/// The `options` binding.
pub(crate) fn binding_options(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::cli_options_shared_vm::binding(context)
}

/// The `string_decoder` binding.
pub(crate) fn binding_string_decoder(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::string_decoder_shared_vm::binding(context)
}

/// The `zlib` binding.
pub(crate) fn binding_zlib(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::zlib_native_shared_vm::binding(context)
}

/// The `serdes` binding.
pub(crate) fn binding_serdes(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::serdes_shared_vm::binding(context)
}

/// The `ipc_serdes` binding.
pub(crate) fn binding_ipc_serdes(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::ipc_serdes_shared_vm::binding(context)
}

/// The `v8` binding.
pub(crate) fn binding_v8(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::v8_shared_vm::binding(context)
}

/// The `heap_utils` binding.
pub(crate) fn binding_heap_utils(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::v8_shared_vm::heap_utils_binding(context)
}

/// The `internal_only_v8` binding.
pub(crate) fn binding_internal_only_v8(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::v8_shared_vm::internal_only_binding(context)
}

/// The `encoding_binding` binding.
pub(crate) fn binding_encoding_binding(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::encoding_binding_shared_vm::binding(context)
}

/// The `icu` binding.
#[cfg(quench_icu)]
pub(crate) fn binding_icu(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::icu_binding_shared_vm::binding(context)
}

/// The `config` binding.
pub(crate) fn binding_config(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    let has_intl = context.boolean(cfg!(quench_icu));
    put(context, binding, "hasIntl", has_intl)?;
    Ok(binding)
}

/// The `symbols` binding.
pub(crate) fn binding_symbols(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::symbols_binding(context)
}

/// The `cares_wrap` binding.
pub(crate) fn binding_cares_wrap(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cares_binding(context)
}

/// The `http_parser` binding.
pub(crate) fn binding_http_parser(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_common_shared_vm::module(context)
}

/// The `http2` binding.
pub(crate) fn binding_http2(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::http2_binding(context)
}

/// The `buffer` binding.
pub(crate) fn binding_buffer(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::buffer_binding_shared_vm::binding(context)
}

/// The `url` binding.
pub(crate) fn binding_url(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::url_binding_shared_vm::binding(context)
}

/// The `blob` binding.
pub(crate) fn binding_blob(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::blob_binding_shared_vm::binding(context)
}

/// The `crypto` binding.
pub(crate) fn binding_crypto(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::tls_shared_vm::facade::binding(context)
}

/// The `timers` binding.
pub(crate) fn binding_timers(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::timers_shared_vm::binding(context)
}

/// The `performance` binding.
pub(crate) fn binding_performance(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::performance_binding_shared_vm::binding(context)
}

/// The `uv` binding.
pub(crate) fn binding_uv(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_system_error_shared_vm::uv_binding(context)
}

/// The `fs_event_wrap` binding.
pub(crate) fn binding_fs_event_wrap(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::fs_watch_shared_vm::event_binding(context)
}

/// The `trace_events` binding.
pub(crate) fn binding_trace_events(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    for (name, operation) in [
        (
            "getCategoryEnabledBuffer",
            crate::host::shared_vm::operation!("traceCategoryBuffer"),
        ),
        ("trace", crate::host::shared_vm::operation!("traceRecord")),
        (
            "isTraceCategoryEnabled",
            crate::host::shared_vm::operation!("traceCategoryEnabled"),
        ),
        (
            "getEnabledCategories",
            crate::host::shared_vm::operation!("traceGetEnabledCategories"),
        ),
    ] {
        let function = context.host_function(operation)?;
        put(context, binding, name, function)?;
    }
    let perfetto = context.boolean(false);
    put(context, binding, "usePerfetto", perfetto)?;
    Ok(binding)
}
