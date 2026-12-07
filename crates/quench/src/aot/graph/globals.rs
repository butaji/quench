//! The global and method names module discovery classifies requests and reads by.

/// The globals only a Node or web host provides. A program that references one cannot run on
/// the pure-ECMAScript host (`Variant::Core`); `console` is the runtime's own and stays.
pub(in crate::aot) const HOST_ONLY_GLOBALS: &[&str] = &[
    "process",
    "Buffer",
    "require",
    "module",
    "exports",
    "__dirname",
    "__filename",
    "global",
    "setTimeout",
    "setInterval",
    "setImmediate",
    "clearTimeout",
    "clearInterval",
    "clearImmediate",
    "fetch",
    "Headers",
    "Request",
    "Response",
    "URL",
    "URLSearchParams",
    "TextEncoder",
    "TextDecoder",
    "crypto",
    "WebAssembly",
    "performance",
    "queueMicrotask",
    "structuredClone",
    "AbortController",
    "AbortSignal",
    "Event",
    "EventTarget",
    "ReadableStream",
    "WritableStream",
    "TransformStream",
    "Blob",
    "File",
    "FormData",
    "MessageChannel",
    "BroadcastChannel",
    "atob",
    "btoa",
    "navigator",
];

/// The globals whose behaviour is the intl layer's (`needs_intl`).
pub(super) const INTL_GLOBALS: &[&str] = &["Intl", "Temporal"];

/// The methods whose result depends on the intl layer's data (`needs_intl`).
pub(super) const INTL_METHODS: &[&str] = &[
    "toLocaleString",
    "toLocaleDateString",
    "toLocaleTimeString",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "localeCompare",
];

/// The globals that name the global object itself: Node's, then a web host's (`WEB_GLOBAL_OBJECT_NAMES`).
pub(crate) const GLOBAL_OBJECT_NAMES: [&str; 7] = [
    "globalThis",
    "global",
    WEB_GLOBAL_OBJECT_NAMES[0],
    WEB_GLOBAL_OBJECT_NAMES[1],
    WEB_GLOBAL_OBJECT_NAMES[2],
    WEB_GLOBAL_OBJECT_NAMES[3],
    WEB_GLOBAL_OBJECT_NAMES[4],
];

/// The names of the global object only a web host binds: no Node realm has them, so `typeof` of each is
/// `"undefined"` there.
const WEB_GLOBAL_OBJECT_NAMES: [&str; 5] = ["self", "window", "frames", "parent", "top"];

/// The names that load an internal binding by name: `process.binding` and `internalBinding`.
pub(super) const BINDING_LOADERS: &[&str] = &["binding", "internalBinding"];
