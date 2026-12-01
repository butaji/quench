//! Each builtin's builder: the host operation a builtin's module loads through (`builtin!`).

use super::*;

/// `assert`.
pub(crate) fn assert(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::assert_shared_vm::module(context)
}

/// `assert/strict`.
pub(crate) fn assert_strict(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::assert_shared_vm::strict_module(context)
}

/// `path`.
pub(crate) fn path(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::path_shared_vm::module(context)
}

/// `path/posix`.
pub(crate) fn path_posix(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::path_shared_vm::posix(context)
}

/// `path/win32`.
pub(crate) fn path_win32(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::path_shared_vm::win32(context)
}

/// `async_hooks`.
pub(crate) fn async_hooks(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::async_hooks_shared_vm::module(context)
}

/// `internal/async_hooks`.
pub(crate) fn internal_async_hooks(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::domain_trampoline::internal_hooks(context)
}

/// `diagnostics_channel`.
pub(crate) fn diagnostics_channel(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::diagnostics_channel_shared_vm::module(context)
}

/// `internal/dgram`.
pub(crate) fn internal_dgram(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::dgram_shared_vm::internal_module(context)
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

/// `internal/options`.
pub(crate) fn internal_options(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::cli_options_shared_vm::internal::module(context)
}

/// `_http_agent`.
pub(crate) fn http_agent(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_shared_vm::internal_module(context, "_http_agent")
}

/// `_http_client`.
pub(crate) fn http_client(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_shared_vm::internal_module(context, "_http_client")
}

/// `_http_incoming`.
pub(crate) fn http_incoming(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_shared_vm::internal_module(context, "_http_incoming")
}

/// `_http_outgoing`.
pub(crate) fn http_outgoing(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_shared_vm::internal_module(context, "_http_outgoing")
}

/// `_http_server`.
pub(crate) fn http_server(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_shared_vm::internal_module(context, "_http_server")
}

/// `_tls_common`.
pub(crate) fn tls_common(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = node_state(context)
        .borrow()
        .process_module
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
        .process_module
        .ok_or_else(|| RootedError::host("shared process module is not initialized"))?;
    crate::modules::tls_shared_vm::deprecated_internal_module(context, process, "_tls_wrap")
}

/// `internal/crypto/keys`.
#[cfg(quench_openssl_provider)]
pub(crate) fn internal_crypto_keys(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::crypto_node::keys::internal_module(context)
}

/// `internal/source_map/source_map_cache`.
pub(crate) fn internal_source_map_cache(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::source_map_shared_vm::cache_module(context)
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
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventTarget API missing"))?;
    let operation = get(context, data, "abortSignal")?;
    set(context, module, "abortSignal", operation)?;
    let util = util_module(context)?;
    let aborted = get(context, util, "aborted")?;
    set(context, module, "aborted", aborted)?;
    Ok(module)
}

/// `internal/process/task_queues`.
pub(crate) fn internal_task_queues(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    task_queues_module(context)
}

/// `internal/streams/readable`.
pub(crate) fn internal_streams_readable(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/readable")
}

/// `internal/streams/writable`.
pub(crate) fn internal_streams_writable(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/writable")
}

/// `internal/streams/duplex`.
pub(crate) fn internal_streams_duplex(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/duplex")
}

/// `internal/streams/transform`.
pub(crate) fn internal_streams_transform(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/transform")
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

/// `internal/streams/legacy`.
pub(crate) fn internal_streams_legacy(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/legacy")
}

/// `internal/streams/state`.
pub(crate) fn internal_streams_state(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/state")
}

/// `internal/streams/utils`.
pub(crate) fn internal_streams_utils(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/utils")
}

/// `internal/streams/destroy`.
pub(crate) fn internal_streams_destroy(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/destroy")
}

/// `internal/streams/pipeline`.
pub(crate) fn internal_streams_pipeline(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/pipeline")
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

/// `internal/net`.
pub(crate) fn internal_net(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::net_internal_shared_vm::module(context)
}

/// `_http_common`.
pub(crate) fn http_common(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_common_shared_vm::module(context)
}

/// `punycode`.
pub(crate) fn punycode(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::punycode_shared_vm::module(context)
}

/// `readline/promises`.
pub(crate) fn readline_promises(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::readline_shared_vm::promises_module(context)
}

/// `constants`.
pub(crate) fn constants(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    constants_module(context)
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

/// `sqlite`.
pub(crate) fn sqlite(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::sqlite_shared_vm::module(context)
}

/// `node:test/reporters`.
pub(crate) fn node_test_reporters(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::test_runner::reporters::module(context)
}

/// `_stream_wrap`.
pub(crate) fn stream_wrap(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_wrap_shared_vm::module(context)
}

/// `fs`.
pub(crate) fn fs(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::fs_shared_vm::module(context)
}

/// `internal/url`.
pub(crate) fn internal_url(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::url_shared_vm::internal_module(context)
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

/// `net`.
pub(crate) fn net(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::net_shared_vm::module(context)
}

/// `http`.
pub(crate) fn http(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http_shared_vm::build_module(context)
}

/// `os`.
pub(crate) fn os(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::os_shared_vm::module(context)
}

/// `buffer`.
pub(crate) fn buffer(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::buffer_shared_vm::module(context)
}

/// `stream`.
pub(crate) fn stream(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::module(context)
}

/// `stream/promises`.
pub(crate) fn stream_promises(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::stream_shared_vm::promises(context)
}

/// `stream/web`.
pub(crate) fn web_streams(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::webstreams_shared_vm::module(context)
}

/// `string_decoder`.
pub(crate) fn string_decoder(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::string_decoder_shared_vm::module(context)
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

/// `timers/promises`.
pub(crate) fn timers_promises(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::timers_shared_vm::promises_module(context)
}

/// `internal/timers`.
pub(crate) fn internal_timers(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::timers_shared_vm::internal_module(context)
}

/// `node:test`.
pub(crate) fn node_test(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::test_runner::module(context)
}

/// `vm`.
pub(crate) fn vm(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::vm_shared_vm::module(context)
}

/// `worker_threads`.
pub(crate) fn worker_threads(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::worker_shared_vm::module(context)
}

/// `url`.
pub(crate) fn url(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::url_shared_vm::module(context)
}

/// `querystring`.
pub(crate) fn querystring(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::querystring_shared_vm::module(context)
}

/// `readline`.
pub(crate) fn readline(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::readline_shared_vm::module(context)
}

/// `stream/consumers`.
pub(crate) fn stream_consumers(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::web_stream_consumers_shared_vm::module(context)
}

/// `events`.
pub(crate) fn events(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::events_shared_vm::module(context)
}

/// `console`.
pub(crate) fn console(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::console_shared_vm::module(context)
}

/// `tty`.
pub(crate) fn tty(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::tty_shared_vm::module(context)
}

/// `dns`.
pub(crate) fn dns(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::dns_module_shared_vm::module(context)
}

/// `dgram`.
pub(crate) fn dgram(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::dgram_shared_vm::module(context)
}

/// `perf_hooks`.
pub(crate) fn perf_hooks(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::perf_hooks::module(context)
}

/// `zlib`.
pub(crate) fn zlib(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::zlib_shared_vm::module(context)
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

/// `domain`.
pub(crate) fn domain(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::domain_shared_vm::module(context)
}

/// `tls`.
pub(crate) fn tls(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::tls_shared_vm::build_module(context)
}

/// `v8`.
pub(crate) fn v8(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::v8_shared_vm::module(context)
}

/// `module`.
pub(crate) fn module(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::module_shared_vm::module(context)
}

/// `util`.
pub(crate) fn util(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::module(context)
}

/// `sys`.
pub(crate) fn sys(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_module_shared_vm::sys_module(context)
}

/// `child_process`.
pub(crate) fn child_process(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::child_process_shared_vm::module(context)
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

/// `https`.
pub(crate) fn https(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::https_shared_vm::module(context)
}

/// `trace_events`.
pub(crate) fn trace_events(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::trace_shared_vm::module(context)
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

/// `internalBinding/cares_wrap`.
pub(crate) fn cares_binding(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::cares_binding::module(context)
}

/// `http2`.
pub(crate) fn http2(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http2_shared_vm::build_module(context)
}

/// `internalBinding/http2`.
pub(crate) fn http2_binding(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::http2_shared_vm::binding(context)
}

/// `cluster`.
pub(crate) fn cluster(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::cluster::module(context)
}

/// `repl`.
pub(crate) fn repl(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::repl::module(context)
}

/// `sea`.
pub(crate) fn sea(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::sea_shared_vm::module(context)
}
