//! Node's public builtin module names: the one list `module.builtinModules`, `isBuiltin` and
//! the `require` specifier checks derive from.

use super::*;

/// Node's `module.builtinModules`: the one list of public builtins. A bare name is also
/// reachable as `node:` plus the name; an entry written with `node:` exists only in that form.
/// `require`'s specifier table (`commonjs::builtins`'s `BUILTIN_SPECIFIERS`) derives `node:` forms from it.
pub(crate) const BUILTIN_MODULES: &[&str] = &[
    "_http_agent",
    "_http_client",
    "_http_common",
    "_http_incoming",
    "_http_outgoing",
    "_http_server",
    "_stream_duplex",
    "_stream_passthrough",
    "_stream_readable",
    "_stream_transform",
    "_stream_wrap",
    "_stream_writable",
    "_tls_common",
    "_tls_wrap",
    "assert",
    "assert/strict",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "dns/promises",
    "domain",
    "events",
    "fs",
    "fs/promises",
    "http",
    "http2",
    "https",
    "inspector",
    "inspector/promises",
    "module",
    "net",
    "os",
    "path",
    "path/posix",
    "path/win32",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "readline/promises",
    "repl",
    "stream",
    "stream/consumers",
    "stream/promises",
    "stream/web",
    "string_decoder",
    "sys",
    "timers",
    "timers/promises",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "util/types",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
    "node:sea",
    "node:sqlite",
    "node:test",
    "node:test/reporters",
];

/// `BUILTIN_MODULES` in byte order, which `from_specifier` searches.
pub(crate) const SORTED_BUILTIN_MODULES: [&str; BUILTIN_MODULES.len()] =
    sorted_names(BUILTIN_MODULES);

/// The indices that sort `names` by bytes, found at compile time by insertion. It is the one sort
/// behind each builtin table a lookup searches (`SORTED_BUILTIN_MODULES`, `SORTED_SPECIFIERS`).
pub(crate) const fn sorted_order<const N: usize>(names: &[&str]) -> [usize; N] {
    let mut order = [0; N];
    let mut index = 0;
    while index < N {
        order[index] = index;
        index += 1;
    }
    let mut next = 1;
    while next < N {
        let mut at = next;
        while at > 0 && name_before(names[order[at]], names[order[at - 1]]) {
            let before = order[at - 1];
            order[at - 1] = order[at];
            order[at] = before;
            at -= 1;
        }
        next += 1;
    }
    order
}

/// `names` in byte order (`sorted_order`).
pub(crate) const fn sorted_names<const N: usize>(names: &[&'static str]) -> [&'static str; N] {
    let order: [usize; N] = sorted_order(names);
    let mut sorted = [""; N];
    let mut index = 0;
    while index < N {
        sorted[index] = names[order[index]];
        index += 1;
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

pub(crate) fn is_builtin(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let result = args
        .first()
        .and_then(|argument| context.string_text(*argument).ok().flatten())
        .is_some_and(|specifier| {
            BUILTIN_MODULES.contains(&specifier.as_str())
                || specifier
                    .strip_prefix("node:")
                    .is_some_and(|name| BUILTIN_MODULES.contains(&name))
        });
    Ok(context.boolean(result))
}

pub(super) fn builtin_named(
    context: &mut NativeContext<'_>,
    module: RootId,
    request: &str,
) -> Result<bool, RootedError> {
    let names = get(context, module, "builtinModules")?;
    let names = context.array_like_values_rooted(names)?;
    let bare = request.strip_prefix("node:").unwrap_or(request);
    for name in names {
        let name = context.to_string(name)?;
        if name == request || name == bare {
            return Ok(true);
        }
    }
    Ok(false)
}
