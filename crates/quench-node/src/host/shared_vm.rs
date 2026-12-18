//! The existing Node host adapted to the shared VM; Node policy stays in modules.

use super::NodeHost;
use crate::modules::js::node_host;
use quench_runtime::{NativeContext, RootedError};
use quench_stack::lazy::{Block, Compute, SharedLazy};
use std::convert::Infallible;

mod bootstrap_globals;
pub mod commonjs;
mod host_hooks;
mod module_sources;
use module_sources::{builtin_module_source, module_file_text};
pub(crate) mod commonjs_exports;
mod esm_errors;
pub mod typescript_files;
use typescript_files::TypeScriptFile;
mod catalog;
pub(crate) mod import_location;
pub(crate) use import_location::FILE_SCHEME;
mod operation_index;
pub use catalog::BOOTSTRAP_ABI;
pub use catalog::{ALL_OPERATIONS, OPERATION_CALLBACK_PATHS, OPERATION_CALLBACKS};
pub use import_location::referrer_location;
pub(crate) use import_location::Specifier;
pub(crate) mod esm_wasm;
pub(crate) use commonjs::source_kind;

pub(crate) use commonjs::with_import_resolver;
pub(crate) use operation_index::static_operation;

/// The globals host code reads by name as it runs (`get_property_rooted(global, ..)`), whose
/// pending lazy initializers an image keeps whatever names its program uses
/// (`aot::cli`): `structuredClone` reads `process`, a stream reads `Buffer`, and so on.
pub const HOST_READ_GLOBALS: &[&str] = &[
    "process",
    "Buffer",
    "console",
    "TextDecoder",
    "TextEncoder",
    "URL",
    "AbortController",
    "DOMException",
];

/// How a host global is defined on the global object.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GlobalDefinition {
    /// Node's `defineLazyProperties`: a lazy data property whose value is `export` of `module`,
    /// read on first access.
    LazyData {
        module: &'static str,
        export: &'static str,
    },
    /// Node's `defineReplaceableLazyAttribute`: an accessor that reads `export` of `module` on
    /// first read, which assignment replaces.
    Replaceable {
        module: &'static str,
        export: &'static str,
    },
    /// Defined by a host initializer of its own; its enumerable flag is set on its descriptor
    /// at startup.
    Plain,
}

/// One host global: its name, how it is defined, and whether it is enumerable.
#[derive(Clone, Copy)]
pub(crate) struct HostGlobal {
    pub(crate) name: &'static str,
    pub(crate) definition: GlobalDefinition,
    pub(crate) enumerable: bool,
}

impl HostGlobal {
    /// The module and export a lazy global reads, `None` for a plain global.
    pub(crate) const fn lazy_source(&self) -> Option<(&'static str, &'static str)> {
        match self.definition {
            GlobalDefinition::LazyData { module, export }
            | GlobalDefinition::Replaceable { module, export } => Some((module, export)),
            GlobalDefinition::Plain => None,
        }
    }
}

const fn lazy_data(
    name: &'static str,
    module: &'static str,
    export: &'static str,
    enumerable: bool,
) -> HostGlobal {
    HostGlobal {
        name,
        definition: GlobalDefinition::LazyData { module, export },
        enumerable,
    }
}

const fn interface(name: &'static str, module: &'static str) -> HostGlobal {
    lazy_data(name, module, name, false)
}

const fn replaceable(
    name: &'static str,
    module: &'static str,
    export: &'static str,
    enumerable: bool,
) -> HostGlobal {
    HostGlobal {
        name,
        definition: GlobalDefinition::Replaceable { module, export },
        enumerable,
    }
}

const fn plain(name: &'static str, enumerable: bool) -> HostGlobal {
    HostGlobal {
        name,
        definition: GlobalDefinition::Plain,
        enumerable,
    }
}

/// Every host global the bootstrap defines, in definition order within each kind. Each list of
/// host globals is derived from this table.
pub(crate) const HOST_GLOBALS: &[HostGlobal] = &[
    // The `buffer` and `internal/url` exports. The `__node*` names are the host's own aliases of
    // the URL interfaces.
    lazy_data("atob", "buffer", "atob", true),
    lazy_data("btoa", "buffer", "btoa", true),
    interface("URL", "internal/url"),
    interface("URLSearchParams", "internal/url"),
    lazy_data("__nodeURL", "internal/url", "URL", false),
    lazy_data(
        "__nodeURLSearchParams",
        "internal/url",
        "URLSearchParams",
        false,
    ),
    // Node exposes interfaces as lazy non-enumerable data properties.
    // Only the singleton has a replaceable accessor.
    interface("Performance", "perf_hooks"),
    interface("PerformanceEntry", "perf_hooks"),
    interface("PerformanceMark", "perf_hooks"),
    interface("PerformanceMeasure", "perf_hooks"),
    interface("PerformanceObserver", "perf_hooks"),
    interface("PerformanceObserverEntryList", "perf_hooks"),
    interface("PerformanceResourceTiming", "perf_hooks"),
    replaceable("performance", "perf_hooks", "performance", true),
    // The web and timer globals Node defines enumerable.
    plain("queueMicrotask", true),
    plain("clearImmediate", true),
    plain("clearInterval", true),
    plain("clearTimeout", true),
    plain("setImmediate", true),
    plain("setInterval", true),
    plain("setTimeout", true),
    plain("structuredClone", true),
    plain("crypto", true),
];

/// The names of the lazily defined host globals, lazy data and replaceable alike.
pub fn lazy_global_names() -> impl Iterator<Item = &'static str> {
    HOST_GLOBALS
        .iter()
        .filter(|global| global.lazy_source().is_some())
        .map(|global| global.name)
}

/// Each lazily defined host global and the module it reads.
pub fn lazy_global_modules() -> impl Iterator<Item = (&'static str, &'static str)> {
    HOST_GLOBALS.iter().filter_map(|global| {
        global
            .lazy_source()
            .map(|(module, _)| (global.name, module))
    })
}

/// An operation marked as one the code that names it makes (`operation!`): a static named
/// `QUENCH_OPERATION_MARK` holding its index, which only that code refers to. Each static has a
/// section of its own, so a linked image holds the mark exactly when it links the code
/// (`aot::cli::link_with_reached_operations` reads the marks from the symbol table).
#[derive(Clone, Copy)]
pub(crate) struct MarkedOperation(pub(crate) &'static u32);

impl MarkedOperation {
    /// The operation, read through the mark: the reference is materialized, so the code
    /// that names the operation refers to its mark.
    #[inline(always)]
    pub(crate) fn id(self) -> quench_runtime::HostFunctionId {
        let mark: *const u32 = self.0;
        // SAFETY: the empty template only receives the address.
        unsafe {
            ::core::arch::asm!("/* {mark} */", mark = in(reg) mark, options(nostack, preserves_flags))
        };
        quench_runtime::HostFunctionId(*self.0)
    }
}

impl From<MarkedOperation> for quench_runtime::HostFunctionId {
    #[inline]
    fn from(operation: MarkedOperation) -> Self {
        operation.id()
    }
}

/// Runs operation `id` when the image links it, else `None`: a call that names an operation
/// without marking it, for a value of a kind only the operation's owner makes. The owner
/// marks the operation where it makes the first such value, so an image links it exactly
/// when a value of that kind can exist.
pub(crate) fn call_linked(
    context: &mut NativeContext<'_>,
    id: quench_runtime::HostFunctionId,
    args: &[quench_runtime::RootId],
) -> Result<Option<quench_runtime::RootId>, RootedError> {
    let Some(callback) = node_host(context).capabilities.operations[id.0 as usize] else {
        return Ok(None);
    };
    let undefined = context.undefined();
    callback(context, undefined, args).map(Some)
}

/// The operation registered as `name`, as a mark (`MarkedOperation`), for a table.
macro_rules! marked_operation {
    ($name:expr $(,)?) => {{
        static QUENCH_OPERATION_MARK: u32 = $crate::host::shared_vm::static_operation($name).0;
        $crate::host::shared_vm::MarkedOperation(&QUENCH_OPERATION_MARK)
    }};
}
pub(crate) use marked_operation;

/// The operation registered as `name`, marked as one the enclosing code makes.
macro_rules! literal_operation {
    ($name:expr $(,)?) => {
        $crate::host::shared_vm::marked_operation!($name).id()
    };
}
pub(crate) use literal_operation as operation;

/// The host's routes to the source frontend (`enable_dynamic_source`).
pub(crate) struct HostSourceRoutes {
    /// A module's source from its file (`NodeHost::module_source`).
    pub(crate) module_source:
        fn(
            &mut NodeHost,
            &std::path::Path,
            String,
            Vec<u8>,
        ) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError>,
    /// The goal of a CommonJS file whose wrapper failed to compile (`commonjs::failed_wrapper_goal`).
    pub(crate) failed_wrapper_goal:
        fn(&RootedError, &std::path::Path, &str) -> quench_runtime::SourceKind,
    /// A module request the image does not embed, resolved on the file system (`NodeHost::resolve_filesystem_import`).
    filesystem_import:
        fn(
            &mut NodeHost,
            &str,
            &str,
            bool,
        )
            -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError>,
    /// The interactive REPL a run with no entry starts (`repl::start_interactive`), which
    /// evaluates what it reads.
    pub(crate) interactive: fn(&mut quench_runtime::NativeContext<'_>) -> Result<(), RootedError>,
    /// The builtin modules an evaluated entry (`-e`, `-p`) sees as globals (`eval_globals_shared_vm::install`).
    pub(crate) eval_globals: fn(&mut quench_runtime::NativeContext<'_>) -> Result<(), RootedError>,
    /// An inline entry's module record and globals (`commonjs::install_inline_entry`).
    pub(crate) inline_entry: fn(&mut quench_runtime::NativeContext<'_>) -> Result<(), RootedError>,
}
/// The host's source routes, installed by `enable_dynamic_source`.
static SOURCE_ROUTES: SharedLazy<Compute<HostSourceRoutes>> = SharedLazy::computed(|| {
    HostSourceRoutes {
        module_source: NodeHost::module_source_text,
        failed_wrapper_goal: commonjs::failed_wrapper_goal_parsed,
        filesystem_import: NodeHost::resolve_filesystem_import,
        interactive: crate::modules::repl::start_interactive,
        eval_globals: crate::modules::eval_globals_shared_vm::install,
        inline_entry: commonjs::install_inline_entry,
    }
});

/// The installed host route `pick` names, or `None` in a binary whose program makes no code.
pub(crate) fn source_route<R>(pick: impl FnOnce(&HostSourceRoutes) -> R) -> Option<R> {
    SOURCE_ROUTES.peek().map(pick)
}

/// Lets this binary compile source after load: the runtime's source routes
/// (`quench_runtime::enable_dynamic_source`) and the host's module sources. The CLI's host
/// enables it (`NodeHost::new`); an image does only where its program can make code.
pub fn enable_dynamic_source() {
    quench_runtime::enable_dynamic_source();
    SOURCE_ROUTES.prefetch(());
}

/// The WebAssembly frontend, installed lazily on first validation or compilation (`enable_wasm`).
#[cfg(feature = "wasm")]
static WASM_ROUTES: std::sync::atomic::AtomicPtr<()> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

#[cfg(feature = "wasm")]
fn wasm_frontend() -> &'static quench_runtime::WasmFrontend {
    &crate::host::wasm_frontend::FRONTEND
}

pub(super) fn wasm_routes() -> Option<&'static quench_runtime::WasmFrontend> {
    #[cfg(feature = "wasm")]
    {
        let getter = WASM_ROUTES.load(std::sync::atomic::Ordering::Acquire);
        if getter.is_null() {
            return None;
        }
        // SAFETY: `enable_wasm` stores only `fn() -> &'static quench_runtime::WasmFrontend`.
        let get: fn() -> &'static quench_runtime::WasmFrontend =
            unsafe { std::mem::transmute(getter) };
        Some(get())
    }
    #[cfg(not(feature = "wasm"))]
    None
}

/// Lets this binary decode, validate and lower WebAssembly. The CLI's host enables it
/// (`NodeHost::new`); an image does only where its program can reach WebAssembly
/// (`RUNS_WASM`). Without it, `WebAssembly` compiles nothing, as in a host without a frontend.
pub fn enable_wasm() {
    // A support built without the Wasm feature (a static image whose program reaches none)
    // installs no frontend, so it links no decoder.
    #[cfg(feature = "wasm")]
    {
        let _ = WASM_ROUTES.compare_exchange(
            std::ptr::null_mut(),
            wasm_frontend as *mut (),
            std::sync::atomic::Ordering::Release,
            std::sync::atomic::Ordering::Relaxed,
        );
        // The WebAssembly JS API links with the frontend (`quench_runtime::enable_wasm_js`).
        quench_runtime::enable_wasm_js();
    }
}

/// One export-name authority for Node's ESM facade generation and AOT SDK staging.
pub(crate) fn builtin_export_names(name: &str) -> &'static [String] {
    struct BuiltinExports;
    impl Block for BuiltinExports {
        type Source = &'static str;
        type Ready = std::collections::BTreeMap<String, Vec<String>>;
        type Ctx<'c> = ();
        type Error = Infallible;

        fn materialize(source: &&'static str, (): ()) -> Result<Self::Ready, Infallible> {
            Ok(serde_json::from_str(source)
                .expect("generated Node builtin export names are valid JSON"))
        }
    }
    static EXPORTS: SharedLazy<BuiltinExports> =
        SharedLazy::new(include_str!("builtin_esm_exports.json"));
    EXPORTS.get(()).get(name).map(Vec::as_slice).unwrap_or(&[])
}

impl NodeHost {
    /// The module `require(esm)` loads for `url`, a file the require resolved: an unknown
    /// extension loads as `.js` here, where an import would refuse it.
    fn resolve_module_request(
        &mut self,
        referrer: &str,
        specifier: &str,
        from_require: bool,
    ) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
        #[cfg(feature = "native-execution")]
        if let Some(module) = self.embedded_import(referrer, specifier)? {
            return Ok(Some(module));
        }
        // A binary whose program makes no code resolves only what it embeds (`enable_dynamic_source`).
        let Some(filesystem_import) = source_route(|routes| routes.filesystem_import) else {
            return Err(format!(
                "module {specifier} cannot load: this executable compiles no source"
            )
            .into());
        };
        let module = filesystem_import(self, referrer, specifier, from_require)?;
        if let Some(module) = &module {
            self.record_import(referrer, specifier, module)?;
        }
        Ok(module)
    }

    /// The location `specifier` resolves to from `referrer`, which Node's loader caches as a
    /// resolution (`ModuleLoader#resolveCache`): `None` when the import has none to load.
    fn cached_import_location(
        &mut self,
        referrer: &str,
        specifier: &str,
        from_require: bool,
    ) -> Result<Option<std::rc::Rc<ImportLocation>>, quench_runtime::ModuleLoadError> {
        if let Some(location) = self
            .resolved_imports
            .get(referrer)
            .and_then(|imports| imports.get(specifier))
        {
            return Ok(Some(std::rc::Rc::clone(location)));
        }
        let Some(location) = self.import_location(referrer, specifier, from_require)? else {
            return Ok(None);
        };
        let location = std::rc::Rc::new(location);
        self.resolved_imports
            .entry(referrer.into())
            .or_default()
            .insert(specifier.into(), std::rc::Rc::clone(&location));
        Ok(Some(location))
    }

    /// Node's source/interop policy for a resolved import; frozen images use its
    /// compiler-captured result through the same host contract.
    fn resolve_filesystem_import(
        &mut self,
        referrer: &str,
        specifier: &str,
        from_require: bool,
    ) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
        if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
            return Err(
                "native guest code required: module source resolution is unavailable".into(),
            );
        }
        let builtin_name = specifier.strip_prefix("node:").unwrap_or(specifier);
        let builtin = crate::host::shared_vm::commonjs::is_builtin_specifier(specifier);
        if !builtin && specifier.starts_with("node:") {
            return Err(esm_errors::unknown_builtin(specifier));
        }
        if let Some(error) = esm_errors::unsupported_scheme(specifier) {
            return Err(error);
        }
        if builtin {
            return builtin_module_source(builtin_name).map(Some);
        }

        // Each (referrer, specifier) resolves to one location, as Node's loader caches a
        // resolution (`ModuleLoader#resolveCache`); module linking asks for each request in
        // several of its phases.
        let Some(location) = self.cached_import_location(referrer, specifier, from_require)? else {
            return Ok(None);
        };
        let (path, name) = (location.path.clone(), location.name.clone());
        let bytes = read_module_file(&path, referrer)?;
        if from_require {
            self.esm_required.insert(path.clone());
        }
        self.record_filesystem_import(referrer, specifier, &path, &name);
        self.module_source(&path, name, bytes).map(Some)
    }

    /// Records a file an import loads for hot reloading: the importer's dependency on it, or
    /// the file alone when the referrer is not a module location.
    fn record_filesystem_import(
        &mut self,
        referrer: &str,
        specifier: &str,
        path: &std::path::Path,
        name: &str,
    ) {
        if let Some(state) = self.shared_state.borrow_mut().loader.hmr.as_mut() {
            match referrer_location(referrer) {
                Ok((_, importer)) => state.record_dependency(&importer, path, Some(specifier)),
                Err(_) => state.record_module(path),
            }
            state.record_source_name(path, name);
        }
    }

    /// The module `name` compiles from `path`'s `bytes`: its text, or the facade over a
    /// CommonJS, JSON or WebAssembly file.
    pub(crate) fn module_source(
        &mut self,
        path: &std::path::Path,
        name: String,
        bytes: Vec<u8>,
    ) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError> {
        // A binary whose program makes no code reads no module's source (`enable_dynamic_source`).
        match source_route(|routes| routes.module_source) {
            Some(module_source) => module_source(self, path, name, bytes),
            None => Err(format!(
                "module {} cannot load: this executable compiles no source",
                path.display()
            )
            .into()),
        }
    }

    fn module_source_text(
        &mut self,
        path: &std::path::Path,
        name: String,
        bytes: Vec<u8>,
    ) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError> {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if extension == "wasm" {
            return self.wasm_module_source(path, name, &bytes);
        }
        // Detection-first on purpose: a CommonJS file's module source is a facade over
        // `require`, so its goal is needed before anything is compiled (compile-first would
        // change the graph's shape: live ES bindings vs the facade). This costs one parse of
        // the file beyond the loader's own compile; the loader's compile is single-parse.
        let kind = if extension == "json" {
            quench_runtime::SourceKind::Script
        } else {
            commonjs::source_kind_of_real_bytes(path, &bytes)?
        };
        self.record_module_bytes(path, kind, &bytes)
            .map_err(|error| error.to_string())?;
        let source = self.module_text(path, extension, kind, bytes)?;
        // Node exposes no module's bytes: it rejects `type: "bytes"` and has source-phase
        // objects only for WebAssembly. So a CommonJS or JSON interop wrapper keeps only the
        // text it compiles, never the file it wraps.
        Ok(
            quench_runtime::ModuleSource::text(name, source).with_typescript(
                kind == quench_runtime::SourceKind::Module
                    && TypeScriptFile::of_extension(extension)
                        .is_some_and(TypeScriptFile::loads_as_module),
            ),
        )
    }

    /// The text a module compiles from: a JSON file's text, a module file's own source, or the
    /// facade over a CommonJS file.
    fn module_text(
        &mut self,
        path: &std::path::Path,
        extension: &str,
        kind: quench_runtime::SourceKind,
        bytes: Vec<u8>,
    ) -> Result<String, quench_runtime::ModuleLoadError> {
        if extension == "json" {
            Ok(commonjs::source_text(&bytes).into_owned())
        } else if kind == quench_runtime::SourceKind::Module {
            Ok(module_file_text(path, extension, bytes)?)
        } else {
            self.commonjs_facade(path, &bytes)
        }
    }

    /// The module of a WebAssembly file: a facade over its instance.
    fn wasm_module_source(
        &mut self,
        path: &std::path::Path,
        name: String,
        bytes: &[u8],
    ) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError> {
        self.record_module_bytes(path, quench_runtime::SourceKind::Module, bytes)
            .map_err(|error| error.to_string())?;
        // Node's `wasm` format: the module record is a facade over the instance.
        let source = esm_wasm::facade(&name, path, bytes)?;
        Ok(quench_runtime::ModuleSource::text(name, source))
    }

    /// The facade a CommonJS file's module source is: its `module.exports`, and each export it
    /// names as a live binding.
    fn commonjs_facade(
        &mut self,
        path: &std::path::Path,
        bytes: &[u8],
    ) -> Result<String, quench_runtime::ModuleLoadError> {
        self.record_module_resolution(path, &path.to_string_lossy(), path)?;
        let filename =
            serde_json::to_string(&path.to_string_lossy()).map_err(|error| error.to_string())?;
        let mut source = format!(
            "import {{ createRequire as __quenchCreateRequire }} from 'node:module';\nconst __quenchRequire = __quenchCreateRequire({filename});\nconst __quenchModule = __quenchRequire({filename});\nexport default __quenchModule;\n"
        );
        source.push_str("export { __quenchModule as 'module.exports' };\n");
        for (index, export) in commonjs_exports::names(path, &commonjs::source_text(bytes))
            .into_iter()
            .enumerate()
        {
            let local = format!("__quenchExport{index}");
            source.push_str("const ");
            source.push_str(&local);
            source.push_str(" = __quenchModule[");
            source.push_str(&serde_json::to_string(&export).map_err(|error| error.to_string())?);
            source.push_str("];\n");
            source.push_str("export { ");
            source.push_str(&local);
            source.push_str(" as ");
            source.push_str(&serde_json::to_string(&export).map_err(|error| error.to_string())?);
            source.push_str(" };\n");
        }
        Ok(source)
    }
}

/// The bytes of the module file `path`, which `referrer` imports: a missing file is reported
/// against its importer.
fn read_module_file(
    path: &std::path::Path,
    referrer: &str,
) -> Result<Vec<u8>, quench_runtime::ModuleLoadError> {
    std::fs::read(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => match referrer_location(referrer) {
            Ok((_, referrer_path)) => esm_errors::module_not_found(path, &referrer_path),
            Err(error) => error,
        },
        _ => format!("module {}: {error}", path.display()).into(),
    })
}

/// Where an import loads from (`NodeHost::import_location`).
pub(crate) struct ImportLocation {
    path: std::path::PathBuf,
    name: String,
}

#[cfg(test)]
mod tests {
    use super::catalog::OPERATION_DESCRIPTORS;

    #[test]
    fn operation_names_are_unique() {
        let mut names = std::collections::HashSet::new();
        let host = super::NodeHost::new(Vec::new());
        assert_eq!(
            OPERATION_DESCRIPTORS.len(),
            super::OPERATION_CALLBACKS.len()
        );
        for (index, binding) in OPERATION_DESCRIPTORS.iter().enumerate() {
            let callback = quench_runtime::Host::function_callback(&host, index)
                .expect("every operation is linked");
            assert!(std::ptr::fn_addr_eq(
                super::OPERATION_CALLBACKS[index],
                callback
            ));
            assert_eq!(
                super::OPERATION_CALLBACK_PATHS.len(),
                super::OPERATION_CALLBACKS.len()
            );
            assert_eq!(
                quench_runtime::Host::function_descriptor(&host, index),
                Some(*binding)
            );
            assert!(
                names.insert(binding.name),
                "Node operation {} is registered twice",
                binding.name
            );
            assert_eq!(
                super::static_operation(binding.name),
                quench_runtime::HostFunctionId(index as u32)
            );
        }
        const FIRST: quench_runtime::HostFunctionId =
            crate::host::shared_vm::static_operation("streamConstant");
        assert_eq!(FIRST, quench_runtime::HostFunctionId(0));
    }

    #[test]
    fn indices_past_the_operation_table_name_nothing() {
        let host = super::NodeHost::new(Vec::new());
        for index in [OPERATION_DESCRIPTORS.len(), usize::MAX] {
            assert!(quench_runtime::Host::function_descriptor(&host, index).is_none());
            assert!(quench_runtime::Host::function_callback(&host, index).is_none());
            assert!(!quench_runtime::Host::host_function_runs_beside_activations(&host, index));
        }
    }
}
