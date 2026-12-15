//! Builtin modules: which module a specifier names, how each is cached, and the host loads that build them.

use super::*;

#[derive(Clone, Copy)]
pub(super) enum BuiltinModule {
    Internal(&'static str),
    Process,
    Assert,
    AssertStrict,
    Path,
    PathPosix,
    PathWin32,
    Fs,
    FsPromises,
    Net,
    Http,
    Os,
    Buffer,
    Stream,
    StreamPromises,
    WebStreams,
    StringDecoder,
    WorkerThreads,
    Util,
    /// `sys`, the deprecated alias of `util`.
    Sys,
    UtilTypes,
    Timers,
    TimersPromises,
    NodeTest,
    NodeTestReporters,
    ChildProcess,
    InternalChildProcess,
    Url,
    Querystring,
    Readline,
    StreamConsumers,
    Events,
    Console,
    Tty,
    Crypto,
    Domain,
    Tls,
    V8,
    Module,
    AsyncHooks,
    DiagnosticsChannel,
    Dns,
    Dgram,
    InternalDgram,
    InternalUrl,
    InternalTimers,
    InternalBlockList,
    InternalSocketAddress,
    Https,
    Http2,
    DnsPromises,
    Vm,
    Inspector,
    Repl,
    Sea,
    Sqlite,
    Cluster,
    Wasi,
    TraceEvents,
    PerfHooks,
    Zlib,
}

impl BuiltinModule {
    /// The module a specifier names: a listed name, or `node:` plus a public builtin's name
    /// (`module_shared_vm::BUILTIN_MODULES`), so no public module is listed twice.
    fn from_specifier(specifier: &str) -> Option<Self> {
        let listed = |name: &str| {
            BUILTIN_SPECIFIERS
                .iter()
                .find_map(|(listed, module)| (*listed == name).then_some(*module))
        };
        listed(specifier).or_else(|| {
            let name = specifier.strip_prefix("node:")?;
            crate::modules::module_shared_vm::BUILTIN_MODULES
                .contains(&name)
                .then(|| listed(name))
                .flatten()
        })
    }

    /// The builder key of a builtin with no shared cache entry (`uncached_builtin`), as
    /// `specifier` names it.
    pub(super) fn uncached_key(self, specifier: &str) -> Option<&'static str> {
        match self {
            Self::AsyncHooks => Some(async_hooks_key(specifier)),
            Self::Internal(..)
            | Self::Process
            | Self::Assert
            | Self::AssertStrict
            | Self::Path
            | Self::PathPosix
            | Self::PathWin32
            | Self::Fs
            | Self::FsPromises
            | Self::Net
            | Self::Http
            | Self::Os
            | Self::Buffer
            | Self::Stream
            | Self::StreamPromises
            | Self::WebStreams
            | Self::StringDecoder
            | Self::WorkerThreads
            | Self::Util
            | Self::Sys
            | Self::UtilTypes
            | Self::Timers
            | Self::TimersPromises
            | Self::NodeTest
            | Self::NodeTestReporters
            | Self::ChildProcess
            | Self::InternalChildProcess
            | Self::Url
            | Self::Querystring
            | Self::Readline
            | Self::StreamConsumers
            | Self::Events
            | Self::Console
            | Self::Tty
            | Self::Crypto
            | Self::Domain
            | Self::Tls
            | Self::V8
            | Self::Module
            | Self::DiagnosticsChannel
            | Self::Dns
            | Self::Dgram
            | Self::InternalDgram
            | Self::InternalUrl
            | Self::InternalTimers
            | Self::InternalBlockList
            | Self::InternalSocketAddress
            | Self::Https
            | Self::Http2
            | Self::DnsPromises
            | Self::Vm
            | Self::Inspector
            | Self::Repl
            | Self::Sea
            | Self::Sqlite
            | Self::Cluster
            | Self::Wasi
            | Self::TraceEvents
            | Self::PerfHooks
            | Self::Zlib => uncached_fixed_key(self),
        }
    }

    fn cache_key(self) -> Option<&'static str> {
        match self {
            Self::Internal(name) => Some(name),
            Self::Process
            | Self::Assert
            | Self::AssertStrict
            | Self::Path
            | Self::PathPosix
            | Self::PathWin32
            | Self::Fs
            | Self::FsPromises
            | Self::Net
            | Self::Http
            | Self::Os
            | Self::Buffer
            | Self::Stream
            | Self::StreamPromises
            | Self::WebStreams
            | Self::StringDecoder
            | Self::WorkerThreads
            | Self::Util
            | Self::Sys
            | Self::UtilTypes
            | Self::Timers
            | Self::TimersPromises
            | Self::NodeTest
            | Self::NodeTestReporters
            | Self::ChildProcess
            | Self::InternalChildProcess
            | Self::Url
            | Self::Querystring
            | Self::Readline
            | Self::StreamConsumers
            | Self::Events
            | Self::Console
            | Self::Tty
            | Self::Crypto
            | Self::Domain
            | Self::Tls
            | Self::V8
            | Self::Module
            | Self::AsyncHooks
            | Self::DiagnosticsChannel
            | Self::Dns
            | Self::Dgram
            | Self::InternalDgram
            | Self::InternalUrl
            | Self::InternalTimers
            | Self::InternalBlockList
            | Self::InternalSocketAddress
            | Self::Https
            | Self::Http2
            | Self::DnsPromises
            | Self::Vm
            | Self::Inspector
            | Self::Repl
            | Self::Sea
            | Self::Sqlite
            | Self::Cluster
            | Self::Wasi
            | Self::TraceEvents
            | Self::PerfHooks
            | Self::Zlib => io_cache_key(self)
                .or_else(|| text_and_timer_cache_key(self))
                .or_else(|| test_and_child_cache_key(self))
                .or_else(|| runtime_cache_key(self))
                .or_else(|| server_cache_key(self))
                .or_else(|| trace_cache_key(self)),
        }
    }
}

/// The cache key of a file, stream or buffer builtin.
fn io_cache_key(module: BuiltinModule) -> Option<&'static str> {
    Some(match module {
        BuiltinModule::Fs => "fs",
        BuiltinModule::FsPromises => "fs/promises",
        BuiltinModule::Net => "net",
        BuiltinModule::Http => "http",
        BuiltinModule::Os => "os",
        BuiltinModule::Buffer => "buffer",
        BuiltinModule::Stream => "stream",
        BuiltinModule::StreamPromises => "stream/promises",
        BuiltinModule::WebStreams => "stream/web",
        BuiltinModule::Internal(..)
        | BuiltinModule::Process
        | BuiltinModule::Assert
        | BuiltinModule::AssertStrict
        | BuiltinModule::Path
        | BuiltinModule::PathPosix
        | BuiltinModule::PathWin32
        | BuiltinModule::StringDecoder
        | BuiltinModule::WorkerThreads
        | BuiltinModule::Util
        | BuiltinModule::Sys
        | BuiltinModule::UtilTypes
        | BuiltinModule::Timers
        | BuiltinModule::TimersPromises
        | BuiltinModule::NodeTest
        | BuiltinModule::NodeTestReporters
        | BuiltinModule::ChildProcess
        | BuiltinModule::InternalChildProcess
        | BuiltinModule::Url
        | BuiltinModule::Querystring
        | BuiltinModule::Readline
        | BuiltinModule::StreamConsumers
        | BuiltinModule::Events
        | BuiltinModule::Console
        | BuiltinModule::Tty
        | BuiltinModule::Crypto
        | BuiltinModule::Domain
        | BuiltinModule::Tls
        | BuiltinModule::V8
        | BuiltinModule::Module
        | BuiltinModule::AsyncHooks
        | BuiltinModule::DiagnosticsChannel
        | BuiltinModule::Dns
        | BuiltinModule::Dgram
        | BuiltinModule::InternalDgram
        | BuiltinModule::InternalUrl
        | BuiltinModule::InternalTimers
        | BuiltinModule::InternalBlockList
        | BuiltinModule::InternalSocketAddress
        | BuiltinModule::Https
        | BuiltinModule::Http2
        | BuiltinModule::DnsPromises
        | BuiltinModule::Vm
        | BuiltinModule::Inspector
        | BuiltinModule::Repl
        | BuiltinModule::Sea
        | BuiltinModule::Sqlite
        | BuiltinModule::Cluster
        | BuiltinModule::Wasi
        | BuiltinModule::TraceEvents
        | BuiltinModule::PerfHooks
        | BuiltinModule::Zlib => return None,
    })
}

/// The cache key of a text, utility or timer builtin.
fn text_and_timer_cache_key(module: BuiltinModule) -> Option<&'static str> {
    Some(match module {
        BuiltinModule::StringDecoder => "string_decoder",
        BuiltinModule::WorkerThreads => "worker_threads",
        BuiltinModule::Util => "util",
        BuiltinModule::Sys => "sys",
        BuiltinModule::UtilTypes => "util/types",
        BuiltinModule::Timers => "timers",
        BuiltinModule::InternalTimers => "internal/timers",
        BuiltinModule::TimersPromises => "timers/promises",
        BuiltinModule::NodeTest => "node:test",
        BuiltinModule::Internal(..)
        | BuiltinModule::Process
        | BuiltinModule::Assert
        | BuiltinModule::AssertStrict
        | BuiltinModule::Path
        | BuiltinModule::PathPosix
        | BuiltinModule::PathWin32
        | BuiltinModule::Fs
        | BuiltinModule::FsPromises
        | BuiltinModule::Net
        | BuiltinModule::Http
        | BuiltinModule::Os
        | BuiltinModule::Buffer
        | BuiltinModule::Stream
        | BuiltinModule::StreamPromises
        | BuiltinModule::WebStreams
        | BuiltinModule::NodeTestReporters
        | BuiltinModule::ChildProcess
        | BuiltinModule::InternalChildProcess
        | BuiltinModule::Url
        | BuiltinModule::Querystring
        | BuiltinModule::Readline
        | BuiltinModule::StreamConsumers
        | BuiltinModule::Events
        | BuiltinModule::Console
        | BuiltinModule::Tty
        | BuiltinModule::Crypto
        | BuiltinModule::Domain
        | BuiltinModule::Tls
        | BuiltinModule::V8
        | BuiltinModule::Module
        | BuiltinModule::AsyncHooks
        | BuiltinModule::DiagnosticsChannel
        | BuiltinModule::Dns
        | BuiltinModule::Dgram
        | BuiltinModule::InternalDgram
        | BuiltinModule::InternalUrl
        | BuiltinModule::InternalBlockList
        | BuiltinModule::InternalSocketAddress
        | BuiltinModule::Https
        | BuiltinModule::Http2
        | BuiltinModule::DnsPromises
        | BuiltinModule::Vm
        | BuiltinModule::Inspector
        | BuiltinModule::Repl
        | BuiltinModule::Sea
        | BuiltinModule::Sqlite
        | BuiltinModule::Cluster
        | BuiltinModule::Wasi
        | BuiltinModule::TraceEvents
        | BuiltinModule::PerfHooks
        | BuiltinModule::Zlib => return None,
    })
}

/// The cache key of a test, child process or URL or stream-consumer builtin.
fn test_and_child_cache_key(module: BuiltinModule) -> Option<&'static str> {
    Some(match module {
        BuiltinModule::NodeTestReporters => "node:test/reporters",
        BuiltinModule::ChildProcess => "child_process",
        BuiltinModule::InternalChildProcess => "internal/child_process",
        BuiltinModule::Url => "url",
        BuiltinModule::Querystring => "querystring",
        BuiltinModule::Readline => "readline",
        BuiltinModule::StreamConsumers => "stream/consumers",
        BuiltinModule::Events => "events",
        BuiltinModule::Console => "console",
        BuiltinModule::Internal(..)
        | BuiltinModule::Process
        | BuiltinModule::Assert
        | BuiltinModule::AssertStrict
        | BuiltinModule::Path
        | BuiltinModule::PathPosix
        | BuiltinModule::PathWin32
        | BuiltinModule::Fs
        | BuiltinModule::FsPromises
        | BuiltinModule::Net
        | BuiltinModule::Http
        | BuiltinModule::Os
        | BuiltinModule::Buffer
        | BuiltinModule::Stream
        | BuiltinModule::StreamPromises
        | BuiltinModule::WebStreams
        | BuiltinModule::StringDecoder
        | BuiltinModule::WorkerThreads
        | BuiltinModule::Util
        | BuiltinModule::Sys
        | BuiltinModule::UtilTypes
        | BuiltinModule::Timers
        | BuiltinModule::TimersPromises
        | BuiltinModule::NodeTest
        | BuiltinModule::Tty
        | BuiltinModule::Crypto
        | BuiltinModule::Domain
        | BuiltinModule::Tls
        | BuiltinModule::V8
        | BuiltinModule::Module
        | BuiltinModule::AsyncHooks
        | BuiltinModule::DiagnosticsChannel
        | BuiltinModule::Dns
        | BuiltinModule::Dgram
        | BuiltinModule::InternalDgram
        | BuiltinModule::InternalUrl
        | BuiltinModule::InternalTimers
        | BuiltinModule::InternalBlockList
        | BuiltinModule::InternalSocketAddress
        | BuiltinModule::Https
        | BuiltinModule::Http2
        | BuiltinModule::DnsPromises
        | BuiltinModule::Vm
        | BuiltinModule::Inspector
        | BuiltinModule::Repl
        | BuiltinModule::Sea
        | BuiltinModule::Sqlite
        | BuiltinModule::Cluster
        | BuiltinModule::Wasi
        | BuiltinModule::TraceEvents
        | BuiltinModule::PerfHooks
        | BuiltinModule::Zlib => return None,
    })
}

/// The cache key of a runtime, TLS or name-resolution builtin.
fn runtime_cache_key(module: BuiltinModule) -> Option<&'static str> {
    Some(match module {
        BuiltinModule::Tty => "tty",
        BuiltinModule::Crypto => "crypto",
        BuiltinModule::Domain => "domain",
        BuiltinModule::Tls => "tls",
        BuiltinModule::V8 => "v8",
        BuiltinModule::Module => "module",
        BuiltinModule::Dns => "dns",
        BuiltinModule::Dgram => "dgram",
        BuiltinModule::Https => "https",
        BuiltinModule::Internal(..)
        | BuiltinModule::Process
        | BuiltinModule::Assert
        | BuiltinModule::AssertStrict
        | BuiltinModule::Path
        | BuiltinModule::PathPosix
        | BuiltinModule::PathWin32
        | BuiltinModule::Fs
        | BuiltinModule::FsPromises
        | BuiltinModule::Net
        | BuiltinModule::Http
        | BuiltinModule::Os
        | BuiltinModule::Buffer
        | BuiltinModule::Stream
        | BuiltinModule::StreamPromises
        | BuiltinModule::WebStreams
        | BuiltinModule::StringDecoder
        | BuiltinModule::WorkerThreads
        | BuiltinModule::Util
        | BuiltinModule::Sys
        | BuiltinModule::UtilTypes
        | BuiltinModule::Timers
        | BuiltinModule::TimersPromises
        | BuiltinModule::NodeTest
        | BuiltinModule::NodeTestReporters
        | BuiltinModule::ChildProcess
        | BuiltinModule::InternalChildProcess
        | BuiltinModule::Url
        | BuiltinModule::Querystring
        | BuiltinModule::Readline
        | BuiltinModule::StreamConsumers
        | BuiltinModule::Events
        | BuiltinModule::Console
        | BuiltinModule::AsyncHooks
        | BuiltinModule::DiagnosticsChannel
        | BuiltinModule::InternalDgram
        | BuiltinModule::InternalUrl
        | BuiltinModule::InternalTimers
        | BuiltinModule::InternalBlockList
        | BuiltinModule::InternalSocketAddress
        | BuiltinModule::Http2
        | BuiltinModule::DnsPromises
        | BuiltinModule::Vm
        | BuiltinModule::Inspector
        | BuiltinModule::Repl
        | BuiltinModule::Sea
        | BuiltinModule::Sqlite
        | BuiltinModule::Cluster
        | BuiltinModule::Wasi
        | BuiltinModule::TraceEvents
        | BuiltinModule::PerfHooks
        | BuiltinModule::Zlib => return None,
    })
}

/// The cache key of an HTTP/2, server or sandbox builtin.
fn server_cache_key(module: BuiltinModule) -> Option<&'static str> {
    Some(match module {
        BuiltinModule::Http2 => "http2",
        BuiltinModule::DnsPromises => "dns/promises",
        BuiltinModule::Vm => "vm",
        BuiltinModule::Inspector => "inspector",
        BuiltinModule::Repl => "repl",
        BuiltinModule::Sea => "sea",
        BuiltinModule::Sqlite => "sqlite",
        BuiltinModule::Cluster => "cluster",
        BuiltinModule::Wasi => "wasi",
        BuiltinModule::Internal(..)
        | BuiltinModule::Process
        | BuiltinModule::Assert
        | BuiltinModule::AssertStrict
        | BuiltinModule::Path
        | BuiltinModule::PathPosix
        | BuiltinModule::PathWin32
        | BuiltinModule::Fs
        | BuiltinModule::FsPromises
        | BuiltinModule::Net
        | BuiltinModule::Http
        | BuiltinModule::Os
        | BuiltinModule::Buffer
        | BuiltinModule::Stream
        | BuiltinModule::StreamPromises
        | BuiltinModule::WebStreams
        | BuiltinModule::StringDecoder
        | BuiltinModule::WorkerThreads
        | BuiltinModule::Util
        | BuiltinModule::Sys
        | BuiltinModule::UtilTypes
        | BuiltinModule::Timers
        | BuiltinModule::TimersPromises
        | BuiltinModule::NodeTest
        | BuiltinModule::NodeTestReporters
        | BuiltinModule::ChildProcess
        | BuiltinModule::InternalChildProcess
        | BuiltinModule::Url
        | BuiltinModule::Querystring
        | BuiltinModule::Readline
        | BuiltinModule::StreamConsumers
        | BuiltinModule::Events
        | BuiltinModule::Console
        | BuiltinModule::Tty
        | BuiltinModule::Crypto
        | BuiltinModule::Domain
        | BuiltinModule::Tls
        | BuiltinModule::V8
        | BuiltinModule::Module
        | BuiltinModule::AsyncHooks
        | BuiltinModule::DiagnosticsChannel
        | BuiltinModule::Dns
        | BuiltinModule::Dgram
        | BuiltinModule::InternalDgram
        | BuiltinModule::InternalUrl
        | BuiltinModule::InternalTimers
        | BuiltinModule::InternalBlockList
        | BuiltinModule::InternalSocketAddress
        | BuiltinModule::Https
        | BuiltinModule::TraceEvents
        | BuiltinModule::PerfHooks
        | BuiltinModule::Zlib => return None,
    })
}

/// The cache key of a tracing, performance or compression builtin.
fn trace_cache_key(module: BuiltinModule) -> Option<&'static str> {
    Some(match module {
        BuiltinModule::TraceEvents => "trace_events",
        BuiltinModule::PerfHooks => "perf_hooks",
        BuiltinModule::Zlib => "zlib",
        BuiltinModule::InternalUrl => "internal/url",
        BuiltinModule::Internal(..)
        | BuiltinModule::Process
        | BuiltinModule::Assert
        | BuiltinModule::AssertStrict
        | BuiltinModule::Path
        | BuiltinModule::PathPosix
        | BuiltinModule::PathWin32
        | BuiltinModule::Fs
        | BuiltinModule::FsPromises
        | BuiltinModule::Net
        | BuiltinModule::Http
        | BuiltinModule::Os
        | BuiltinModule::Buffer
        | BuiltinModule::Stream
        | BuiltinModule::StreamPromises
        | BuiltinModule::WebStreams
        | BuiltinModule::StringDecoder
        | BuiltinModule::WorkerThreads
        | BuiltinModule::Util
        | BuiltinModule::Sys
        | BuiltinModule::UtilTypes
        | BuiltinModule::Timers
        | BuiltinModule::TimersPromises
        | BuiltinModule::NodeTest
        | BuiltinModule::NodeTestReporters
        | BuiltinModule::ChildProcess
        | BuiltinModule::InternalChildProcess
        | BuiltinModule::Url
        | BuiltinModule::Querystring
        | BuiltinModule::Readline
        | BuiltinModule::StreamConsumers
        | BuiltinModule::Events
        | BuiltinModule::Console
        | BuiltinModule::Tty
        | BuiltinModule::Crypto
        | BuiltinModule::Domain
        | BuiltinModule::Tls
        | BuiltinModule::V8
        | BuiltinModule::Module
        | BuiltinModule::AsyncHooks
        | BuiltinModule::DiagnosticsChannel
        | BuiltinModule::Dns
        | BuiltinModule::Dgram
        | BuiltinModule::InternalDgram
        | BuiltinModule::InternalTimers
        | BuiltinModule::InternalBlockList
        | BuiltinModule::InternalSocketAddress
        | BuiltinModule::Https
        | BuiltinModule::Http2
        | BuiltinModule::DnsPromises
        | BuiltinModule::Vm
        | BuiltinModule::Inspector
        | BuiltinModule::Repl
        | BuiltinModule::Sea
        | BuiltinModule::Sqlite
        | BuiltinModule::Cluster
        | BuiltinModule::Wasi => return None,
    })
}

/// Whether scripts can require Node's internal modules (`--expose-internals`).
/// The key of the async hooks builtin: its internal module when `specifier` names that one.
pub(super) fn async_hooks_key(specifier: &str) -> &'static str {
    if specifier.trim_start_matches("node:") == "internal/async_hooks" {
        "internal/async_hooks"
    } else {
        "async_hooks"
    }
}

/// The key of a builtin whose key does not depend on its specifier, `None` for one that is cached.
pub(super) fn uncached_fixed_key(module: BuiltinModule) -> Option<&'static str> {
    Some(match module {
        BuiltinModule::Assert => "assert",
        BuiltinModule::AssertStrict => "assert/strict",
        BuiltinModule::Path => "path",
        BuiltinModule::PathPosix => "path/posix",
        BuiltinModule::PathWin32 => "path/win32",
        BuiltinModule::DiagnosticsChannel => "diagnostics_channel",
        BuiltinModule::InternalDgram => "internal/dgram",
        BuiltinModule::InternalBlockList => "internal/blocklist",
        BuiltinModule::InternalSocketAddress => "internal/socketaddress",
        BuiltinModule::Internal(..)
        | BuiltinModule::Process
        | BuiltinModule::Fs
        | BuiltinModule::FsPromises
        | BuiltinModule::Net
        | BuiltinModule::Http
        | BuiltinModule::Os
        | BuiltinModule::Buffer
        | BuiltinModule::Stream
        | BuiltinModule::StreamPromises
        | BuiltinModule::WebStreams
        | BuiltinModule::StringDecoder
        | BuiltinModule::WorkerThreads
        | BuiltinModule::Util
        | BuiltinModule::Sys
        | BuiltinModule::UtilTypes
        | BuiltinModule::Timers
        | BuiltinModule::TimersPromises
        | BuiltinModule::NodeTest
        | BuiltinModule::NodeTestReporters
        | BuiltinModule::ChildProcess
        | BuiltinModule::InternalChildProcess
        | BuiltinModule::Url
        | BuiltinModule::Querystring
        | BuiltinModule::Readline
        | BuiltinModule::StreamConsumers
        | BuiltinModule::Events
        | BuiltinModule::Console
        | BuiltinModule::Tty
        | BuiltinModule::Crypto
        | BuiltinModule::Domain
        | BuiltinModule::Tls
        | BuiltinModule::V8
        | BuiltinModule::Module
        | BuiltinModule::AsyncHooks
        | BuiltinModule::Dns
        | BuiltinModule::Dgram
        | BuiltinModule::InternalUrl
        | BuiltinModule::InternalTimers
        | BuiltinModule::Https
        | BuiltinModule::Http2
        | BuiltinModule::DnsPromises
        | BuiltinModule::Vm
        | BuiltinModule::Inspector
        | BuiltinModule::Repl
        | BuiltinModule::Sea
        | BuiltinModule::Sqlite
        | BuiltinModule::Cluster
        | BuiltinModule::Wasi
        | BuiltinModule::TraceEvents
        | BuiltinModule::PerfHooks
        | BuiltinModule::Zlib => return None,
    })
}

pub(super) fn internals_exposed(context: &mut Context<'_>) -> bool {
    node_state(context)
        .borrow()
        .config
        .cli
        .enabled("--expose-internals")
}

pub(super) fn requested_builtin(
    context: &mut Context<'_>,
    specifier: &str,
) -> Option<BuiltinModule> {
    let builtin = BuiltinModule::from_specifier(specifier)?;
    if matches!(
        builtin,
        BuiltinModule::InternalTimers | BuiltinModule::Internal("internal/options")
    ) && !internals_exposed(context)
    {
        None
    } else {
        Some(builtin)
    }
}

pub(crate) fn is_builtin_specifier(specifier: &str) -> bool {
    BuiltinModule::from_specifier(specifier).is_some()
}

pub(super) fn builtin_cache_key(builtin: BuiltinModule) -> Result<String, RootedError> {
    let canonical = builtin
        .cache_key()
        .ok_or_else(|| RootedError::host("builtin module has no canonical cache key"))?;
    Ok(format!("\0builtin:{canonical}"))
}

/// Rebind process-dependent state without loading an otherwise unused module.
pub(in crate::host::shared_vm) fn refresh_module_paths(
    context: &mut Context<'_>,
) -> Result<(), RootedError> {
    let key = builtin_cache_key(BuiltinModule::Module)?;
    let module = node_state(context)
        .borrow()
        .apis
        .builtin_cache
        .get(&key)
        .copied();
    if let Some(module) = module {
        crate::modules::module_shared_vm::install_global_paths(context, module)?;
    }
    Ok(())
}

/// The builtin `key` names (its `BuiltinModule::cache_key`), built on first use by host
/// operation `builtin:KEY`, which the naming code marks (`shared_vm::MarkedOperation`).
macro_rules! builtin {
    ($context:expr, $key:literal) => {
        $crate::host::shared_vm::commonjs::keyed_builtin(
            $context,
            $key,
            $crate::host::shared_vm::operation!(concat!("builtin:", $key)),
        )
    };
}
pub(crate) use builtin;

/// A builtin named only as the code runs (`require`, a lazy global's module): an image keeps
/// the builders of the builtins its program names (`aot::cli`), so its builder is found by name.
pub(super) fn cached_builtin(
    context: &mut Context<'_>,
    builtin: BuiltinModule,
) -> Result<RootId, RootedError> {
    let key = builtin
        .cache_key()
        .ok_or_else(|| RootedError::host("builtin module has no canonical cache key"))?;
    let operation = builtin_operation(key)
        .ok_or_else(|| RootedError::host(format!("node:{key} has no builder")))?;
    keyed_builtin(context, key, operation)
}

/// The builtin `key` (a module with no shared cache entry: it keeps its own, or makes a fresh
/// object) built by its builder operation, so `require` links only the builders a program reaches.
pub(super) fn uncached_builtin(
    context: &mut Context<'_>,
    key: &str,
) -> Result<RootId, RootedError> {
    let operation = builtin_operation(key)
        .ok_or_else(|| RootedError::host(format!("node:{key} has no builder")))?;
    let build = node_host(context)
        .capabilities
        .callback(operation.0 as usize);
    let undefined = context.undefined();
    build(context, undefined, &[])
}

/// The host operation that builds the builtin `key` names, if any.
pub(crate) fn builtin_operation(key: &str) -> Option<quench_runtime::HostFunctionId> {
    named_operation(&format!("builtin:{key}"))
}

/// The name operation `id` is registered as.
pub(crate) fn operation_name(id: u32) -> &'static str {
    super::super::catalog::OPERATION_DESCRIPTORS
        .get(id as usize)
        .map_or("", |descriptor| descriptor.name)
}

/// The builder operations of every internal binding (`binding:NAME`).
pub(crate) fn binding_operations() -> impl Iterator<Item = quench_runtime::HostFunctionId> {
    super::super::catalog::OPERATION_DESCRIPTORS
        .iter()
        .enumerate()
        .filter(|(_, descriptor)| descriptor.name.starts_with("binding:"))
        .map(|(index, _)| quench_runtime::HostFunctionId(index as u32))
}

/// The host operation registered as `name`, found as the code runs: a call through it links
/// nothing, so the image keeps it only where something marks it.
pub(crate) fn named_operation(name: &str) -> Option<quench_runtime::HostFunctionId> {
    let descriptors = super::super::catalog::OPERATION_DESCRIPTORS;
    let order = &super::super::operation_index::NAME_ORDER;
    let first = order.partition_point(|&index| descriptors[index as usize].name < name);
    let &index = order.get(first)?;
    (descriptors[index as usize].name == name).then_some(quench_runtime::HostFunctionId(index))
}

/// The builder operation of the builtin `specifier` names, if any (`aot::cli` keeps it).
pub(crate) fn builtin_operation_of(specifier: &str) -> Option<quench_runtime::HostFunctionId> {
    let module = BuiltinModule::from_specifier(specifier)?;
    module
        .cache_key()
        .or_else(|| module.uncached_key(specifier))
        .and_then(builtin_operation)
}

/// The builtin `key` when the image links its builder, else `None`: named without marking its
/// builder, for a start that only a program naming the builtin can reach.
pub(super) fn linked_builtin(
    context: &mut Context<'_>,
    key: &str,
) -> Result<Option<RootId>, RootedError> {
    let Some(operation) = builtin_operation(key) else {
        return Ok(None);
    };
    if node_host(context).capabilities.operations[operation.0 as usize].is_none() {
        return Ok(None);
    }
    keyed_builtin(context, key, operation).map(Some)
}

pub(crate) fn keyed_builtin(
    context: &mut Context<'_>,
    key: &str,
    operation: quench_runtime::HostFunctionId,
) -> Result<RootId, RootedError> {
    // Source-owned CommonJS modules keep their live exports on the module record.
    // Reentrant requires must observe module.exports reassignment during loading,
    // rather than a second cache retaining an earlier partial export object.
    let key = format!("\0builtin:{key}");
    let roots = node_state(context);
    if let Some(module) = roots.borrow().apis.builtin_cache.get(&key).copied() {
        return Ok(module);
    }

    let build = node_host(context)
        .capabilities
        .callback(operation.0 as usize);
    let module = host_load(|| {
        HOST_LOADS.with(|loads| loads.compiled.set(true));
        context.with_startup_intrinsics(|context| {
            let undefined = context.undefined();
            build(context, undefined, &[])
        })
    })?;
    let retained = context.retain(module)?;
    let previous = roots.borrow_mut().apis.builtin_cache.insert(key, retained);
    if let Some(previous) = previous {
        context.release_root(previous);
    }
    Ok(module)
}

/// One lifetime owner for native binding objects shared by configured libraries.
pub(crate) fn cached_native_binding(
    context: &mut Context<'_>,
    key: &'static str,
    build: impl FnOnce(&mut Context<'_>) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    if let Some(value) = shared.borrow().apis.builtin_cache.get(key).copied() {
        return Ok(value);
    }
    let value = build(context)?;
    let retained = context.retain(value)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(key.to_owned(), retained);
    Ok(value)
}

/// Node's internal `require(id)` of a builtin, or `ERR_UNKNOWN_BUILTIN_MODULE`.
pub(crate) fn builtin_require(context: &mut Context<'_>, id: &str) -> Result<RootId, RootedError> {
    if let Some(builtin) = BuiltinModule::from_specifier(id) {
        return cached_builtin(context, builtin);
    }
    let error = context.error_rooted(&format!("No such built-in module: {id}"))?;
    crate::modules::node_errors_shared_vm::decorate_error(
        context,
        error,
        crate::modules::codes::UNKNOWN_BUILTIN_MODULE,
    )?;
    Err(context.throw(error))
}

/// Runs a load of host code: a library module or a builtin the host builds. A load on first
/// use compiles after the entry's compilation released the pages compiling touches; they are
/// released again once the outermost load ends, if any load inside it compiled, at most once
/// per `LOAD_RELEASE_INTERVAL` (`release_read_only_pages_after_load`).
pub(super) fn host_load<T>(load: impl FnOnce() -> T) -> T {
    HOST_LOADS.with(|loads| loads.depth.set(loads.depth.get() + 1));
    let result = load();
    let compiled = HOST_LOADS.with(|loads| {
        loads.depth.set(loads.depth.get() - 1);
        loads.depth.get() == 0 && loads.compiled.replace(false)
    });
    if compiled {
        crate::host::resident_pages::release_read_only_pages_after_load();
    }
    result
}

/// Host loads in progress, and whether one compiled since the last release.
pub(super) struct HostLoads {
    depth: std::cell::Cell<u32>,
    compiled: std::cell::Cell<bool>,
}

thread_local! {
    static HOST_LOADS: HostLoads = const {
        HostLoads { depth: std::cell::Cell::new(0), compiled: std::cell::Cell::new(false) }
    };
}
