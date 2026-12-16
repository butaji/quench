//! Each builtin's builder: the host operation a builtin's module loads through (`builtin!`).

use super::*;

/// The builders whose module is one call, `$module(context)` (or with the literal argument):
/// each keeps its doc comment and attributes.
macro_rules! module_builders {
    ($($(#[$attr:meta])* $name:ident => $module:path $(, $arg:literal)?;)*) => {
        $(
            $(#[$attr])*
            pub(crate) fn $name(
                context: &mut Context<'_>,
                _: RootId,
                _: &[RootId],
            ) -> Result<RootId, RootedError> {
                $module(context $(, $arg)?)
            }
        )*
    };
}

module_builders! {
    /// `assert`.
    assert => crate::modules::assert_shared_vm::module;
    /// `assert/strict`.
    assert_strict => crate::modules::assert_shared_vm::strict_module;
    /// `path`.
    path => crate::modules::path_shared_vm::module;
    /// `path/posix`.
    path_posix => crate::modules::path_shared_vm::posix;
    /// `path/win32`.
    path_win32 => crate::modules::path_shared_vm::win32;
    /// `async_hooks`.
    async_hooks => crate::modules::async_hooks_shared_vm::module;
    /// `internal/async_hooks`.
    internal_async_hooks => crate::modules::domain_trampoline::internal_hooks;
    /// `diagnostics_channel`.
    diagnostics_channel => crate::modules::diagnostics_channel_shared_vm::module;
    /// `internal/dgram`.
    internal_dgram => crate::modules::dgram_shared_vm::internal_module;
    /// `internal/options`.
    internal_options => crate::modules::cli_options_shared_vm::internal::module;
    /// `_http_agent`.
    http_agent => crate::modules::http_shared_vm::internal_module, "_http_agent";
    /// `_http_client`.
    http_client => crate::modules::http_shared_vm::internal_module, "_http_client";
    /// `_http_incoming`.
    http_incoming => crate::modules::http_shared_vm::internal_module, "_http_incoming";
    /// `_http_outgoing`.
    http_outgoing => crate::modules::http_shared_vm::internal_module, "_http_outgoing";
    /// `_http_server`.
    http_server => crate::modules::http_shared_vm::internal_module, "_http_server";
    /// `internal/crypto/keys`.
    #[cfg(quench_openssl_provider)]
    internal_crypto_keys => crate::modules::crypto_node::keys::internal_module;
    /// `internal/source_map/source_map_cache`.
    internal_source_map_cache => crate::modules::source_map_shared_vm::cache_module;
    /// `internal/process/task_queues`.
    internal_task_queues => task_queues_module;
    /// `internal/streams/readable`.
    internal_streams_readable => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/readable";
    /// `internal/streams/writable`.
    internal_streams_writable => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/writable";
    /// `internal/streams/duplex`.
    internal_streams_duplex => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/duplex";
    /// `internal/streams/transform`.
    internal_streams_transform => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/transform";
    /// `internal/streams/legacy`.
    internal_streams_legacy => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/legacy";
    /// `internal/streams/state`.
    internal_streams_state => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/state";
    /// `internal/streams/utils`.
    internal_streams_utils => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/utils";
    /// `internal/streams/destroy`.
    internal_streams_destroy => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/destroy";
    /// `internal/streams/pipeline`.
    internal_streams_pipeline => crate::modules::stream_shared_vm::internal_streams_module, "internal/streams/pipeline";
    /// `internal/net`.
    internal_net => crate::modules::net_internal_shared_vm::module;
    /// `_http_common`.
    http_common => crate::modules::http_common_shared_vm::module;
    /// `punycode`.
    punycode => crate::modules::punycode_shared_vm::module;
    /// `readline/promises`.
    readline_promises => crate::modules::readline_shared_vm::promises_module;
    /// `constants`.
    constants => constants_module;
    /// `sqlite`.
    sqlite => crate::modules::sqlite_shared_vm::module;
    /// `node:test/reporters`.
    node_test_reporters => crate::modules::test_runner::reporters::module;
    /// `_stream_wrap`.
    stream_wrap => crate::modules::stream_wrap_shared_vm::module;
    /// `fs`.
    fs => crate::modules::fs_shared_vm::module;
    /// `internal/url`.
    internal_url => crate::modules::url_shared_vm::internal_module;
    /// `net`.
    net => crate::modules::net_shared_vm::module;
    /// `http`.
    http => crate::modules::http_shared_vm::build_module;
    /// `os`.
    os => crate::modules::os_shared_vm::module;
    /// `buffer`.
    buffer => crate::modules::buffer_shared_vm::module;
    /// `stream`.
    stream => crate::modules::stream_shared_vm::module;
    /// `stream/promises`.
    stream_promises => crate::modules::stream_shared_vm::promises;
    /// `stream/web`.
    web_streams => crate::modules::webstreams_shared_vm::module;
    /// `string_decoder`.
    string_decoder => crate::modules::string_decoder_shared_vm::module;
    /// `timers/promises`.
    timers_promises => crate::modules::timers_shared_vm::promises_module;
    /// `internal/timers`.
    internal_timers => crate::modules::timers_shared_vm::internal_module;
    /// `node:test`.
    node_test => crate::modules::test_runner::module;
    /// `vm`.
    vm => crate::modules::vm_shared_vm::module;
    /// `worker_threads`.
    worker_threads => crate::modules::worker_shared_vm::module;
    /// `url`.
    url => crate::modules::url_shared_vm::module;
    /// `querystring`.
    querystring => crate::modules::querystring_shared_vm::module;
    /// `readline`.
    readline => crate::modules::readline_shared_vm::module;
    /// `stream/consumers`.
    stream_consumers => crate::modules::web_stream_consumers_shared_vm::module;
    /// `events`.
    events => crate::modules::events_shared_vm::module;
    /// `console`.
    console => crate::modules::console_shared_vm::module;
    /// `tty`.
    tty => crate::modules::tty_shared_vm::module;
    /// `dns`.
    dns => crate::modules::dns_module_shared_vm::module;
    /// `dgram`.
    dgram => crate::modules::dgram_shared_vm::module;
    /// `perf_hooks`.
    perf_hooks => crate::modules::perf_hooks::module;
    /// `zlib`.
    zlib => crate::modules::zlib_shared_vm::module;
    /// `domain`.
    domain => crate::modules::domain_shared_vm::module;
    /// `tls`.
    tls => crate::modules::tls_shared_vm::build_module;
    /// `v8`.
    v8 => crate::modules::v8_shared_vm::module;
    /// `module`.
    module => crate::modules::module_shared_vm::module;
    /// `util`.
    util => crate::modules::util_shared_vm::module;
    /// `sys`.
    sys => crate::modules::util_module_shared_vm::sys_module;
    /// `child_process`.
    child_process => crate::modules::child_process_shared_vm::module;
    /// `https`.
    https => crate::modules::https_shared_vm::module;
    /// `trace_events`.
    trace_events => crate::modules::trace_shared_vm::module;
    /// `internalBinding/cares_wrap`.
    cares_binding => crate::modules::cares_binding::module;
    /// `http2`.
    http2 => crate::modules::http2_shared_vm::build_module;
    /// `internalBinding/http2`.
    http2_binding => crate::modules::http2_shared_vm::binding;
    /// `cluster`.
    cluster => crate::modules::cluster::module;
    /// `repl`.
    repl => crate::modules::repl::module;
    /// `sea`.
    sea => crate::modules::sea_shared_vm::module;
}

/// `internal/blocklist`: a fresh object holding the `BlockList` class.
pub(crate) fn internal_blocklist(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let (constructor, _) = crate::modules::net_block_list::classes(context)?;
    set(context, module, "BlockList", constructor)?;
    Ok(module)
}

/// `internal/socketaddress`: a fresh object holding the `SocketAddress` class.
pub(crate) fn internal_socketaddress(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let (_, constructor) = crate::modules::net_block_list::classes(context)?;
    set(context, module, "SocketAddress", constructor)?;
    Ok(module)
}

/// `_tls_common`.
pub(crate) fn tls_common(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("shared process module is not initialized"))?;
    crate::modules::tls_shared_vm::deprecated_internal_module(context, process, "_tls_common")
}

/// `_tls_wrap`.
pub(crate) fn tls_wrap(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("shared process module is not initialized"))?;
    crate::modules::tls_shared_vm::deprecated_internal_module(context, process, "_tls_wrap")
}

/// `internal/worker/io`.
pub(crate) fn internal_worker_io(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let module = native_global_namespace(context, &["MessageChannel", "MessagePort"])?;
    // Node exposes this protocol enum to internal consumers. Keep the
    // native MessagePort implementation while supplying the exact
    // message tags used by the Worker bootstrap/control channel.
    let message_types = context.object_rooted()?;
    for (name, value) in [
        ("UP_AND_RUNNING", "upAndRunning"),
        ("COULD_NOT_SERIALIZE_ERROR", "couldNotSerializeError"),
        ("ERROR_MESSAGE", "errorMessage"),
        ("STDIO_PAYLOAD", "stdioPayload"),
        ("STDIO_WANTS_MORE_DATA", "stdioWantsMoreData"),
        ("LOAD_SCRIPT", "loadScript"),
    ] {
        let value = context.string_rooted(value);
        set(context, message_types, name, value)?;
    }
    set(context, module, "messageTypes", message_types)?;
    Ok(module)
}

/// `internal/worker`.
pub(crate) fn internal_worker(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let threads = builtin!(context, "worker_threads")?;
    let module = context.object_rooted()?;
    for name in [
        "isMainThread",
        "isInternalThread",
        "threadId",
        "threadName",
        "resourceLimits",
    ] {
        let value = get(context, threads, name)?;
        set(context, module, name, value)?;
    }
    // Only the main thread owns process-wide state (Node's `ownsProcessState`).
    let main = get(context, threads, "isMainThread")?;
    set(context, module, "ownsProcessState", main)?;
    Ok(module)
}

/// `internal/abort_controller`.
pub(crate) fn internal_abort_controller(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let module = native_global_namespace(context, &["AbortController", "AbortSignal"])?;
    let data = node_state(context)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventTarget API missing"))?;
    let operation = get(context, data, "abortSignal")?;
    set(context, module, "abortSignal", operation)?;
    let util = util_module(context)?;
    let aborted = get(context, util, "aborted")?;
    set(context, module, "aborted", aborted)?;
    Ok(module)
}

/// `internal/streams/passthrough`.
pub(crate) fn internal_streams_passthrough(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(
        context,
        "internal/streams/passthrough",
    )
}

/// `internal/streams/end-of-stream`.
pub(crate) fn internal_streams_end_of_stream(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(
        context,
        "internal/streams/end-of-stream",
    )
}

/// `internal/streams/add-abort-signal`.
pub(crate) fn internal_streams_add_abort_signal(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(
        context,
        "internal/streams/add-abort-signal",
    )
}

/// `inspector/promises`.
pub(crate) fn inspector_promises(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.object_rooted()
}

/// `inspector`.
pub(crate) fn inspector(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.object_rooted()
}

/// `wasi`.
pub(crate) fn wasi(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    context.object_rooted()
}

/// `util/types`.
pub(crate) fn util_types(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    // lib/util/types.js re-exports internal/util/types, the object `util.types` names.
    let util = crate::modules::util_shared_vm::module(context)?;
    get(context, util, "types")
}

/// `fs/promises`.
pub(crate) fn fs_promises(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let fs = builtin!(context, "fs")?;
    get(context, fs, "promises")
}

/// `timers`.
pub(crate) fn timers(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let promises = builtin!(context, "timers/promises")?;
    crate::modules::timers_shared_vm::timers_module(context, promises)
}

/// `crypto`.
pub(crate) fn crypto(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(quench_openssl_provider)]
    let module = crate::modules::crypto_node::exports::module(context);
    #[cfg(not(quench_openssl_provider))]
    let module = Err(RootedError::host("node:crypto requires OpenSSL 3"));
    module
}

/// `internal/child_process`.
pub(crate) fn internal_child_process(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let public = builtin!(context, "child_process")?;
    let module = context.object_rooted()?;
    for name in ["ChildProcess", "spawnSync"] {
        let value = get(context, public, name)?;
        set(context, module, name, value)?;
    }
    Ok(module)
}

/// `dns/promises`.
pub(crate) fn dns_promises(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let dns = dns_module(context)?;
    get(context, dns, "promises")
}
