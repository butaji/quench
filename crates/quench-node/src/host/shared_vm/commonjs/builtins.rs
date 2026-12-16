//! Builtin modules: which module a specifier names, how each is cached, and the host loads that build them.

use super::*;

/// How a builtin is kept: under a shared cache key, built fresh under its own key, built fresh
/// under the key its specifier names it by, or neither cached nor keyed.
#[derive(Clone, Copy)]
enum Keying {
    Shared(&'static str),
    Uncached(&'static str),
    BySpecifier(fn(&str) -> &'static str),
    Neither,
}

impl Keying {
    fn cache_key(self) -> Option<&'static str> {
        match self {
            Self::Shared(key) => Some(key),
            Self::Uncached(_) | Self::BySpecifier(_) | Self::Neither => None,
        }
    }

    fn uncached_key(self, specifier: &str) -> Option<&'static str> {
        match self {
            Self::Uncached(key) => Some(key),
            Self::BySpecifier(key_of) => Some(key_of(specifier)),
            Self::Shared(_) | Self::Neither => None,
        }
    }
}

/// One fixed builtin: its variant and how it is kept.
struct BuiltinRow {
    module: BuiltinModule,
    keying: Keying,
}

/// The builtin table. Each fixed builtin is one row: its variant, the bare specifier that names
/// it, and its `Keying`. `aliases` add a second specifier naming a fixed builtin, and `internal`
/// lists the internal modules, each an `Internal` variant under its name. The macro emits the
/// enum, the rows and the specifier table, so every lookup reads one of them.
macro_rules! builtin_table {
    (
        $( $variant:ident = $name:literal => $keying:ident $( ( $($arg:tt)* ) )? ; )*
        @aliases { $( $alias:literal => $alias_of:ident , )* }
        internal { $( $internal_name:literal => $internal_key:literal , )* }
    ) => {
        #[derive(Clone, Copy, PartialEq)]
        pub(super) enum BuiltinModule {
            Internal(&'static str),
            $( $variant, )*
        }

        const BUILTIN_ROWS: &[BuiltinRow] = &[
            $( BuiltinRow {
                module: BuiltinModule::$variant,
                keying: Keying::$keying $( ( $($arg)* ) )?,
            }, )*
        ];

        /// Each specifier that names a builtin, with the builtin it names.
        const BUILTIN_SPECIFIERS: &[(&str, BuiltinModule)] = &[
            $( ($name, BuiltinModule::$variant), )*
            $( ($alias, BuiltinModule::$alias_of), )*
            $( ($internal_name, BuiltinModule::Internal($internal_key)), )*
        ];
        /// `BUILTIN_SPECIFIERS` sorted by name at compile time, for `from_specifier`'s binary search.
        const SORTED_SPECIFIERS: [(&str, BuiltinModule); BUILTIN_SPECIFIERS.len()] =
            sorted_by_name(BUILTIN_SPECIFIERS);
    };
}

const fn sorted_by_name<const N: usize>(
    table: &[(&'static str, BuiltinModule)],
) -> [(&'static str, BuiltinModule); N] {
    let mut sorted = [("", BuiltinModule::Process); N];
    let mut index = 0;
    while index < N {
        sorted[index] = table[index];
        index += 1;
    }
    let mut next = 1;
    while next < N {
        let mut at = next;
        while at > 0 && name_before(sorted[at].0, sorted[at - 1].0) {
            let swapped = sorted[at];
            sorted[at] = sorted[at - 1];
            sorted[at - 1] = swapped;
            at -= 1;
        }
        next += 1;
    }
    sorted
}

const fn name_before(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut index = 0;
    while index < a.len() && index < b.len() {
        if a[index] != b[index] {
            return a[index] < b[index];
        }
        index += 1;
    }
    a.len() < b.len()
}

impl BuiltinModule {
    /// The fixed row of this builtin; `None` for an `Internal` module, which is keyed by its name.
    fn row(self) -> Option<&'static BuiltinRow> {
        BUILTIN_ROWS.iter().find(|row| row.module == self)
    }

    /// The module a specifier names: a listed name, or `node:` plus a public builtin's name
    /// (`module_shared_vm::BUILTIN_MODULES`), so no public module is listed twice.
    pub(super) fn from_specifier(specifier: &str) -> Option<Self> {
        let listed = |name: &str| {
            SORTED_SPECIFIERS
                .binary_search_by(|entry| entry.0.cmp(name))
                .ok()
                .map(|index| SORTED_SPECIFIERS[index].1)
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
        self.row()?.keying.uncached_key(specifier)
    }

    pub(super) fn cache_key(self) -> Option<&'static str> {
        match self {
            Self::Internal(name) => Some(name),
            module => module.row()?.keying.cache_key(),
        }
    }
}

builtin_table! {
    Process = "process" => Neither;
    Assert = "assert" => Uncached("assert");
    AssertStrict = "assert/strict" => Uncached("assert/strict");
    Path = "path" => Uncached("path");
    PathPosix = "path/posix" => Uncached("path/posix");
    PathWin32 = "path/win32" => Uncached("path/win32");
    Fs = "fs" => Shared("fs");
    FsPromises = "fs/promises" => Shared("fs/promises");
    Net = "net" => Shared("net");
    Http = "http" => Shared("http");
    Os = "os" => Shared("os");
    Buffer = "buffer" => Shared("buffer");
    Stream = "stream" => Shared("stream");
    StreamPromises = "stream/promises" => Shared("stream/promises");
    WebStreams = "stream/web" => Shared("stream/web");
    StringDecoder = "string_decoder" => Shared("string_decoder");
    WorkerThreads = "worker_threads" => Shared("worker_threads");
    Util = "util" => Shared("util");
    Sys = "sys" => Shared("sys");
    UtilTypes = "util/types" => Shared("util/types");
    Timers = "timers" => Shared("timers");
    TimersPromises = "timers/promises" => Shared("timers/promises");
    NodeTest = "node:test" => Shared("node:test");
    NodeTestReporters = "node:test/reporters" => Shared("node:test/reporters");
    ChildProcess = "child_process" => Shared("child_process");
    InternalChildProcess = "internal/child_process" => Shared("internal/child_process");
    Url = "url" => Shared("url");
    Querystring = "querystring" => Shared("querystring");
    Readline = "readline" => Shared("readline");
    StreamConsumers = "stream/consumers" => Shared("stream/consumers");
    Events = "events" => Shared("events");
    Console = "console" => Shared("console");
    Tty = "tty" => Shared("tty");
    Crypto = "crypto" => Shared("crypto");
    Domain = "domain" => Shared("domain");
    Tls = "tls" => Shared("tls");
    V8 = "v8" => Shared("v8");
    Module = "module" => Shared("module");
    AsyncHooks = "async_hooks" => BySpecifier(async_hooks_key);
    DiagnosticsChannel = "diagnostics_channel" => Uncached("diagnostics_channel");
    Dns = "dns" => Shared("dns");
    Dgram = "dgram" => Shared("dgram");
    InternalDgram = "internal/dgram" => Uncached("internal/dgram");
    InternalUrl = "internal/url" => Shared("internal/url");
    InternalTimers = "internal/timers" => Shared("internal/timers");
    InternalBlockList = "internal/blocklist" => Uncached("internal/blocklist");
    InternalSocketAddress = "internal/socketaddress" => Uncached("internal/socketaddress");
    Https = "https" => Shared("https");
    Http2 = "http2" => Shared("http2");
    DnsPromises = "dns/promises" => Shared("dns/promises");
    Vm = "vm" => Shared("vm");
    Inspector = "inspector" => Shared("inspector");
    Repl = "repl" => Shared("repl");
    Sea = "node:sea" => Shared("sea");
    Sqlite = "node:sqlite" => Shared("sqlite");
    Cluster = "cluster" => Shared("cluster");
    Wasi = "wasi" => Shared("wasi");
    TraceEvents = "trace_events" => Shared("trace_events");
    PerfHooks = "perf_hooks" => Shared("perf_hooks");
    Zlib = "zlib" => Shared("zlib");
    @aliases {
        "internal/async_hooks" => AsyncHooks,
    }
    internal {
        "_stream_duplex" => "internal/streams/duplex",
        "_stream_passthrough" => "internal/streams/passthrough",
        "_stream_readable" => "internal/streams/readable",
        "_stream_transform" => "internal/streams/transform",
        "_stream_wrap" => "_stream_wrap",
        "_stream_writable" => "internal/streams/writable",
        "internal/options" => "internal/options",
        "node:internal/options" => "internal/options",
        "internal/source_map/source_map_cache" => "internal/source_map/source_map_cache",
        "internal/histogram" => "internal/histogram",
        "internal/process/task_queues" => "internal/process/task_queues",
        "internal/crypto/keys" => "internal/crypto/keys",
        "internal/abort_controller" => "internal/abort_controller",
        "internal/worker/io" => "internal/worker/io",
        "internal/worker" => "internal/worker",
        "internal/streams/readable" => "internal/streams/readable",
        "internal/streams/writable" => "internal/streams/writable",
        "internal/streams/duplex" => "internal/streams/duplex",
        "internal/streams/transform" => "internal/streams/transform",
        "internal/streams/passthrough" => "internal/streams/passthrough",
        "internal/streams/end-of-stream" => "internal/streams/end-of-stream",
        "internal/streams/legacy" => "internal/streams/legacy",
        "internal/streams/state" => "internal/streams/state",
        "internal/streams/utils" => "internal/streams/utils",
        "internal/streams/destroy" => "internal/streams/destroy",
        "internal/streams/pipeline" => "internal/streams/pipeline",
        "internal/streams/add-abort-signal" => "internal/streams/add-abort-signal",
        "internal/net" => "internal/net",
        "constants" => "constants",
        "inspector/promises" => "inspector/promises",
        "punycode" => "punycode",
        "readline/promises" => "readline/promises",
        "_http_agent" => "_http_agent",
        "_http_client" => "_http_client",
        "_http_common" => "_http_common",
        "_http_incoming" => "_http_incoming",
        "_http_outgoing" => "_http_outgoing",
        "_http_server" => "_http_server",
        "_tls_common" => "_tls_common",
        "_tls_wrap" => "_tls_wrap",
    }
}

/// The key of the async hooks builtin: its internal module when `specifier` names that one.
pub(super) fn async_hooks_key(specifier: &str) -> &'static str {
    if specifier.trim_start_matches("node:") == "internal/async_hooks" {
        "internal/async_hooks"
    } else {
        "async_hooks"
    }
}

/// Whether scripts can require Node's internal modules (`--expose-internals`).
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

pub fn is_builtin_specifier(specifier: &str) -> bool {
    BuiltinModule::from_specifier(specifier).is_some()
}

pub(super) fn builtin_cache_key(builtin: BuiltinModule) -> Result<String, RootedError> {
    let canonical = builtin
        .cache_key()
        .ok_or_else(|| RootedError::host("builtin module has no canonical cache key"))?;
    Ok(entry_key(canonical))
}

/// The `builtin_cache` key of the builtin `key` names.
fn entry_key(key: &str) -> String {
    format!("\0builtin:{key}")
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
    let entry = entry_key(key);
    if let Some(module) = cached_module(context, &entry) {
        return Ok(module);
    }
    let operation = builtin_operation(key)
        .ok_or_else(|| RootedError::host(format!("node:{key} has no builder")))?;
    build_module(context, &entry, operation)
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
    let entry = entry_key(key);
    match cached_module(context, &entry) {
        Some(module) => Ok(module),
        None => build_module(context, &entry, operation),
    }
}

fn cached_module(context: &mut Context<'_>, entry: &str) -> Option<RootId> {
    node_state(context)
        .borrow()
        .apis
        .builtin_cache
        .get(entry)
        .copied()
}

/// Builds the builtin under its `entry` key by `operation` and caches it.
fn build_module(
    context: &mut Context<'_>,
    entry: &str,
    operation: quench_runtime::HostFunctionId,
) -> Result<RootId, RootedError> {
    // Source-owned CommonJS modules keep their live exports on the module record.
    // Reentrant requires must observe module.exports reassignment during loading,
    // rather than a second cache retaining an earlier partial export object.
    let roots = node_state(context);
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
    let previous = roots
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(entry.to_owned(), retained);
    if let Some(previous) = previous {
        context.release_root(previous);
    }
    Ok(module)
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
