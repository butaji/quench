//! The builtins a specifier names, each under its bare name, with the module that loads it.

use super::*;

/// Each loadable builtin under its bare name (internal modules included); a public builtin's
/// `node:` form is derived (`from_specifier`), so only `node:`-only modules carry the prefix here.
pub(super) const BUILTIN_SPECIFIERS: &[(&str, BuiltinModule)] = &[
    // Node's legacy stream entry points export the class their internal module exports.
    (
        "_stream_duplex",
        BuiltinModule::Internal("internal/streams/duplex"),
    ),
    (
        "_stream_passthrough",
        BuiltinModule::Internal("internal/streams/passthrough"),
    ),
    (
        "_stream_readable",
        BuiltinModule::Internal("internal/streams/readable"),
    ),
    (
        "_stream_transform",
        BuiltinModule::Internal("internal/streams/transform"),
    ),
    ("_stream_wrap", BuiltinModule::Internal("_stream_wrap")),
    (
        "_stream_writable",
        BuiltinModule::Internal("internal/streams/writable"),
    ),
    (
        "internal/options",
        BuiltinModule::Internal("internal/options"),
    ),
    (
        "node:internal/options",
        BuiltinModule::Internal("internal/options"),
    ),
    (
        "internal/source_map/source_map_cache",
        BuiltinModule::Internal("internal/source_map/source_map_cache"),
    ),
    (
        "internal/histogram",
        BuiltinModule::Internal("internal/histogram"),
    ),
    (
        "internal/process/task_queues",
        BuiltinModule::Internal("internal/process/task_queues"),
    ),
    (
        "internal/crypto/keys",
        BuiltinModule::Internal("internal/crypto/keys"),
    ),
    (
        "internal/abort_controller",
        BuiltinModule::Internal("internal/abort_controller"),
    ),
    (
        "internal/worker/io",
        BuiltinModule::Internal("internal/worker/io"),
    ),
    (
        "internal/worker",
        BuiltinModule::Internal("internal/worker"),
    ),
    (
        "internal/streams/readable",
        BuiltinModule::Internal("internal/streams/readable"),
    ),
    (
        "internal/streams/writable",
        BuiltinModule::Internal("internal/streams/writable"),
    ),
    (
        "internal/streams/duplex",
        BuiltinModule::Internal("internal/streams/duplex"),
    ),
    (
        "internal/streams/transform",
        BuiltinModule::Internal("internal/streams/transform"),
    ),
    (
        "internal/streams/passthrough",
        BuiltinModule::Internal("internal/streams/passthrough"),
    ),
    (
        "internal/streams/end-of-stream",
        BuiltinModule::Internal("internal/streams/end-of-stream"),
    ),
    (
        "internal/streams/legacy",
        BuiltinModule::Internal("internal/streams/legacy"),
    ),
    (
        "internal/streams/state",
        BuiltinModule::Internal("internal/streams/state"),
    ),
    (
        "internal/streams/utils",
        BuiltinModule::Internal("internal/streams/utils"),
    ),
    (
        "internal/streams/destroy",
        BuiltinModule::Internal("internal/streams/destroy"),
    ),
    (
        "internal/streams/pipeline",
        BuiltinModule::Internal("internal/streams/pipeline"),
    ),
    (
        "internal/streams/add-abort-signal",
        BuiltinModule::Internal("internal/streams/add-abort-signal"),
    ),
    ("internal/net", BuiltinModule::Internal("internal/net")),
    ("constants", BuiltinModule::Internal("constants")),
    ("dns/promises", BuiltinModule::DnsPromises),
    (
        "inspector/promises",
        BuiltinModule::Internal("inspector/promises"),
    ),
    ("punycode", BuiltinModule::Internal("punycode")),
    (
        "readline/promises",
        BuiltinModule::Internal("readline/promises"),
    ),
    ("_http_agent", BuiltinModule::Internal("_http_agent")),
    ("_http_client", BuiltinModule::Internal("_http_client")),
    ("_http_common", BuiltinModule::Internal("_http_common")),
    ("_http_incoming", BuiltinModule::Internal("_http_incoming")),
    ("_http_outgoing", BuiltinModule::Internal("_http_outgoing")),
    ("_http_server", BuiltinModule::Internal("_http_server")),
    ("_tls_common", BuiltinModule::Internal("_tls_common")),
    ("_tls_wrap", BuiltinModule::Internal("_tls_wrap")),
    ("process", BuiltinModule::Process),
    ("assert", BuiltinModule::Assert),
    ("assert/strict", BuiltinModule::AssertStrict),
    ("path", BuiltinModule::Path),
    ("path/posix", BuiltinModule::PathPosix),
    ("path/win32", BuiltinModule::PathWin32),
    ("fs", BuiltinModule::Fs),
    ("fs/promises", BuiltinModule::FsPromises),
    ("net", BuiltinModule::Net),
    ("http", BuiltinModule::Http),
    ("os", BuiltinModule::Os),
    ("buffer", BuiltinModule::Buffer),
    ("stream", BuiltinModule::Stream),
    ("stream/promises", BuiltinModule::StreamPromises),
    ("stream/web", BuiltinModule::WebStreams),
    ("stream/consumers", BuiltinModule::StreamConsumers),
    ("timers", BuiltinModule::Timers),
    ("internal/timers", BuiltinModule::InternalTimers),
    ("timers/promises", BuiltinModule::TimersPromises),
    ("node:test", BuiltinModule::NodeTest),
    ("node:test/reporters", BuiltinModule::NodeTestReporters),
    ("string_decoder", BuiltinModule::StringDecoder),
    ("worker_threads", BuiltinModule::WorkerThreads),
    ("util", BuiltinModule::Util),
    // Node keeps the deprecated `sys` specifier as an alias of `util`.
    ("sys", BuiltinModule::Sys),
    ("util/types", BuiltinModule::UtilTypes),
    ("child_process", BuiltinModule::ChildProcess),
    ("url", BuiltinModule::Url),
    ("querystring", BuiltinModule::Querystring),
    ("readline", BuiltinModule::Readline),
    ("events", BuiltinModule::Events),
    ("console", BuiltinModule::Console),
    ("tty", BuiltinModule::Tty),
    ("crypto", BuiltinModule::Crypto),
    ("domain", BuiltinModule::Domain),
    ("tls", BuiltinModule::Tls),
    ("v8", BuiltinModule::V8),
    ("module", BuiltinModule::Module),
    ("async_hooks", BuiltinModule::AsyncHooks),
    ("internal/async_hooks", BuiltinModule::AsyncHooks),
    (
        "internal/child_process",
        BuiltinModule::InternalChildProcess,
    ),
    ("diagnostics_channel", BuiltinModule::DiagnosticsChannel),
    ("dns", BuiltinModule::Dns),
    ("dgram", BuiltinModule::Dgram),
    ("internal/dgram", BuiltinModule::InternalDgram),
    ("internal/url", BuiltinModule::InternalUrl),
    ("internal/blocklist", BuiltinModule::InternalBlockList),
    (
        "internal/socketaddress",
        BuiltinModule::InternalSocketAddress,
    ),
    ("https", BuiltinModule::Https),
    ("http2", BuiltinModule::Http2),
    ("vm", BuiltinModule::Vm),
    ("inspector", BuiltinModule::Inspector),
    ("repl", BuiltinModule::Repl),
    ("node:sea", BuiltinModule::Sea),
    ("node:sqlite", BuiltinModule::Sqlite),
    ("cluster", BuiltinModule::Cluster),
    ("wasi", BuiltinModule::Wasi),
    ("trace_events", BuiltinModule::TraceEvents),
    ("perf_hooks", BuiltinModule::PerfHooks),
    ("zlib", BuiltinModule::Zlib),
];
