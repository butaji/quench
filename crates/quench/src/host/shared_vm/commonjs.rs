//! CommonJS host policy. Guest code, objects and calls belong to the shared VM.

use super::typescript_files::TypeScriptFile;
use crate::host::EntryGoal;
use quench_runtime::{NativeContext, RootId, RootedError};
use std::path::{Path, PathBuf};

/// The global key of the host's builtin `require`, which host code and bootstrap scripts
/// reach builtins and Node library modules through.
pub(crate) const BOOTSTRAP_REQUIRE: &str = "\0quench:require";

type Context<'a> = NativeContext<'a>;

// Node's public CommonJS wrapper; this is guest compilation input, not an API shim.
pub(crate) const WRAPPER_PREFIX: &str = "(function (exports, require, module, __filename, __dirname) { ";
pub(crate) const WRAPPER_SUFFIX: &str = "\n});";

/// A specifier naming a package rather than a relative or absolute path.
fn is_bare_specifier(specifier: &str) -> bool {
    !specifier.starts_with('.') && !Path::new(specifier).is_absolute()
}

/// Node's `require` export conditions: `node-addons` is present unless `--no-addons`.
fn commonjs_condition_names(addons_enabled: bool) -> Vec<String> {
    let mut condition_names = vec!["node".into()];
    if addons_enabled {
        condition_names.push("node-addons".into());
    }
    condition_names.extend(["require".into(), "default".into()]);
    condition_names
}

/// The require resolver's options: each ancestor's `node_modules`, then Node's global paths.
fn commonjs_resolve_options(addons_enabled: bool) -> oxc_resolver::ResolveOptions {
    let modules = std::iter::once(NODE_MODULES.to_owned())
        .chain(
            crate::modules::module_shared_vm::global_paths()
                .iter()
                .map(|path| path.to_string_lossy().into_owned()),
        )
        .collect();
    oxc_resolver::ResolveOptions {
        extensions: vec![".js".into(), ".json".into(), ".node".into()],
        main_files: vec!["index".into()],
        condition_names: commonjs_condition_names(addons_enabled),
        modules,
        ..Default::default()
    }
}

thread_local! {
    /// The CommonJS resolver, kept for the thread as Node keeps `Module._pathCache` and its
    /// package config reader for the process: its cache holds each path's metadata and
    /// `package.json`, which a resolver made per require read again (undici: its
    /// `package.json` 309 times). Node enables addons by default.
    static COMMONJS_RESOLVER: oxc_resolver::Resolver =
        oxc_resolver::Resolver::new(commonjs_resolve_options(true));
    /// The `--no-addons` CommonJS resolver, sharing the default resolver's cache.
    static NO_ADDONS_COMMONJS_RESOLVER: oxc_resolver::Resolver =
        COMMONJS_RESOLVER.with(|resolver| resolver.clone_with_options(commonjs_resolve_options(false)));
}

pub(crate) fn with_commonjs_resolver<R>(use_resolver: impl FnOnce(&oxc_resolver::Resolver) -> R) -> R {
    with_commonjs_resolver_for(true, use_resolver)
}

/// Runs `use_resolver` with the CommonJS resolver of the `--addons` setting.
pub(crate) fn with_commonjs_resolver_for<R>(
    addons_enabled: bool,
    use_resolver: impl FnOnce(&oxc_resolver::Resolver) -> R,
) -> R {
    if addons_enabled {
        COMMONJS_RESOLVER.with(use_resolver)
    } else {
        NO_ADDONS_COMMONJS_RESOLVER.with(use_resolver)
    }
}

thread_local! {
    /// The resolver of an ES module's imports. It shares the CommonJS resolver's cache, as
    /// Node's loaders share what they learned of the filesystem: a path either one resolved
    /// keeps its real path for the other (a symlink retargeted after a `require` still names
    /// its old target for an `import`, and the reverse).
    static IMPORT_RESOLVER: oxc_resolver::Resolver = COMMONJS_RESOLVER.with(|resolver| {
        resolver.clone_with_options(oxc_resolver::ResolveOptions {
            extensions: vec![".mjs".into(), ".js".into(), ".json".into(), ".cjs".into()],
            main_files: vec!["index".into()],
            condition_names: vec!["node".into(), "import".into(), "default".into()],
            ..Default::default()
        })
    });
}

/// Runs `use_resolver` with the resolver of an ES module's imports.
pub(crate) fn with_import_resolver<R>(use_resolver: impl FnOnce(&oxc_resolver::Resolver) -> R) -> R {
    IMPORT_RESOLVER.with(use_resolver)
}

/// Resolves through a kept resolver. One that finds nothing clears its cache and resolves
/// again, so a file created since a lookup cached its absence is found: Node keeps resolved
/// requests, never failed ones.
pub(crate) fn resolve_kept<T, E>(
    resolver: &oxc_resolver::Resolver,
    resolve: impl Fn(&oxc_resolver::Resolver) -> Result<T, E>,
) -> Result<T, E> {
    resolve(resolver).or_else(|_| {
        resolver.clear_cache();
        resolve(resolver)
    })
}

pub(crate) use crate::modules::keys::NODE_MODULES;

/// An existing explicit filesystem target needs no package or extension search.
/// URL delimiters and percent escapes stay with the full resolver.
pub(super) fn exact_file_path(base: &Path, specifier: &str) -> Option<PathBuf> {
    if specifier
        .chars()
        .any(|character| matches!(character, '%' | '?' | '#'))
        || !(Path::new(specifier).is_absolute()
            || specifier.starts_with("./")
            || specifier.starts_with("../"))
    {
        return None;
    }
    let path = base.join(specifier);
    path.is_file().then_some(path)
}

pub(crate) fn entry_path(path: &Path, addons_enabled: bool) -> Result<PathBuf, String> {
    let cwd = if path.is_absolute() {
        path.parent()
            .unwrap_or_else(|| Path::new("/"))
            .to_path_buf()
    } else {
        std::env::current_dir().map_err(|error| error.to_string())?
    };
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        cwd.join(path)
    };
    if let Some(path) = exact_file_path(&cwd, &path.to_string_lossy()) {
        return crate::host::real_path::real_path(&path).map_err(|error| error.to_string());
    }
    with_commonjs_resolver_for(addons_enabled, |resolver| {
        resolve_kept(resolver, |resolver| resolver.resolve(&cwd, &path.to_string_lossy()))
    })
        .map(|resolution| resolution.full_path())
        .map_err(|error| error.to_string())
}

/// Match Node's tryGetCwd fallback for eval and stdin module setup.
fn inline_directory(context: &mut Context<'_>) -> Result<PathBuf, RootedError> {
    let cwd = context.host_as::<crate::host::NodeHost>().shared_state().borrow().cwd.clone();
    if let Ok(path) = cwd.query_path() {
        return Ok(path);
    }
    crate::shared_run::current_executable()
        .map(|path| {
            path.parent()
                .unwrap_or_else(|| Path::new("/"))
                .to_path_buf()
        })
        .map_err(|error| RootedError::host(error.to_string()))
}

/// Node's explicit extension/package parse-goal policy, before guest execution.
///
/// Detection-first on purpose, for the callers that need the goal before any VM exists: the
/// entry (`shared_run`) chooses between two different programs (an ES module main or the
/// CommonJS entry), and the ESM graph (`module_source`) chooses between the module's own
/// source and a CommonJS facade. Compile-first would change which program runs there. The
/// CommonJS loader itself is compile-first (`execute_module`, `failed_wrapper_goal`).
pub(crate) fn source_kind(path: &Path) -> Result<quench_runtime::SourceKind, String> {
    let path = real_path_for_kind(path)?;
    source_kind_of_real(&path)
}

/// The path whose package scope decides `path`'s goal: `.js`, `.ts` or an extensionless file
/// asks its package scope, which is its real path's.
fn real_path_for_kind(path: &Path) -> Result<std::borrow::Cow<'_, Path>, String> {
    if matches!(path.extension().and_then(|extension| extension.to_str()), Some("js") | None)
        || TypeScriptFile::of(path) == Some(TypeScriptFile::PackageScoped)
    {
        return crate::host::real_path::real_path(path).map(std::borrow::Cow::Owned).map_err(|error| error.to_string());
    }
    Ok(std::borrow::Cow::Borrowed(path))
}

const SOURCE_KIND_DETECTION_UNAVAILABLE: &str = "native guest code required: source-kind detection is unavailable";

/// `source_kind` of a path that is already its real path, as a module the loader resolved.
pub(crate) fn source_kind_of_real(path: &Path) -> Result<quench_runtime::SourceKind, String> {
    match declared_source_kind(path)? {
        Some(kind) => Ok(kind),
        None => {
            if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
                return Err(SOURCE_KIND_DETECTION_UNAVAILABLE.into());
            }
            let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
            Ok(detect_source_kind_for_path(path, &source_text(&bytes)))
        }
    }
}

/// `source_kind_of_real` of a file whose bytes the caller already holds: detecting from
/// them keeps a second copy of a large file (typescript.js, 9 MB) from being read alongside.
pub(crate) fn source_kind_of_real_bytes(path: &Path, bytes: &[u8]) -> Result<quench_runtime::SourceKind, String> {
    match declared_source_kind(path)? {
        Some(kind) => Ok(kind),
        None if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY =>
            Err(SOURCE_KIND_DETECTION_UNAVAILABLE.into()),
        None => Ok(detect_source_kind_for_path(path, &source_text(bytes))),
    }
}

fn detect_source_kind_for_path(path: &Path, text: &str) -> quench_runtime::SourceKind {
    if TypeScriptFile::of(path) == Some(TypeScriptFile::PackageScoped) {
        let body = script_body(text);
        let Some(has_module_syntax) = quench_runtime::Engine::typescript_has_module_syntax(body) else {
            return quench_runtime::SourceKind::Script;
        };
        if has_module_syntax { return quench_runtime::SourceKind::Module; }
        let wrapper = [WRAPPER_PREFIX, body, WRAPPER_SUFFIX].concat();
        if valid_source(&wrapper, oxc_span::SourceType::cjs().with_typescript(true)) {
            return quench_runtime::SourceKind::Script;
        }
        return quench_runtime::SourceKind::Module;
    }
    detect_source_kind(text)
}

/// The goal a real path's extension or package scope declares; none when Node's syntax
/// detection of its text decides (`detect_source_kind`).
fn declared_source_kind(path: &Path) -> Result<Option<quench_runtime::SourceKind>, String> {
    match path.extension().and_then(|extension| extension.to_str()) {
        // Node's `wasm` format is an ES module (`esm_wasm`).
        Some("mjs" | "mts" | "wasm") => return Ok(Some(quench_runtime::SourceKind::Module)),
        Some("cjs" | "cts" | "json" | "node") => return Ok(Some(quench_runtime::SourceKind::Script)),
        // Node ignores the package type for an unknown extension: its text's syntax decides.
        Some(extension) if extension != "js" && extension != "ts" => return Ok(None),
        _ => {}
    }
    // Package scope is a filesystem/JSON question, not another resolution of
    // this already-resolved file. In particular, do not build a resolver cache
    // (with parsed exports maps) for every source-kind query.
    for package in package_scope_candidates(path) {
        let Some(explicit) = package_type(package)? else {
            continue;
        };
        return Ok(explicit);
    }
    Ok(None)
}

/// The `package.json` files that may decide `path`'s package scope, nearest first: the
/// first that exists does, and no scope crosses a `node_modules` directory.
fn package_scope_candidates(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    path.ancestors()
        .skip(1)
        .take_while(|directory| directory.file_name().is_none_or(|name| name != "node_modules"))
        .map(|directory| directory.join("package.json"))
}

/// The package files whose creation, edit or removal can change `path`'s package scope:
/// each candidate up to and including the one that decides it.
pub(crate) fn package_scope_files(path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for package in package_scope_candidates(path) {
        let decides = package.is_file();
        files.push(package);
        if decides {
            break;
        }
    }
    files
}

/// Node first accepts the CommonJS wrapper. Only syntax that cannot live in
/// that wrapper triggers ESM detection, including top-level await and lexical
/// declarations of wrapper parameters. OXC owns both grammar and early errors.
/// What a package scope's `package.json` declares: none when the file does not exist,
/// else its `"type"` (none for any other string or none given), or why it is invalid.
type PackageType = Result<Option<Option<quench_runtime::SourceKind>>, String>;

thread_local! {
    /// Each `package.json` is read once per thread, as Node's package config reader caches
    /// each file it reads; a package with many modules (date-fns: 316 imports under one
    /// 199 KB `package.json`) otherwise parsed it again for every module. Keyed by the
    /// path's text: `Path`'s own hash walks its components.
    static PACKAGE_TYPES: std::cell::RefCell<rustc_hash::FxHashMap<std::ffi::OsString, PackageType>> =
        Default::default();
}

/// A `package.json`'s `"type"` value, the last one given as `JSON.parse` keeps it; every other
/// key is skipped unbuilt (no map of the whole manifest).
struct PackageTypeField(Option<serde_json::Value>);

impl<'de> serde::Deserialize<'de> for PackageTypeField {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = PackageTypeField;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a package.json object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<PackageTypeField, A::Error> {
                let mut declared = None;
                while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
                    match key.as_ref() {
                        "type" => declared = Some(map.next_value::<serde_json::Value>()?),
                        _ => { map.next_value::<serde::de::IgnoredAny>()?; }
                    }
                }
                Ok(PackageTypeField(declared))
            }
            // Any other JSON value declares no type, as `.get("type")` of it finds none.
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<PackageTypeField, A::Error> {
                while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(PackageTypeField(None))
            }
            fn visit_str<E>(self, _: &str) -> Result<PackageTypeField, E> { Ok(PackageTypeField(None)) }
            fn visit_bool<E>(self, _: bool) -> Result<PackageTypeField, E> { Ok(PackageTypeField(None)) }
            fn visit_i64<E>(self, _: i64) -> Result<PackageTypeField, E> { Ok(PackageTypeField(None)) }
            fn visit_u64<E>(self, _: u64) -> Result<PackageTypeField, E> { Ok(PackageTypeField(None)) }
            fn visit_f64<E>(self, _: f64) -> Result<PackageTypeField, E> { Ok(PackageTypeField(None)) }
            fn visit_unit<E>(self) -> Result<PackageTypeField, E> { Ok(PackageTypeField(None)) }
        }
        deserializer.deserialize_any(Visitor)
    }
}

fn package_type(package: std::path::PathBuf) -> PackageType {
    if let Some(known) = PACKAGE_TYPES.with(|types| types.borrow().get(package.as_os_str()).cloned()) {
        return known;
    }
    let read = || -> PackageType {
        let text = match std::fs::read_to_string(&package) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{}: {error}", package.display())),
        };
        let PackageTypeField(declared) = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(&text))
            .map_err(|_| format!("Invalid package config {}.", package.display()))?;
        match declared.as_ref() {
            Some(serde_json::Value::String(kind)) if kind == "module" => Ok(Some(Some(quench_runtime::SourceKind::Module))),
            Some(serde_json::Value::String(kind)) if kind == "commonjs" => Ok(Some(Some(quench_runtime::SourceKind::Script))),
            Some(serde_json::Value::String(_)) | None => Ok(Some(None)),
            Some(_) => Err(format!(
                "Invalid package config {}. \"type\" key must be a string",
                package.display()
            )),
        }
    };
    let known = read();
    PACKAGE_TYPES.with(|types| types.borrow_mut().insert(package.into_os_string(), known.clone()));
    known
}

/// A source file's text, replacing invalid UTF-8 as Node's decoder does. Valid text, nearly
/// every file, is checked by the standard library's faster validation and borrowed.
pub(crate) fn source_text(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => std::borrow::Cow::Borrowed(text),
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

fn detect_source_kind(text: &str) -> quench_runtime::SourceKind {
    let text = script_body(text);
    // The goal follows from the text alone, which parsing it (twice, for a module) costs a
    // whole compilation of: typescript.js (9 MB) was parsed on every load. It is kept in the
    // compile cache, keyed by the exact text, as a compiled program is.
    let entry = text_facts_cache().entry(DETECTED_KIND_NAME, &[text]);
    if let Some(kind) = entry.as_ref().and_then(detected_kind_in) {
        return kind;
    }
    let kind = detect_text_kind(text);
    if let Some(entry) = entry {
        entry.store(&[detected_kind_byte(kind)]);
    }
    kind
}

/// The parse goal an earlier detection of `text` kept in the compile cache, computing none.
fn cached_source_kind(text: &str) -> Option<quench_runtime::SourceKind> {
    text_facts_cache().entry(DETECTED_KIND_NAME, &[script_body(text)]).as_ref().and_then(detected_kind_in)
}

fn detected_kind_in(entry: &crate::host::compile_cache::CacheEntry) -> Option<quench_runtime::SourceKind> {
    entry.load().and_then(|bytes| detected_kind_of(bytes.as_ref().as_ref()))
}

/// The compile-cache name a detected parse goal is kept under.
const DETECTED_KIND_NAME: &str = "\0quench:detected-source-kind";

/// The cache facts derived from a file's text alone are kept in (its detected parse goal,
/// its static CommonJS exports): this build's compile cache, read from the environment as
/// the host's own is, since they are derived where no host is reachable.
pub(super) fn text_facts_cache() -> &'static crate::host::compile_cache::CompileCache {
    static CACHE: std::sync::OnceLock<crate::host::compile_cache::CompileCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(crate::host::compile_cache::CompileCache::from_environment)
}

/// Each parse goal's one-byte cache record.
const DETECTED_KIND_BYTES: [(quench_runtime::SourceKind, u8); 2] =
    [(quench_runtime::SourceKind::Script, 0), (quench_runtime::SourceKind::Module, 1)];

fn detected_kind_byte(kind: quench_runtime::SourceKind) -> u8 {
    DETECTED_KIND_BYTES.iter().find(|(known, _)| *known == kind).map(|(_, byte)| *byte).expect("every parse goal has a record")
}

fn detected_kind_of(bytes: &[u8]) -> Option<quench_runtime::SourceKind> {
    let [byte] = bytes else { return None };
    DETECTED_KIND_BYTES.iter().find(|(_, known)| known == byte).map(|(kind, _)| *kind)
}

/// Node's syntax detection of `text`: the CommonJS wrapper first, then ES module syntax.
/// Parses the text up to twice (the wrapper, then `module_syntax_kind`); callers that
/// already hold a failed wrapper compile use `goal_after_wrapper_syntax_error` instead.
fn detect_text_kind(text: &str) -> quench_runtime::SourceKind {
    #[cfg(not(feature = "source"))]
    {
        let _ = text;
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    {
    let wrapper = [WRAPPER_PREFIX, text, WRAPPER_SUFFIX].concat();
    if valid_source(&wrapper, oxc_span::SourceType::cjs()) {
        return quench_runtime::SourceKind::Script;
    }
    module_syntax_kind(text)
    }
}

/// The module-syntax step of Node's detection, once the CommonJS wrapper is ruled out:
/// `text` is an ES module when it parses as one (unambiguous) or is valid as `.mjs`.
#[cfg(feature = "source")]
fn module_syntax_kind(text: &str) -> quench_runtime::SourceKind {
    #[cfg(not(feature = "source"))]
    {
        let _ = text;
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    {
    let allocator = oxc_allocator::Allocator::default();
    let parsed =
        oxc_parser::Parser::new(&allocator, text, oxc_span::SourceType::unambiguous()).parse();
    if parsed.program.source_type.is_module() || valid_source(text, oxc_span::SourceType::mjs()) {
        quench_runtime::SourceKind::Module
    } else {
        quench_runtime::SourceKind::Script
    }
    }
}

/// The goal of `path` (text `text`, without the wrapper) after its CommonJS wrapper compile
/// failed with a syntax error. That compile already parsed the wrapper, so the wrapper is not
/// parsed again: only the module-syntax step decides. A `.ts` file's own module syntax decides
/// it instead (`typescript_has_module_syntax`): none known is a Script, anything else a Module,
/// since the wrapper just failed to compile.
/// Single parse order for a rejected wrapper: compile (`execute_module`) -> this step.
#[cfg(feature = "source")]
fn goal_after_wrapper_syntax_error(path: &Path, text: &str) -> quench_runtime::SourceKind {
    #[cfg(not(feature = "source"))]
    {
        let _ = (path, text);
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    {
    if path.extension().is_some_and(|extension| extension == "ts") {
        return match quench_runtime::Engine::typescript_has_module_syntax(text) {
            None => quench_runtime::SourceKind::Script,
            Some(_) => quench_runtime::SourceKind::Module,
        };
    }
    let kind = module_syntax_kind(text);
    if let Some(entry) = text_facts_cache().entry(DETECTED_KIND_NAME, &[text]) {
        entry.store(&[detected_kind_byte(kind)]);
    }
    kind
    }
}

/// The goal a failed CommonJS wrapper compile (`error`) leaves for `path` with body `text`:
/// a syntax failure decides by module syntax alone (`goal_after_wrapper_syntax_error`); an
/// unsupported compile keeps its error, so it is no ES module; a failure that is not a compile
/// diagnostic (a stack exhaustion, a host failure) decides by full detection, as before.
fn failed_wrapper_goal(error: &RootedError, path: &Path, text: &str) -> quench_runtime::SourceKind {
    // A wrapper fails to compile only where the source frontend links (`enable_dynamic_source`).
    super::source_route(|routes| routes.failed_wrapper_goal).map_or(quench_runtime::SourceKind::Script, |goal| goal(error, path, text))
}

pub(super) fn failed_wrapper_goal_parsed(error: &RootedError, path: &Path, text: &str) -> quench_runtime::SourceKind {
    // Without the front end no wrapper compile happens, and no text parses: a strict image
    // loads only the programs and module sources its build embedded.
    #[cfg(not(feature = "source"))]
    {
        let _ = (error, path, text);
        return quench_runtime::SourceKind::Script;
    }
    #[cfg(feature = "source")]
    match error.compile_failure() {
        Some(quench_runtime::CompileFailureKind::Syntax) => goal_after_wrapper_syntax_error(path, text),
        Some(quench_runtime::CompileFailureKind::Unsupported) => quench_runtime::SourceKind::Script,
        None => detect_source_kind_for_path(path, text),
    }
}

/// Holds one function's tree at a time: the whole tree of a large file (typescript.js, 9 MB)
/// with its semantic tables was the peak of loading it.
fn valid_source(source: &str, source_type: oxc_span::SourceType) -> bool {
    // Without the front end no text parses: a strict image loads only embedded programs.
    #[cfg(not(feature = "source"))]
    {
        let _ = (source, source_type);
        return false;
    }
    #[cfg(feature = "source")]
    quench_runtime::Engine::syntax_valid(source, source_type)
}

pub(super) fn initialize(context: &mut Context<'_>) -> Result<(), RootedError> {
    crate::modules::process_surface::initialize(context)?;
    let global = context.global_root()?;
    let process_key = context.string_rooted("process");
    let process = context.get_property_rooted(global, process_key)?;
    // `process.release` is its own group: Node's warning listener reads it, and it needs
    // none of the surface script.
    let release = context.host_function(crate::host::shared_vm::operation!("processReleaseInitialize"))?;
    context.define_lazy_data_properties_rooted(process, &[PROCESS_RELEASE], true, release)?;
    context.release_root(release);
    let initializer = context.host_function(crate::host::shared_vm::operation!("processSurfaceInitialize"))?;
    context.define_lazy_data_properties_rooted(
        process,
        crate::modules::process_surface::LAZY_MEMBERS,
        true,
        initializer,
    )?;
    context.release_root(initializer);
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_process_surface");
    context.scoped(crate::modules::buffer_shared_vm::install_global)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_buffer_global");
    crate::host::resident_pages::release_read_only_pages();
    context.scoped(install_shared_web_globals)?;
    context.scoped(crate::modules::util_lazy_shared_vm::install_lazy_globals)?;
    let global = context.global_root()?;
    // The process.getBuiltinModule bootstrap needs access to the host's
    // builtin loader in both Script and Module goals. Keep it under a private
    // global key so ESM does not acquire a user-visible global `require`.
    let bootstrap_filename =
        inline_directory(context)?.join(context.host_as::<crate::host::NodeHost>().inline_source.label());
    let bootstrap_require = create_require(context, &bootstrap_filename)?;
    set(context, global, BOOTSTRAP_REQUIRE, bootstrap_require)?;
    context.release_root(bootstrap_require);
    // Keep the host scheduler separate from Node's public queueMicrotask API.
    // Node's task_queues wrapper adds the AsyncResource lifecycle around each
    // callback, while internalBinding('task_queue') must remain a raw queue.
    let raw_queue_microtask = get(context, global, "queueMicrotask")?;
    let raw_queue_key = context.string_rooted("\0quench:queueMicrotaskRaw");
    context.define_data_property_rooted(global, raw_queue_key, raw_queue_microtask, false, false, true)?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    // Required by name, so its builder is marked here (`link_with_reached_operations`).
    let _ = crate::host::shared_vm::operation!("builtin:internal/process/task_queues");
    let task_queues_name = context.string_rooted("internal/process/task_queues");
    let undefined = context.undefined();
    let task_queues = context.call_rooted(require, undefined, &[task_queues_name])?;
    let queue_microtask = get(context, task_queues, "queueMicrotask")?;
    set(context, global, "queueMicrotask", queue_microtask)?;
    let export_values = context.host_function(crate::host::shared_vm::operation!("builtinExportValues"))?;
    let key = context.string_rooted(BUILTIN_EXPORT_VALUES);
    context.define_data_property_rooted(global, key, export_values, false, false, false)?;
    let instantiate_wasm = context.host_function(crate::host::shared_vm::operation!("esmWasmInstantiate"))?;
    let key = context.string_rooted(super::esm_wasm::INSTANTIATE);
    context.define_data_property_rooted(global, key, instantiate_wasm, false, false, false)?;
    context.scoped(install_performance_global)?;
    // `globalThis.crypto` installs through the crypto family's operation: an image whose
    // program never names crypto links `unlinked_operation` in its place, and no OpenSSL.
    #[cfg(quench_openssl_provider)]
    {
        let initialize = crate::host::shared_vm::operation!("cryptoGlobalInitialize");
        let _ = crate::host::shared_vm::call_linked(context, initialize, &[])?;
    }
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_primordials");
    // The SDK console reads its primordial snapshot. It loads on the first read of
    // `console`, inside the startup intrinsics, so it sees the original globals whatever a
    // preload or the entry script has done; most of a run that never logs never loads it.
    let initializer = context.host_function(crate::host::shared_vm::operation!("consoleGlobalInitialize"))?;
    context.define_lazy_data_properties_rooted(global, &["console"], false, initializer)?;
    // Capture once, after the last intrinsic definition and before any preload or entry.
    context.seal_startup_intrinsics();
    // Node exposes these web and timer globals as enumerable own properties.
    // The host bindings and several bootstrap polyfills use non-enumerable
    // descriptors by default, so normalize their public descriptors before
    // user preloads inspect globalThis. Node 26 also provides navigator by
    // default; retain the standard getter shape even when the engine lacks it.
    // Before the snapshot point: it reads nothing of the process.
    context.scoped(install_global_descriptors)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_global_descriptors");
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_console_global");
    crate::host::resident_pages::release_read_only_pages();
    if let Some(kind) = context.host_as::<crate::host::NodeHost>().building_snapshot {
        crate::host::startup_snapshot::preload(context, kind)?;
        let builtins = std::mem::take(&mut context.host_as::<crate::host::NodeHost>().snapshot_builtins);
        let names: Vec<&str> = builtins.iter().map(String::as_str).collect();
        let loaded = crate::host::startup_snapshot::preload_named(context, &names);
        context.host_as::<crate::host::NodeHost>().snapshot_builtins = builtins;
        return loaded;
    }
    finish_initialize(context)
}

/// The module record, globals and printing of an inline entry (`-e`, `-p`), as Node's
/// `evalScript` binds them (a source route: `HostSourceRoutes::inline_entry`).
pub(crate) fn install_inline_entry(context: &mut Context<'_>) -> Result<(), RootedError> {
    let filename = inline_directory(context)?.join(context.host_as::<crate::host::NodeHost>().inline_source.label());
    let module = module_record(context, &filename, None, false)?;
    let label = context.host_as::<crate::host::NodeHost>().inline_source.label();
    let label = context.string_rooted(label);
    set(context, module, "id", label)?;
    let global = context.global_root()?;
    for name in ["exports", "require"] {
        let value = get(context, module, name)?;
        set(context, global, name, value)?;
    }
    set(context, global, "module", module)?;
    set(context, global, "__filename", label)?;
    let dirname = context.string_rooted(".");
    set(context, global, "__dirname", dirname)?;
    #[cfg(quench_openssl_provider)]
    if context.host_as::<crate::host::NodeHost>().eval_crypto {
        crate::modules::eval_globals_shared_vm::bind_crypto(context)?;
    }
    if let Some(source) = context.host_as::<crate::host::NodeHost>().eval_print.take() {
        let name = context.host_as::<crate::host::NodeHost>().inline_source.compilation_name();
        crate::modules::eval_globals_shared_vm::print(context, &source, name)?;
    }
    Ok(())
}

/// The part of `initialize` after the startup snapshot point (`startup_snapshot`): what
/// this process's options, preloads and entry install.
pub(super) fn finish_initialize(context: &mut Context<'_>) -> Result<(), RootedError> {
    context.scoped(crate::modules::process_shared_vm::initialize_warning_policy)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_warning_policy");
    context.scoped(crate::modules::report_configuration_shared_vm::initialize_signal)?;
    // IPC and cluster startup precede all user preloads and synchronous entry.
    context.scoped(crate::modules::child_process_ipc_shared_vm::activate_process)?;
    context.scoped(initialize_cluster_worker)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_process_channels");
    let interactive = context.host_as::<crate::host::NodeHost>().commonjs_entry.is_none()
        && context
            .host_as::<crate::host::NodeHost>()
            .shared_state()
            .borrow()
            .exec_argv
            .iter()
            .any(|argument| matches!(argument.as_str(), "-i" | "--interactive"));
    if interactive {
        let start = super::source_route(|routes| routes.interactive)
            .ok_or_else(|| RootedError::host("this binary has no interactive REPL: it compiles no source"))?;
        context.scoped(start)?;
    }
    context.scoped(preload_modules)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_preloads");
    if context.host_as::<crate::host::NodeHost>().eval_builtin_globals {
        let install = super::source_route(|routes| routes.eval_globals)
            .ok_or_else(|| RootedError::host("this binary evaluates no source"))?;
        context.scoped(install)?;
    }
    if context.is_module()? {
        crate::aot::prefix::arm(context)?;
        return Ok(());
    }
    if let Some(entry) = context.host_as::<crate::host::NodeHost>().commonjs_entry.clone() {
        #[cfg(feature = "native-execution")]
        let filename = context.host_as::<crate::host::NodeHost>().module_path(&entry.path).map_err(|error| RootedError::host(error.to_string()))?;
        #[cfg(not(feature = "native-execution"))]
        let filename = std::fs::canonicalize(entry.path).map_err(|error| RootedError::host(error.to_string()))?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_entry_filename_ready");
        let module = builtin!(context, "module")?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_entry_module_ready");
        let run_main = get(context, module, "runMain")?;
        let filename = context.string_rooted(&filename.to_string_lossy());
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_entry_run_main_ready");
        crate::aot::prefix::arm(context)?;
        context.call_rooted(run_main, module, &[filename])?;
    } else {
        // An inline entry (`-e`, `-p`), which only a binary that compiles source runs.
        let install = super::source_route(|routes| routes.inline_entry)
            .ok_or_else(|| RootedError::host("this binary runs no inline source"))?;
        context.scoped(install)?;
    }
    Ok(())
}

/// CLI preloads execute in order through the ordinary CommonJS loader/cache.
fn preload_modules(context: &mut Context<'_>) -> Result<(), RootedError> {
    // The shared option parser combines NODE_OPTIONS with the invocation
    // arguments, preserving repeated --require flags in startup order.
    let requires = context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow()
        .cli_options
        .repeated_values()
        .find_map(|(name, values)| (name == "--require").then(|| values.to_vec()))
        .unwrap_or_default();
    let global = context.global_root()?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    let undefined = context.undefined();
    for specifier in requires {
        let specifier = context.string_rooted(&specifier);
        context.call_rooted(require, undefined, &[specifier])?;
    }
    Ok(())
}

/// Node's replaceable lazy globals (`defineReplaceableLazyAttribute`), each `(property,
/// module, export, enumerable)`: an accessor that loads the module on first read. The
/// `performance` global and the timeline classes, from `perf_hooks`.
const REPLACEABLE_LAZY_GLOBALS: &[(&str, &str, &str, bool)] = &[
    ("performance", "perf_hooks", "performance", true),
    ("PerformanceEntry", "perf_hooks", "PerformanceEntry", false),
    ("PerformanceMark", "perf_hooks", "PerformanceMark", false),
    ("PerformanceMeasure", "perf_hooks", "PerformanceMeasure", false),
    ("PerformanceObserver", "perf_hooks", "PerformanceObserver", false),
    ("PerformanceObserverEntryList", "perf_hooks", "PerformanceObserverEntryList", false),
    ("PerformanceResourceTiming", "perf_hooks", "PerformanceResourceTiming", false),
];

/// Each replaceable lazy global and the module it loads: an image links the builder of one
/// its program can read, which the getter reaches only by name (`aot::cli`).
pub(crate) fn replaceable_lazy_global_modules() -> impl Iterator<Item = (&'static str, &'static str)> {
    REPLACEABLE_LAZY_GLOBALS.iter().map(|&(name, module, _, _)| (name, module))
}

fn install_performance_global(context: &mut Context<'_>) -> Result<(), RootedError> {
    for &(name, module, export, enumerable) in REPLACEABLE_LAZY_GLOBALS {
        install_lazy_global(context, name, module, export, enumerable)?;
    }
    Ok(())
}

/// The globals each web polyfill defines, in definition order. They are lazy data properties
/// (as in Node), so a polyfill is evaluated only when script first observes one of its globals.
/// A member materializes writable, so a polyfill defining one read-only says so explicitly.
pub(crate) const WEB_STREAM_GLOBALS: &[&str] = &crate::modules::webstreams_shared_vm::GLOBALS;
// Blob/File are independent of Fetch. Importing buffer must not recursively
// load undici while the public Buffer binding is still being initialized.
pub(crate) const WEB_API_GLOBALS: &[&str] = &crate::modules::blob_shared_vm::GLOBALS;
/// The Fetch globals, and `MessageEvent`, which the same initializer defines.
pub(crate) const FETCH_API_GLOBALS: &[&str] = &[
    crate::modules::fetch_shared_vm::GLOBALS[0],
    crate::modules::fetch_shared_vm::GLOBALS[1],
    crate::modules::fetch_shared_vm::GLOBALS[2],
    crate::modules::fetch_shared_vm::GLOBALS[3],
    "MessageEvent",
];

fn install_shared_web_globals(context: &mut Context<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    for (operation, names) in [
        (crate::host::shared_vm::marked_operation!("webStreamsInitialize"), WEB_STREAM_GLOBALS),
        (crate::host::shared_vm::marked_operation!("webApisInitialize"), WEB_API_GLOBALS),
        (crate::host::shared_vm::marked_operation!("webFetchInitialize"), FETCH_API_GLOBALS),
        (crate::host::shared_vm::marked_operation!("webSocketInitialize"), &["WebSocket"]),
    ] {
        let names: Vec<&str> = names.iter().copied().filter(|name| web_global_enabled(context, name)).collect();
        let initializer = context.host_function(operation.id())?;
        context.define_lazy_data_properties_rooted(global, &names, false, initializer)?;
        context.release_root(initializer);
    }
    // `fetch`, enumerable as in Node, is built on its first read, as Node loads undici then.
    let initializer = context.host_function(crate::host::shared_vm::operation!("webFetchFunctionInitialize"))?;
    context.define_lazy_data_properties_rooted(global, &["fetch"], true, initializer)?;
    context.release_root(initializer);
    Ok(())
}

/// The WebSocket globals Node installs only under `--experimental-websocket`, on by default.
const WEBSOCKET_GLOBALS: [&str; 2] = ["WebSocket", "CloseEvent"];

/// Whether the process's options expose the web global `name` (Node's bootstrap gates the
/// WebSocket family on `--experimental-websocket`).
fn web_global_enabled(context: &mut Context<'_>, name: &str) -> bool {
    !WEBSOCKET_GLOBALS.contains(&name)
        || context.host_as::<crate::host::NodeHost>().shared_state().borrow().cli_options.enabled("--experimental-websocket")
}


/// `process.release`'s key and its members (`process.release.name` is Node's runtime name).
const PROCESS_RELEASE: &str = "release";
pub(crate) const RELEASE_MEMBERS: [(&str, &str); 3] = [("name", "node"), ("sourceUrl", ""), ("headersUrl", "")];

/// Defines `process.release`.
pub(super) fn initialize_process_release(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let process_key = context.string_rooted("process");
    let process = context.get_property_rooted(global, process_key)?;
    let release = context.object_rooted()?;
    for (name, value) in RELEASE_MEMBERS {
        let key = context.string_rooted(name);
        let value = context.string_rooted(value);
        context.define_data_property_rooted(release, key, value, true, true, true)?;
    }
    let key = context.string_rooted(PROCESS_RELEASE);
    context.define_data_property_rooted(process, key, release, true, true, true)?;
    Ok(context.undefined())
}


pub(crate) fn perf_hooks_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "perf_hooks")
}

pub(super) fn module_run_main(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(filename) = args.first().copied() else {
        return Err(RootedError::host("Module.runMain entry path is missing"));
    };
    let filename = context
        .string_text(filename)?
        .ok_or_else(|| RootedError::host("Module.runMain entry path is not a string"))?;
    let goal = context
        .host_as::<crate::host::NodeHost>()
        .commonjs_entry
        .as_ref()
        .map_or(EntryGoal::Node, |entry| entry.goal);
    let loaded = load(context, Path::new(&filename), None, goal)?;
    context.release_root(loaded);
    Ok(context.undefined())
}

pub(super) fn require(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let parent = context.host_function_data()?;
    require_for_module(context, parent, args)
}

pub(crate) fn require_for_module(
    context: &mut Context<'_>,
    parent: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let requested = specifier(context, args, Request::Require)?;
    let already_tracing = context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow()
        .module_require_trace_active;
    if already_tracing {
        return require_for_module_inner(context, parent, args);
    }
    let subscribed = context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow()
        .diagnostics
        .channels
        .get("tracing:module.require:start")
        .is_some_and(|subscribers| !subscribers.is_empty());
    if !subscribed {
        return require_for_module_inner(context, parent, args);
    }
    let parent_filename = get(context, parent, "filename")?;
    let event = context.object_rooted()?;
    let requested_value = context.string_rooted(&requested);
    set(context, event, "id", requested_value)?;
    context.release_root(requested_value);
    set(context, event, "parentFilename", parent_filename)?;
    context.release_root(parent_filename);
    context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow_mut()
        .module_require_trace_active = true;
    let start_publish = crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        "tracing:module.require:start",
        event,
    );
    if let Err(error) = start_publish {
        context
            .host_as::<crate::host::NodeHost>()
            .shared_state()
            .borrow_mut()
            .module_require_trace_active = false;
        context.release_root(event);
        return Err(error);
    }
    context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow_mut()
        .module_require_trace_active = false;

    context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow_mut()
        .module_require_trace_active = true;
    let result = require_for_module_inner(context, parent, args);
    context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow_mut()
        .module_require_trace_active = false;
    match result {
        Ok(exports) => {
            set(context, event, "result", exports)?;
            context
                .host_as::<crate::host::NodeHost>()
                .shared_state()
                .borrow_mut()
                .module_require_trace_active = true;
            let end_publish = crate::modules::diagnostics_channel_shared_vm::publish_named(
                context,
                "tracing:module.require:end",
                event,
            );
            context
                .host_as::<crate::host::NodeHost>()
                .shared_state()
                .borrow_mut()
                .module_require_trace_active = false;
            context.release_root(event);
            end_publish?;
            Ok(exports)
        }
        Err(error) => {
            if let Some(exception) = error.exception {
                set(context, event, "error", exception)?;
                context
                    .host_as::<crate::host::NodeHost>()
                    .shared_state()
                    .borrow_mut()
                    .module_require_trace_active = true;
                let _ = crate::modules::diagnostics_channel_shared_vm::publish_named(
                    context,
                    "tracing:module.require:error",
                    event,
                );
                let _ = crate::modules::diagnostics_channel_shared_vm::publish_named(
                    context,
                    "tracing:module.require:end",
                    event,
                );
            }
            context
                .host_as::<crate::host::NodeHost>()
                .shared_state()
                .borrow_mut()
                .module_require_trace_active = false;
            context.release_root(event);
            Err(error)
        }
    }
}

fn require_for_module_inner(
    context: &mut Context<'_>,
    parent: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Require)?;
    let parent_path = get(context, parent, "path")?;
    let api = module_parent_api(context)?;
    let paths = get(context, api, "relativePaths")?;
    let map_get = get(context, api, "mapGet")?;
    let mut directory_cache = context.call_rooted(map_get, paths, &[parent_path])?;
    if !context
        .rooted_value(directory_cache)
        .is_some_and(|value| value.is_undefined())
    {
        let resolved = get(context, directory_cache, &specifier)?;
        if let Some(filename) = context.string_text(resolved)? {
            record_hmr_load(context, Some(parent), Path::new(&filename), Some(&specifier))?;
            let cache = commonjs_cache(context)?;
            let cached = get(context, cache, &filename)?;
            if !context
                .rooted_value(cached)
                .is_some_and(|value| value.is_undefined())
            {
                if context
                    .host_as::<crate::host::NodeHost>()
                    .shared_state()
                    .borrow()
                    .active_esm_requires
                    .contains_key(&filename)
                {
                    return load(context, Path::new(&filename), Some(parent), EntryGoal::Node);
                }
                transition_child(context, parent, cached, ChildTransition::Attach)?;
                return get(context, cached, "exports");
            }
            delete_relative_resolution(context, directory_cache, &specifier)?;
        }
    }
    // Node's explicit node: spelling bypasses CommonJS cache substitutions.
    // Bare builtins participate in Module._cache just like resolved filenames.
    if !specifier.starts_with("node:")
        && !specifier.starts_with("internal/")
        && requested_builtin(context, &specifier).is_some()
    {
        let cache = commonjs_cache(context)?;
        let cached = get(context, cache, &specifier)?;
        if !context
            .rooted_value(cached)
            .is_some_and(|value| value.is_undefined())
        {
            transition_child(context, parent, cached, ChildTransition::Attach)?;
            return get(context, cached, "exports");
        }
    }
    // The `node:` scheme is reserved for built-ins. Do not fall through to
    // package/file resolution for an unknown `node:` specifier; Node reports
    // ERR_UNKNOWN_BUILTIN_MODULE for these (including node:internal/*).
    if specifier.starts_with("node:") && requested_builtin(context, &specifier).is_none() {
        let message = format!("No such built-in module: {specifier}");
        let error = context.error_rooted(&message)?;
        let code = context.string_rooted("ERR_UNKNOWN_BUILTIN_MODULE");
        set(context, error, "code", code)?;
        return Err(context.throw(error));
    }
    if specifier == "internal/bootstrap/realm" && internals_exposed(context) {
        return cached_native_binding(context, "\0native:internal/bootstrap/realm", crate::modules::bootstrap_realm_shared_vm::module);
    }
    match requested_builtin(context, &specifier) {
        Some(BuiltinModule::Process) => {
            return match context.host_as::<crate::host::NodeHost>().shared_state().borrow().process_module {
                Some(root) => Ok(root),
                _ => Err(RootedError::host(
                    "shared process module is not initialized",
                )),
            };
        }
        Some(BuiltinModule::UtilTypes) => {
            return cached_builtin(context, BuiltinModule::UtilTypes);
        }
        Some(BuiltinModule::InternalUrl) => {
            return cached_builtin(context, BuiltinModule::InternalUrl);
        }
        Some(
            module @ BuiltinModule::Internal(
                "_http_agent" | "_http_client" | "_http_common" | "_http_incoming" | "_http_outgoing" | "_http_server",
            ),
        ) => {
            return cached_builtin(context, module);
        }
        Some(BuiltinModule::Vm) => {
            return cached_builtin(context, BuiltinModule::Vm);
        }
        Some(BuiltinModule::Dgram) => {
            return cached_builtin(context, BuiltinModule::Dgram);
        }
        Some(BuiltinModule::InternalDgram) => {
            return uncached_builtin(context, "internal/dgram");
        }
        Some(BuiltinModule::InternalBlockList) => {
            return uncached_builtin(context, "internal/blocklist");
        }
        Some(BuiltinModule::InternalSocketAddress) => {
            return uncached_builtin(context, "internal/socketaddress");
        }
        Some(BuiltinModule::Assert) => {
            return uncached_builtin(context, "assert");
        }
        Some(BuiltinModule::AssertStrict) => {
            return uncached_builtin(context, "assert/strict");
        }
        Some(BuiltinModule::Path) => {
            return uncached_builtin(context, "path");
        }
        Some(BuiltinModule::PathPosix) => {
            return uncached_builtin(context, "path/posix");
        }
        Some(BuiltinModule::PathWin32) => {
            return uncached_builtin(context, "path/win32");
        }
        Some(BuiltinModule::Url) => {
            return cached_builtin(context, BuiltinModule::Url);
        }
        Some(BuiltinModule::Readline) => {
            return cached_builtin(context, BuiltinModule::Readline);
        }
        Some(BuiltinModule::StreamConsumers) => {
            return cached_builtin(context, BuiltinModule::StreamConsumers);
        }
        Some(BuiltinModule::Querystring) => {
            return cached_builtin(context, BuiltinModule::Querystring);
        }
        Some(BuiltinModule::Events) => {
            return cached_builtin(context, BuiltinModule::Events);
        }
        Some(BuiltinModule::Console) => {
            return cached_builtin(context, BuiltinModule::Console);
        }
        Some(BuiltinModule::Tty) => {
            return cached_builtin(context, BuiltinModule::Tty);
        }
        Some(BuiltinModule::Crypto) => {
            return cached_builtin(context, BuiltinModule::Crypto);
        }
        Some(BuiltinModule::Domain) => {
            return cached_builtin(context, BuiltinModule::Domain);
        }
        Some(BuiltinModule::Tls) => {
            return cached_builtin(context, BuiltinModule::Tls);
        }
        Some(BuiltinModule::V8) => {
            return cached_builtin(context, BuiltinModule::V8);
        }
        Some(BuiltinModule::Module) => {
            return cached_builtin(context, BuiltinModule::Module);
        }
        Some(BuiltinModule::AsyncHooks) => {
            return if specifier.strip_prefix("node:").unwrap_or(&specifier)
                == "internal/async_hooks"
            {
                uncached_builtin(context, "internal/async_hooks")
            } else {
                uncached_builtin(context, "async_hooks")
            };
        }
        Some(BuiltinModule::DiagnosticsChannel) => {
            return uncached_builtin(context, "diagnostics_channel");
        }
        Some(BuiltinModule::Dns) => {
            return cached_builtin(context, BuiltinModule::Dns);
        }
        Some(BuiltinModule::PerfHooks) => {
            return cached_builtin(context, BuiltinModule::PerfHooks);
        }
        Some(BuiltinModule::Zlib) => {
            return cached_builtin(context, BuiltinModule::Zlib);
        }
        Some(BuiltinModule::WebStreams) => {
            return cached_builtin(context, BuiltinModule::WebStreams);
        }
        Some(
            module @ (BuiltinModule::Fs
            | BuiltinModule::FsPromises
            | BuiltinModule::Net
            | BuiltinModule::Http
            | BuiltinModule::Os
            | BuiltinModule::Buffer
            | BuiltinModule::Stream
            | BuiltinModule::StreamPromises
            | BuiltinModule::Timers
            | BuiltinModule::InternalTimers
            | BuiltinModule::TimersPromises
            | BuiltinModule::NodeTest
            | BuiltinModule::NodeTestReporters
            | BuiltinModule::StringDecoder
            | BuiltinModule::WorkerThreads
            | BuiltinModule::Util
            | BuiltinModule::Sys
            | BuiltinModule::ChildProcess
            | BuiltinModule::InternalChildProcess
            | BuiltinModule::Https
            | BuiltinModule::Http2
            | BuiltinModule::DnsPromises
            | BuiltinModule::Inspector
            | BuiltinModule::Repl
            | BuiltinModule::Sea
            | BuiltinModule::Sqlite
            | BuiltinModule::Cluster
            | BuiltinModule::Wasi
            | BuiltinModule::TraceEvents),
        ) => {
            return cached_builtin(context, module);
        }
        Some(BuiltinModule::Internal("internal/histogram")) => {
            // Node's internal/histogram class is the implementation exported by
            // perf_hooks here. Keep both require paths on the same constructor
            // so instanceof checks agree across the public and internal APIs.
            return cached_builtin(context, BuiltinModule::PerfHooks);
        }
        Some(module @ BuiltinModule::Internal(_)) => {
            return cached_builtin(context, module);
        }
        None => {}
    }
    let filename = resolve_filename(context, &specifier, parent)?;
    if context
        .rooted_value(directory_cache)
        .is_some_and(|value| value.is_undefined())
    {
        directory_cache = context.null_object_rooted()?;
        let map_set = get(context, api, "mapSet")?;
        context.call_rooted(map_set, paths, &[parent_path, directory_cache])?;
    }
    load_with_resolution(
        context,
        &filename,
        Some(parent),
        EntryGoal::Node,
        Some((directory_cache, &specifier)),
    )
}

/// Defines the global `console` (`console_shared_vm::facade`).
pub(crate) fn initialize_console_global(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let console = crate::modules::console_shared_vm::facade(context)?;
    let global = context.global_root()?;
    let key = context.string_rooted("console");
    context.define_data_property_rooted(global, key, console, true, false, true)?;
    Ok(context.undefined())
}

/// A require capability installed only in a configured SDK module wrapper.
/// Public module.filename mutation cannot grant access to the timer adapter.
/// The private global through which a builtin's ESM facade reads its exports.
pub(crate) const BUILTIN_EXPORT_VALUES: &str = "\0quench:builtinExportValues";

/// The values of a builtin module's named exports (`args`: the module and the export names),
/// aligned with the names. As lib/internal/bootstrap/realm.js `syncExports` does, each is read
/// with `getOwn` (absent own property: `undefined`), in the order the module lists its own
/// enumerable keys, then the names it does not list.
pub(crate) fn builtin_export_values(
    context: &mut Context<'_>, _: RootId, args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let module = args.first().copied().unwrap_or(undefined);
    let names = args.get(1).copied().unwrap_or(undefined);
    let listener = args.get(2).copied().unwrap_or(undefined);
    let count = get(context, names, "length")?;
    let count = context.to_number(count)? as usize;
    let mut wanted = Vec::with_capacity(count);
    for index in 0..count {
        let name = get(context, names, &index.to_string())?;
        wanted.push(context.string_text(name)?.unwrap_or_default());
    }
    let mut values = vec![None; count];
    // A pending lazy member stays pending: the facade binds its pending value, which
    // resolves on first read, and `listener` receives the member's value when it materializes.
    for key in context.enumerable_own_keys_rooted(module, false, false)? {
        let Some(text) = context.string_text(key)? else { continue };
        if let Some(index) = wanted.iter().position(|name| *name == text) {
            values[index] = Some(match context.pending_lazy_data_property_rooted(module, key, listener, index as u32)? {
                Some(pending) => pending,
                None => context.get_property_rooted(module, key)?,
            });
        }
    }
    for (index, name) in wanted.iter().enumerate() {
        if values[index].is_some() { continue; }
        let key = context.string_rooted(name);
        if let Some(pending) = context.pending_lazy_data_property_rooted(module, key, listener, index as u32)? {
            values[index] = Some(pending);
            continue;
        }
        let descriptor = context.own_property_descriptor_rooted(module, key)?;
        let own = !context.rooted_value(descriptor).is_some_and(|value| value.is_undefined());
        values[index] = Some(if own { context.get_property_rooted(module, key)? } else { undefined });
    }
    let values = values.into_iter().map(|value| value.unwrap_or(undefined)).collect::<Vec<_>>();
    context.array_rooted(&values)
}

/// `require.resolve(request, options)`: `Module._resolveFilename(request, module, false, options)`.
pub(super) fn resolve(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Resolve)?;
    let parent = context.host_function_data()?;
    let lookup = lookup_paths(context, args.get(1).copied())?;
    resolve_request(context, &specifier, parent, lookup.as_deref())
}

/// `require.resolve.paths(request)`: `Module._resolveLookupPaths(request, module)`. A builtin
/// has none; a relative request resolves from its parent's directory; any other searches the
/// parent's `node_modules` chain, then the global paths.
pub(super) fn resolve_paths(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Resolve)?;
    if requested_builtin(context, &specifier).is_some() {
        return Ok(context.null());
    }
    let parent = context.host_function_data()?;
    let filename = get(context, parent, "filename")?;
    let filename = context.string_text(filename)?;
    let paths: Vec<String> = if is_relative_request(&specifier) {
        let directory = filename
            .as_deref()
            .and_then(|filename| Path::new(filename).parent())
            .map_or_else(|| ".".to_owned(), |directory| directory.to_string_lossy().into_owned());
        vec![directory]
    } else {
        let parent_paths = get(context, parent, "paths")?;
        let mut paths = Vec::new();
        if context.is_array_rooted(parent_paths)? {
            let length = get(context, parent_paths, "length")?;
            for index in 0..context.to_number(length)? as usize {
                let path = get(context, parent_paths, &index.to_string())?;
                paths.push(context.to_string(path)?);
            }
        }
        paths.extend(
            crate::modules::module_shared_vm::global_paths()
                .iter()
                .map(|path| path.to_string_lossy().into_owned()),
        );
        paths
    };
    let paths = paths.iter().map(|path| context.string_rooted(path)).collect::<Vec<_>>();
    context.array_rooted(&paths)
}

/// `_resolveLookupPaths`' relative request: a `.` followed by nothing, `.` or `/`.
fn is_relative_request(specifier: &str) -> bool {
    let mut characters = specifier.chars();
    characters.next() == Some('.') && matches!(characters.next(), None | Some('.' | '/'))
}

/// `options.paths` of `Module._resolveFilename`, each element passed through `path.resolve`.
/// Options that are not an object, or have no `paths`, resolve from the parent.
fn lookup_paths(context: &mut Context<'_>, options: Option<RootId>) -> Result<Option<Vec<PathBuf>>, RootedError> {
    let Some(options) = options else { return Ok(None) };
    if !context.is_object_rooted(options)? || context.is_callable_rooted(options)? {
        return Ok(None);
    }
    let paths = get(context, options, "paths")?;
    if context.rooted_value(paths).is_some_and(|value| value.is_undefined()) {
        return Ok(None);
    }
    if !context.is_array_rooted(paths)? {
        return Err(crate::modules::util_shared_vm::argument_value_error(context, paths, "options.paths", "is invalid")?);
    }
    let path = crate::modules::path_shared_vm::module(context)?;
    let resolve = get(context, path, "resolve")?;
    let length = get(context, paths, "length")?;
    let mut directories = Vec::new();
    for index in 0..context.to_number(length)? as usize {
        let entry = get(context, paths, &index.to_string())?;
        let resolved = context.call_rooted(resolve, path, &[entry])?;
        directories.push(PathBuf::from(context.to_string(resolved)?));
    }
    Ok(Some(directories))
}

pub(crate) fn resolve_from_parent(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let specifier = specifier(context, args, Request::Resolve)?;
    if requested_builtin(context, &specifier).is_some() {
        return Ok(context.string_rooted(&specifier));
    }
    let parent = match args.get(1).copied() {
        Some(parent) if context.truthy_rooted(parent)? => parent,
        _ => {
            let filename = inline_directory(context)?.join("noop.js");
            module_record(context, &filename, None, false)?
        }
    };
    let lookup = lookup_paths(context, args.get(3).copied())?;
    resolve_request(context, &specifier, parent, lookup.as_deref())
}

fn resolve_request(
    context: &mut Context<'_>,
    specifier: &str,
    parent: RootId,
    lookup: Option<&[PathBuf]>,
) -> Result<RootId, RootedError> {
    if requested_builtin(context, specifier).is_some() {
        return Ok(context.string_rooted(specifier));
    }
    let filename = resolve_filename_in(context, specifier, parent, lookup)?;
    Ok(context.string_rooted(&filename.to_string_lossy()))
}

#[derive(Clone, Copy)]
enum BuiltinModule {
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
            crate::modules::module_shared_vm::BUILTIN_MODULES.contains(&name).then(|| listed(name)).flatten()
        })
    }

    /// The builder key of a builtin with no shared cache entry (`uncached_builtin`), as
    /// `specifier` names it.
    fn uncached_key(self, specifier: &str) -> Option<&'static str> {
        Some(match self {
            Self::Assert => "assert",
            Self::AssertStrict => "assert/strict",
            Self::Path => "path",
            Self::PathPosix => "path/posix",
            Self::PathWin32 => "path/win32",
            Self::AsyncHooks if specifier.trim_start_matches("node:") == "internal/async_hooks" => "internal/async_hooks",
            Self::AsyncHooks => "async_hooks",
            Self::DiagnosticsChannel => "diagnostics_channel",
            Self::InternalDgram => "internal/dgram",
            Self::InternalBlockList => "internal/blocklist",
            Self::InternalSocketAddress => "internal/socketaddress",
            _ => return None,
        })
    }

    fn cache_key(self) -> Option<&'static str> {
        match self {
            Self::Internal(name) => Some(name),
            Self::Fs => Some("fs"),
            Self::FsPromises => Some("fs/promises"),
            Self::Net => Some("net"),
            Self::Http => Some("http"),
            Self::Os => Some("os"),
            Self::Buffer => Some("buffer"),
            Self::Stream => Some("stream"),
            Self::StreamPromises => Some("stream/promises"),
            Self::WebStreams => Some("stream/web"),
            Self::StringDecoder => Some("string_decoder"),
            Self::WorkerThreads => Some("worker_threads"),
            Self::Util => Some("util"),
            Self::Sys => Some("sys"),
            Self::UtilTypes => Some("util/types"),
            Self::Timers => Some("timers"),
            Self::InternalTimers => Some("internal/timers"),
            Self::TimersPromises => Some("timers/promises"),
            Self::NodeTest => Some("node:test"),
            Self::NodeTestReporters => Some("node:test/reporters"),
            Self::ChildProcess => Some("child_process"),
            Self::InternalChildProcess => Some("internal/child_process"),
            Self::Url => Some("url"),
            Self::Querystring => Some("querystring"),
            Self::Readline => Some("readline"),
            Self::StreamConsumers => Some("stream/consumers"),
            Self::Events => Some("events"),
            Self::Console => Some("console"),
            Self::Tty => Some("tty"),
            Self::Crypto => Some("crypto"),
            Self::Domain => Some("domain"),
            Self::Tls => Some("tls"),
            Self::V8 => Some("v8"),
            Self::Module => Some("module"),
            Self::Dns => Some("dns"),
            Self::Dgram => Some("dgram"),
            Self::Https => Some("https"),
            Self::Http2 => Some("http2"),
            Self::DnsPromises => Some("dns/promises"),
            Self::Vm => Some("vm"),
            Self::Inspector => Some("inspector"),
            Self::Repl => Some("repl"),
            Self::Sea => Some("sea"),
            Self::Sqlite => Some("sqlite"),
            Self::Cluster => Some("cluster"),
            Self::Wasi => Some("wasi"),
            Self::TraceEvents => Some("trace_events"),
            Self::PerfHooks => Some("perf_hooks"),
            Self::Zlib => Some("zlib"),
            Self::InternalUrl => Some("internal/url"),
            Self::AsyncHooks | Self::DiagnosticsChannel | Self::Process | Self::Assert | Self::AssertStrict
            | Self::Path | Self::PathPosix | Self::PathWin32 | Self::InternalDgram | Self::InternalBlockList
            | Self::InternalSocketAddress => None,
        }
    }
}

/// Whether scripts can require Node's internal modules (`--expose-internals`).
fn internals_exposed(context: &mut Context<'_>) -> bool {
    context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow()
        .cli_options
        .enabled("--expose-internals")
}

fn requested_builtin(context: &mut Context<'_>, specifier: &str) -> Option<BuiltinModule> {
    let builtin = BuiltinModule::from_specifier(specifier)?;
    if matches!(builtin, BuiltinModule::InternalTimers | BuiltinModule::Internal("internal/options")) && !internals_exposed(context) {
        None
    } else {
        Some(builtin)
    }
}

pub(crate) fn is_builtin_specifier(specifier: &str) -> bool {
    BuiltinModule::from_specifier(specifier).is_some()
}

/// Each loadable builtin under its bare name (internal modules included); a public builtin's
/// `node:` form is derived (`from_specifier`), so only `node:`-only modules carry the prefix here.
const BUILTIN_SPECIFIERS: &[(&str, BuiltinModule)] = &[
    // Node's legacy stream entry points export the class their internal module exports.
    ("_stream_duplex", BuiltinModule::Internal("internal/streams/duplex")),
    ("_stream_passthrough", BuiltinModule::Internal("internal/streams/passthrough")),
    ("_stream_readable", BuiltinModule::Internal("internal/streams/readable")),
    ("_stream_transform", BuiltinModule::Internal("internal/streams/transform")),
    ("_stream_wrap", BuiltinModule::Internal("_stream_wrap")),
    ("_stream_writable", BuiltinModule::Internal("internal/streams/writable")),
    ("internal/options", BuiltinModule::Internal("internal/options")),
    ("node:internal/options", BuiltinModule::Internal("internal/options")),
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
    ("internal/worker", BuiltinModule::Internal("internal/worker")),
    ("internal/streams/readable", BuiltinModule::Internal("internal/streams/readable")),
    ("internal/streams/writable", BuiltinModule::Internal("internal/streams/writable")),
    ("internal/streams/duplex", BuiltinModule::Internal("internal/streams/duplex")),
    ("internal/streams/transform", BuiltinModule::Internal("internal/streams/transform")),
    ("internal/streams/passthrough", BuiltinModule::Internal("internal/streams/passthrough")),
    ("internal/streams/end-of-stream", BuiltinModule::Internal("internal/streams/end-of-stream")),
    ("internal/streams/legacy", BuiltinModule::Internal("internal/streams/legacy")),
    ("internal/streams/state", BuiltinModule::Internal("internal/streams/state")),
    ("internal/streams/utils", BuiltinModule::Internal("internal/streams/utils")),
    ("internal/streams/destroy", BuiltinModule::Internal("internal/streams/destroy")),
    ("internal/streams/pipeline", BuiltinModule::Internal("internal/streams/pipeline")),
    ("internal/streams/add-abort-signal", BuiltinModule::Internal("internal/streams/add-abort-signal")),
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

fn builtin_cache_key(builtin: BuiltinModule) -> Result<String, RootedError> {
    let canonical = builtin.cache_key()
        .ok_or_else(|| RootedError::host("builtin module has no canonical cache key"))?;
    Ok(format!("\0builtin:{canonical}"))
}

/// Rebind process-dependent state without loading an otherwise unused module.
pub(super) fn refresh_module_paths(context: &mut Context<'_>) -> Result<(), RootedError> {
    let key = builtin_cache_key(BuiltinModule::Module)?;
    let module = context.host_as::<crate::host::NodeHost>().shared_state().borrow().builtin_cache.get(&key).copied();
    if let Some(module) = module {
        crate::modules::module_shared_vm::install_global_paths(context, module)?;
    }
    Ok(())
}

/// The builtin `key` names (its `BuiltinModule::cache_key`), built on first use by host
/// operation `builtin:KEY`, which the naming code marks (`shared_vm::MarkedOperation`).
macro_rules! builtin {
    ($context:expr, $key:literal) => {
        $crate::host::shared_vm::commonjs::keyed_builtin($context, $key, $crate::host::shared_vm::operation!(concat!("builtin:", $key)))
    };
}
pub(crate) use builtin;

/// A builtin named only as the code runs (`require`, a lazy global's module): an image keeps
/// the builders of the builtins its program names (`aot::cli`), so its builder is found by name.
fn cached_builtin(
    context: &mut Context<'_>,
    builtin: BuiltinModule,
) -> Result<RootId, RootedError> {
    let key = builtin.cache_key()
        .ok_or_else(|| RootedError::host("builtin module has no canonical cache key"))?;
    let operation = builtin_operation(key)
        .ok_or_else(|| RootedError::host(format!("node:{key} has no builder")))?;
    keyed_builtin(context, key, operation)
}

/// The builtin `key` (a module with no shared cache entry: it keeps its own, or makes a fresh
/// object) built by its builder operation, so `require` links only the builders a program reaches.
fn uncached_builtin(context: &mut Context<'_>, key: &str) -> Result<RootId, RootedError> {
    let operation = builtin_operation(key).ok_or_else(|| RootedError::host(format!("node:{key} has no builder")))?;
    let build = context.host_as::<crate::host::NodeHost>().capabilities.operations[operation.0 as usize];
    let undefined = context.undefined();
    build(context, undefined, &[])
}

/// The host operation that builds the builtin `key` names, if any.
pub(crate) fn builtin_operation(key: &str) -> Option<quench_runtime::HostFunctionId> {
    named_operation(&format!("builtin:{key}"))
}

/// The name operation `id` is registered as.
pub(crate) fn operation_name(id: u32) -> &'static str {
    super::OPERATION_DESCRIPTORS.get(id as usize).map_or("", |descriptor| descriptor.name)
}

/// The builder operations of every internal binding (`binding:NAME`).
pub(crate) fn binding_operations() -> impl Iterator<Item = quench_runtime::HostFunctionId> {
    super::OPERATION_DESCRIPTORS.iter().enumerate().filter(|(_, descriptor)| descriptor.name.starts_with("binding:"))
        .map(|(index, _)| quench_runtime::HostFunctionId(index as u32))
}

/// The host operation registered as `name`, found as the code runs: a call through it links
/// nothing, so the image keeps it only where something marks it.
pub(crate) fn named_operation(name: &str) -> Option<quench_runtime::HostFunctionId> {
    super::OPERATION_DESCRIPTORS.iter().position(|descriptor| descriptor.name == name)
        .map(|index| quench_runtime::HostFunctionId(index as u32))
}

/// The builder operation of the builtin `specifier` names, if any (`aot::cli` keeps it).
pub(crate) fn builtin_operation_of(specifier: &str) -> Option<quench_runtime::HostFunctionId> {
    let module = BuiltinModule::from_specifier(specifier)?;
    module.cache_key().or_else(|| module.uncached_key(specifier)).and_then(builtin_operation)
}

/// The builtin `key` when the image links its builder, else `None`: named without marking its
/// builder, for a start that only a program naming the builtin can reach.
fn linked_builtin(context: &mut Context<'_>, key: &str) -> Result<Option<RootId>, RootedError> {
    let Some(operation) = builtin_operation(key) else {
        return Ok(None);
    };
    let callback = context.host_as::<crate::host::NodeHost>().capabilities.operations[operation.0 as usize];
    if std::ptr::fn_addr_eq(callback, crate::host::unlinked_operation as quench_runtime::HostCallback) {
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
    let roots = context.host_as::<crate::host::NodeHost>().shared_state();
    if let Some(module) = roots.borrow().builtin_cache.get(&key).copied() {
        return Ok(module);
    }

    let build = context.host_as::<crate::host::NodeHost>().capabilities.operations[operation.0 as usize];
    let module = host_load(|| {
        HOST_LOADS.with(|loads| loads.compiled.set(true));
        context.with_startup_intrinsics(|context| {
            let undefined = context.undefined();
            build(context, undefined, &[])
        })
    })?;
    let retained = context.retain(module)?;
    let previous = roots.borrow_mut().builtin_cache.insert(key, retained);
    if let Some(previous) = previous { context.release_root(previous); }
    Ok(module)
}

/// One lifetime owner for native binding objects shared by configured libraries.
pub(crate) fn cached_native_binding(
    context: &mut Context<'_>,
    key: &'static str,
    build: impl FnOnce(&mut Context<'_>) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    let shared = context.host_as::<crate::host::NodeHost>().shared_state();
    if let Some(value) = shared.borrow().builtin_cache.get(key).copied() {
        return Ok(value);
    }
    let value = build(context)?;
    let retained = context.retain(value)?;
    shared
        .borrow_mut()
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
    crate::modules::node_errors_shared_vm::decorate_error(context, error, "ERR_UNKNOWN_BUILTIN_MODULE")?;
    Err(context.throw(error))
}


/// Runs a load of host code: a library module or a builtin the host builds. A load on first
/// use compiles after the entry's compilation released the pages compiling touches; they are
/// released again once the outermost load ends, if any load inside it compiled, at most once
/// per `LOAD_RELEASE_INTERVAL` (`release_read_only_pages_after_load`).
fn host_load<T>(load: impl FnOnce() -> T) -> T {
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
struct HostLoads {
    depth: std::cell::Cell<u32>,
    compiled: std::cell::Cell<bool>,
}

thread_local! {
    static HOST_LOADS: HostLoads = const {
        HostLoads { depth: std::cell::Cell::new(0), compiled: std::cell::Cell::new(false) }
    };
}

pub(crate) fn module_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "module")
}

pub(crate) fn zlib_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "zlib")
}

/// `zlib`, found by name (`cached_builtin`): a compression stream builds it, which an image
/// keeps where its program can name one (`aot::cli`), so building every web stream class marks
/// no compressor.
pub(crate) fn zlib_module_named(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    cached_builtin(context, BuiltinModule::Zlib)
}

pub(crate) fn stream_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "stream")
}

/// `internalBinding/http2`'s binding, built by the module.
pub(crate) fn http2_binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::http2_shared_vm::binding(context)
}

pub(crate) fn cares_binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "internalBinding/cares_wrap")
}

pub(crate) fn fs_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "fs")
}

pub(crate) fn buffer_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "buffer")
}

pub(crate) fn readline_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "readline")
}

pub(crate) fn util_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "util")
}

pub(crate) fn timers_promises_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "timers/promises")
}

pub(crate) fn crypto_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "crypto")
}

pub(crate) fn http_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "http")
}

pub(crate) fn https_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "https")
}

pub(crate) fn http2_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "http2")
}

pub(crate) fn tls_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "tls")
}

pub(crate) fn net_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "net")
}

pub(crate) fn vm_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "vm")
}

pub(crate) fn console_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "console")
}

pub(crate) fn child_process_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "child_process")
}

pub(crate) fn dns_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "dns")
}

pub(crate) fn events_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "events")
}

pub(crate) fn path_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::path_shared_vm::module(context)
}

pub(crate) fn url_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "url")
}

/// Private namespaces project the same original objects as the public globals.
/// `constants` (lib/constants.js): os's dlopen, errno, priority and signal constants, fs's
/// and crypto's, as one frozen object.
fn constants_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let os = builtin!(context, "os")?;
    let os = get(context, os, "constants")?;
    let mut sources = Vec::new();
    for group in ["dlopen", "errno", "priority", "signals"] {
        sources.push(get(context, os, group)?);
    }
    let fs = builtin!(context, "fs")?;
    sources.push(get(context, fs, "constants")?);
    #[cfg(quench_openssl_provider)]
    {
        let crypto = builtin!(context, "crypto")?;
        sources.push(get(context, crypto, "constants")?);
    }
    let module = context.object_rooted()?;
    for source in sources {
        for key in context.enumerable_own_keys_rooted(source, false, true)? {
            let value = context.get_property_rooted(source, key)?;
            context.define_data_property_rooted(module, key, value, false, true, false)?;
        }
    }
    context.prevent_extensions_rooted(module)?;
    Ok(module)
}

fn native_global_namespace(
    context: &mut Context<'_>,
    names: &[&str],
) -> Result<RootId, RootedError> {
    context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        let module = context.object_rooted()?;
        for name in names {
            let value = match context.startup_data_property_rooted(global, name) {
                Some(original) => original,
                None => get(context, global, name)?,
            };
            let key = context.string_rooted(name);
            context.define_data_property_rooted(module, key, value, true, true, true)?;
        }
        Ok(module)
    })
}

fn task_queues_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let raw_queue_key = context.string_rooted("\0quench:queueMicrotaskRaw");
    let raw_enqueue = context.get_property_rooted(global, raw_queue_key)?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    let state = context.null_object_rooted()?;
    set(context, state, "enqueue", raw_enqueue)?;
    set(context, state, "require", require)?;
    let queue = context.host_function_named_with_data(crate::host::shared_vm::operation!("taskQueueMicrotask"), "queueMicrotask", state)?;
    let module = context.object_rooted()?;
    set(context, module, "queueMicrotask", queue)?;
    Ok(module)
}

/// The web and timer globals Node defines enumerable (`fetch` is defined so, lazily).
const ENUMERABLE_GLOBALS: &[&str] = &[
    "queueMicrotask", "clearImmediate", "clearInterval", "clearTimeout", "setImmediate",
    "setInterval", "setTimeout", "structuredClone", "crypto", "performance",
];

/// Node's global descriptors: `ENUMERABLE_GLOBALS` enumerable, a `navigator` getter, and
/// `globalThis[Symbol.toStringTag]` as `'global'`.
fn install_global_descriptors(context: &mut Context<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let yes = context.boolean(true);
    for name in ENUMERABLE_GLOBALS {
        let key = context.string_rooted(name);
        let descriptor = context.own_property_descriptor_rooted(global, key)?;
        if !context.is_object_rooted(descriptor)? {
            continue;
        }
        let enumerable = get(context, descriptor, "enumerable")?;
        if !context.truthy_rooted(enumerable)? {
            set(context, descriptor, "enumerable", yes)?;
            context.define_property_descriptor_rooted(global, key, descriptor)?;
        }
    }
    let key = context.string_rooted("navigator");
    let existing = context.own_property_descriptor_rooted(global, key)?;
    if !context.is_object_rooted(existing)? {
        let getter = context.host_function_named(crate::host::shared_vm::operation!("navigatorGet"), "get navigator")?;
        let descriptor = context.null_object_rooted()?;
        set(context, descriptor, "get", getter)?;
        set(context, descriptor, "enumerable", yes)?;
        set(context, descriptor, "configurable", yes)?;
        context.define_property_descriptor_rooted(global, key, descriptor)?;
    }
    let symbol = get(context, global, "Symbol")?;
    let tag = get(context, symbol, "toStringTag")?;
    let own = context.own_property_descriptor_rooted(global, tag)?;
    if !context.is_object_rooted(own)? {
        let value = context.string_rooted("global");
        context.define_data_property_rooted(global, tag, value, false, false, true)?;
    }
    Ok(())
}

/// `navigator`'s getter: one object whose `userAgent` names the Node major version.
pub(crate) fn navigator_get(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    const CACHE: &str = "\0builtin:navigator";
    let shared = context.host_as::<crate::host::NodeHost>().shared_state();
    if let Some(navigator) = shared.borrow().builtin_cache.get(CACHE).copied() {
        return Ok(navigator);
    }
    let major = crate::modules::process_state::NODE_VERSION.split('.').next().unwrap_or_default();
    let navigator = context.object_rooted()?;
    let agent = context.string_rooted(&format!("Node.js/{major}"));
    set(context, navigator, "userAgent", agent)?;
    let navigator = context.retain(navigator)?;
    shared.borrow_mut().builtin_cache.insert(CACHE.to_owned(), navigator);
    Ok(navigator)
}

/// A replaceable global whose getter loads `module` on first access and reads its `export`;
/// assigning it replaces the value, as Node's lazy bootstrap globals do.
pub(crate) fn install_lazy_global(
    context: &mut Context<'_>,
    name: &str,
    module: &str,
    export: &str,
    enumerable: bool,
) -> Result<(), RootedError> {
    let slot = context.null_object_rooted()?;
    let module_name = context.string_rooted(module);
    set(context, slot, "module", module_name)?;
    let export_name = context.string_rooted(export);
    set(context, slot, "export", export_name)?;
    let getter = context.host_function_named_with_data(crate::host::shared_vm::operation!("lazyGlobalGet"), &format!("get {name}"), slot)?;
    let setter = context.host_function_named_with_data(crate::host::shared_vm::operation!("lazyGlobalSet"), &format!("set {name}"), slot)?;
    let descriptor = context.null_object_rooted()?;
    set(context, descriptor, "get", getter)?;
    set(context, descriptor, "set", setter)?;
    let enumerable = context.boolean(enumerable);
    set(context, descriptor, "enumerable", enumerable)?;
    let yes = context.boolean(true);
    set(context, descriptor, "configurable", yes)?;
    let global = context.global_root()?;
    let key = context.string_rooted(name);
    context.define_property_descriptor_rooted(global, key, descriptor)?;
    Ok(())
}

/// A lazy global's getter.
pub(crate) fn lazy_global_get(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let slot = context.host_function_data()?;
    if context.has_own_property_rooted(slot, "value")? {
        return get(context, slot, "value");
    }
    let global = context.global_root()?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    let module = get(context, slot, "module")?;
    let undefined = context.undefined();
    let exports = context.call_rooted(require, undefined, &[module])?;
    let export = get(context, slot, "export")?;
    let value = context.get_property_rooted(exports, export)?;
    set(context, slot, "value", value)?;
    Ok(value)
}

/// A lazy global's setter.
pub(crate) fn lazy_global_set(context: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let slot = context.host_function_data()?;
    let value = match args.first() {
        Some(value) => *value,
        None => context.undefined(),
    };
    set(context, slot, "value", value)?;
    Ok(context.undefined())
}

/// `queueMicrotask(callback)`: with no context to carry the callback is the microtask itself, else it
/// runs in a `Microtask` AsyncResource's scope, destroyed after it; async_hooks loads on the first
/// such callback. A non-function throws `ERR_INVALID_ARG_TYPE`, as Node's `validateFunction` does.
pub(crate) fn queue_microtask(context: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let state = context.host_function_data()?;
    let undefined = context.undefined();
    let callback = args.first().copied().unwrap_or(undefined);
    crate::modules::async_hooks_public::validate_function(context, callback, "callback")?;
    // Node's fast path (`internal/process/task_queues`): the callback itself is the microtask.
    if !crate::modules::async_hooks_public::microtask_carries_context(context)? {
        return context.queue_microtask_rooted(callback, &[]).map(|()| undefined);
    }
    let enqueue = get(context, state, "enqueue")?;
    let mut resource_class = get(context, state, "AsyncResource")?;
    if context.rooted_value(resource_class).is_some_and(|value| value.is_undefined()) {
        let require = get(context, state, "require")?;
        let name = context.string_rooted("async_hooks");
        let hooks = context.call_rooted(require, undefined, &[name])?;
        resource_class = get(context, hooks, "AsyncResource")?;
        set(context, state, "AsyncResource", resource_class)?;
    }
    let options = context.object_rooted()?;
    let yes = context.boolean(true);
    set(context, options, "requireManualDestroy", yes)?;
    let kind = context.string_rooted("Microtask");
    let resource = context.construct_rooted(resource_class, resource_class, &[kind, options])?;
    set(context, resource, "callback", callback)?;
    let job = context.host_function_with_data(crate::host::shared_vm::operation!("taskQueueMicrotaskJob"), resource)?;
    context.call_rooted(enqueue, undefined, &[job])
}

/// A queued microtask: runs its callback in its resource's scope.
pub(crate) fn queue_microtask_job(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let resource = context.host_function_data()?;
    let run = context.host_function_with_data(crate::host::shared_vm::operation!("taskQueueMicrotaskRun"), resource)?;
    let scope = get(context, resource, "runInAsyncScope")?;
    context.call_rooted(scope, resource, &[run])
}

/// The scope's body: the callback, then the resource's destroy, whatever the callback did.
pub(crate) fn queue_microtask_run(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let resource = context.host_function_data()?;
    let callback = get(context, resource, "callback")?;
    let result = context.call_rooted(callback, resource, &[]);
    let destroy = get(context, resource, "emitDestroy")?;
    context.call_rooted(destroy, resource, &[])?;
    result
}

/// Each builtin's builder, as host operation `builtin:KEY` (`builtin!`), so an image links
/// the builders its code names (`shared_vm::MarkedOperation`).
pub(super) mod builders {
    use super::*;

    /// `assert`.
    pub(crate) fn assert(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::assert_shared_vm::module(context) }

    /// `assert/strict`.
    pub(crate) fn assert_strict(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::assert_shared_vm::strict_module(context) }

    /// `path`.
    pub(crate) fn path(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::path_shared_vm::module(context) }

    /// `path/posix`.
    pub(crate) fn path_posix(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::path_shared_vm::posix(context) }

    /// `path/win32`.
    pub(crate) fn path_win32(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::path_shared_vm::win32(context) }

    /// `async_hooks`.
    pub(crate) fn async_hooks(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::async_hooks_shared_vm::module(context) }

    /// `internal/async_hooks`.
    pub(crate) fn internal_async_hooks(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::domain_trampoline::internal_hooks(context) }

    /// `diagnostics_channel`.
    pub(crate) fn diagnostics_channel(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::diagnostics_channel_shared_vm::module(context) }

    /// `internal/dgram`.
    pub(crate) fn internal_dgram(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::dgram_shared_vm::internal_module(context) }

    /// `internal/blocklist`: a fresh object holding the `BlockList` class.
    pub(crate) fn internal_blocklist(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let module = context.object_rooted()?;
        let (constructor, _) = crate::modules::net_block_list::classes(context)?;
        set(context, module, "BlockList", constructor)?;
        Ok(module)
    }

    /// `internal/socketaddress`: a fresh object holding the `SocketAddress` class.
    pub(crate) fn internal_socketaddress(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let module = context.object_rooted()?;
        let (_, constructor) = crate::modules::net_block_list::classes(context)?;
        set(context, module, "SocketAddress", constructor)?;
        Ok(module)
    }

    /// `internal/options`.
    pub(crate) fn internal_options(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::cli_options_shared_vm::internal::module(context) }

    /// `_http_agent`.
    pub(crate) fn http_agent(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http_shared_vm::internal_module(context, "_http_agent") }

    /// `_http_client`.
    pub(crate) fn http_client(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http_shared_vm::internal_module(context, "_http_client") }

    /// `_http_incoming`.
    pub(crate) fn http_incoming(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http_shared_vm::internal_module(context, "_http_incoming") }

    /// `_http_outgoing`.
    pub(crate) fn http_outgoing(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http_shared_vm::internal_module(context, "_http_outgoing") }

    /// `_http_server`.
    pub(crate) fn http_server(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http_shared_vm::internal_module(context, "_http_server") }

    /// `_tls_common`.
    pub(crate) fn tls_common(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let process = context
            .host_as::<crate::host::NodeHost>()
            .shared_state()
            .borrow()
            .process_module
            .ok_or_else(|| RootedError::host("shared process module is not initialized"))?;
        crate::modules::tls_shared_vm::deprecated_internal_module(context, process, "_tls_common")
    }

    /// `_tls_wrap`.
    pub(crate) fn tls_wrap(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let process = context
            .host_as::<crate::host::NodeHost>()
            .shared_state()
            .borrow()
            .process_module
            .ok_or_else(|| RootedError::host("shared process module is not initialized"))?;
        crate::modules::tls_shared_vm::deprecated_internal_module(context, process, "_tls_wrap")
    }

    /// `internal/crypto/keys`.
    #[cfg(quench_openssl_provider)]
    pub(crate) fn internal_crypto_keys(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::crypto_node::keys::internal_module(context) }

    /// `internal/source_map/source_map_cache`.
    pub(crate) fn internal_source_map_cache(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::source_map_shared_vm::cache_module(context) }

    /// `internal/worker/io`.
    pub(crate) fn internal_worker_io(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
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
    pub(crate) fn internal_worker(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
            let threads = builtin!(context, "worker_threads")?;
            let module = context.object_rooted()?;
            for name in ["isMainThread", "isInternalThread", "threadId", "threadName", "resourceLimits"] {
                let value = get(context, threads, name)?;
                set(context, module, name, value)?;
            }
            // Only the main thread owns process-wide state (Node's `ownsProcessState`).
            let main = get(context, threads, "isMainThread")?;
            set(context, module, "ownsProcessState", main)?;
            Ok(module)
        }

    /// `internal/abort_controller`.
    pub(crate) fn internal_abort_controller(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
            let module = native_global_namespace(context, &["AbortController", "AbortSignal"])?;
            let data = context
                .host_as::<crate::host::NodeHost>()
                .shared_state()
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
    pub(crate) fn internal_task_queues(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { task_queues_module(context) }

    /// `internal/streams/readable`.
    pub(crate) fn internal_streams_readable(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/readable") }

    /// `internal/streams/writable`.
    pub(crate) fn internal_streams_writable(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/writable") }

    /// `internal/streams/duplex`.
    pub(crate) fn internal_streams_duplex(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/duplex") }

    /// `internal/streams/transform`.
    pub(crate) fn internal_streams_transform(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/transform") }

    /// `internal/streams/passthrough`.
    pub(crate) fn internal_streams_passthrough(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/passthrough") }

    /// `internal/streams/end-of-stream`.
    pub(crate) fn internal_streams_end_of_stream(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/end-of-stream") }

    /// `internal/streams/legacy`.
    pub(crate) fn internal_streams_legacy(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/legacy") }

    /// `internal/streams/state`.
    pub(crate) fn internal_streams_state(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/state") }

    /// `internal/streams/utils`.
    pub(crate) fn internal_streams_utils(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/utils") }

    /// `internal/streams/destroy`.
    pub(crate) fn internal_streams_destroy(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/destroy") }

    /// `internal/streams/pipeline`.
    pub(crate) fn internal_streams_pipeline(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/pipeline") }

    /// `internal/streams/add-abort-signal`.
    pub(crate) fn internal_streams_add_abort_signal(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::internal_streams_module(context, "internal/streams/add-abort-signal") }

    /// `internal/net`.
    pub(crate) fn internal_net(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::net_internal_shared_vm::module(context) }

    /// `_http_common`.
    pub(crate) fn http_common(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http_common_shared_vm::module(context) }

    /// `punycode`.
    pub(crate) fn punycode(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::punycode_shared_vm::module(context) }

    /// `readline/promises`.
    pub(crate) fn readline_promises(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::readline_shared_vm::promises_module(context) }

    /// `constants`.
    pub(crate) fn constants(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { constants_module(context) }

    /// `inspector/promises`.
    pub(crate) fn inspector_promises(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { context.object_rooted() }

    /// `inspector`.
    pub(crate) fn inspector(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { context.object_rooted() }

    /// `wasi`.
    pub(crate) fn wasi(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { context.object_rooted() }

    /// `sqlite`.
    pub(crate) fn sqlite(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::sqlite_shared_vm::module(context) }

    /// `node:test/reporters`.
    pub(crate) fn node_test_reporters(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::test_runner::reporters::module(context) }

    /// `_stream_wrap`.
    pub(crate) fn stream_wrap(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_wrap_shared_vm::module(context) }

    /// `fs`.
    pub(crate) fn fs(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::fs_shared_vm::module(context) }

    /// `internal/url`.
    pub(crate) fn internal_url(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::url_shared_vm::internal_module(context) }

    /// `util/types`.
    pub(crate) fn util_types(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        // lib/util/types.js re-exports internal/util/types, the object `util.types` names.
        let util = crate::modules::util_shared_vm::module(context)?;
        get(context, util, "types")
    }

    /// `fs/promises`.
    pub(crate) fn fs_promises(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let fs = builtin!(context, "fs")?;
        get(context, fs, "promises")
    }

    /// `net`.
    pub(crate) fn net(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::net_shared_vm::module(context) }

    /// `http`.
    pub(crate) fn http(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http_shared_vm::build_module(context) }

    /// `os`.
    pub(crate) fn os(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::os_shared_vm::module(context) }

    /// `buffer`.
    pub(crate) fn buffer(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::buffer_shared_vm::module(context) }

    /// `stream`.
    pub(crate) fn stream(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::module(context) }

    /// `stream/promises`.
    pub(crate) fn stream_promises(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::stream_shared_vm::promises(context) }

    /// `stream/web`.
    pub(crate) fn web_streams(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::webstreams_shared_vm::module(context) }

    /// `string_decoder`.
    pub(crate) fn string_decoder(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::string_decoder_shared_vm::module(context) }

    /// `timers`.
    pub(crate) fn timers(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let promises = builtin!(context, "timers/promises")?;
        crate::modules::timers_shared_vm::timers_module(context, promises)
    }

    /// `timers/promises`.
    pub(crate) fn timers_promises(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::timers_shared_vm::promises_module(context) }

    /// `internal/timers`.
    pub(crate) fn internal_timers(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::timers_shared_vm::internal_module(context) }

    /// `node:test`.
    pub(crate) fn node_test(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::test_runner::module(context) }

    /// `vm`.
    pub(crate) fn vm(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::vm_shared_vm::module(context) }

    /// `worker_threads`.
    pub(crate) fn worker_threads(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::worker_shared_vm::module(context) }

    /// `url`.
    pub(crate) fn url(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::url_shared_vm::module(context) }

    /// `querystring`.
    pub(crate) fn querystring(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::querystring_shared_vm::module(context) }

    /// `readline`.
    pub(crate) fn readline(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::readline_shared_vm::module(context) }

    /// `stream/consumers`.
    pub(crate) fn stream_consumers(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::web_stream_consumers_shared_vm::module(context) }

    /// `events`.
    pub(crate) fn events(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::events_shared_vm::module(context) }

    /// `console`.
    pub(crate) fn console(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::console_shared_vm::module(context) }

    /// `tty`.
    pub(crate) fn tty(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::tty_shared_vm::module(context) }

    /// `dns`.
    pub(crate) fn dns(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::dns_module_shared_vm::module(context) }

    /// `dgram`.
    pub(crate) fn dgram(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::dgram_shared_vm::module(context) }

    /// `perf_hooks`.
    pub(crate) fn perf_hooks(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::perf_hooks::module(context) }

    /// `zlib`.
    pub(crate) fn zlib(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::zlib_shared_vm::module(context) }

    /// `crypto`.
    pub(crate) fn crypto(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        #[cfg(quench_openssl_provider)]
        let module = crate::modules::crypto_node::exports::module(context);
        #[cfg(not(quench_openssl_provider))]
        let module = Err(RootedError::host("node:crypto requires OpenSSL 3"));
        module
    }

    /// `domain`.
    pub(crate) fn domain(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::domain_shared_vm::module(context) }

    /// `tls`.
    pub(crate) fn tls(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::tls_shared_vm::build_module(context) }

    /// `v8`.
    pub(crate) fn v8(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::v8_shared_vm::module(context) }

    /// `module`.
    pub(crate) fn module(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::module_shared_vm::module(context) }

    /// `util`.
    pub(crate) fn util(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::util_shared_vm::module(context) }

    /// `sys`.
    pub(crate) fn sys(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::util_module_shared_vm::sys_module(context) }

    /// `child_process`.
    pub(crate) fn child_process(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::child_process_shared_vm::module(context) }

    /// `internal/child_process`.
    pub(crate) fn internal_child_process(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
            let public = builtin!(context, "child_process")?;
            let module = context.object_rooted()?;
            for name in ["ChildProcess", "spawnSync"] {
                let value = get(context, public, name)?;
                set(context, module, name, value)?;
            }
            Ok(module)
        }

    /// `https`.
    pub(crate) fn https(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::https_shared_vm::module(context) }

    /// `trace_events`.
    pub(crate) fn trace_events(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::trace_shared_vm::module(context) }

    /// `dns/promises`.
    pub(crate) fn dns_promises(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
        let dns = dns_module(context)?;
        get(context, dns, "promises")
    }

    /// `internalBinding/cares_wrap`.
    pub(crate) fn cares_binding(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::cares_binding::module(context) }

    /// `http2`.
    pub(crate) fn http2(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http2_shared_vm::build_module(context) }

    /// `internalBinding/http2`.
    pub(crate) fn http2_binding(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::http2_shared_vm::binding(context) }

    /// `cluster`.
    pub(crate) fn cluster(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::cluster::module(context) }

    /// `repl`.
    pub(crate) fn repl(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::repl::module(context) }

    /// `sea`.
    pub(crate) fn sea(context: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> { crate::modules::sea_shared_vm::module(context) }

}


enum Request {
    Require,
    Resolve,
}

fn specifier(
    context: &mut Context<'_>,
    args: &[RootId],
    request: Request,
) -> Result<String, RootedError> {
    let argument = args.first().copied().unwrap_or_else(|| context.undefined());
    match context.string_text(argument)? {
        Some(value) if !value.is_empty() || matches!(request, Request::Resolve) => Ok(value),
        Some(_) => {
            let error = context
                .type_error_rooted("The argument 'id' must be a non-empty string. Received ''")?;
            let code = context.string_rooted("ERR_INVALID_ARG_VALUE");
            set(context, error, "code", code)?;
            Err(context.throw(error))
        }
        None => {
            let value = context
                .rooted_value(argument)
                .ok_or_else(|| RootedError::host("invalid request root"))?;
            let received = if value.is_undefined() || value.is_null() {
                context.to_string(argument)?
            } else if value.as_number().is_some() {
                format!("type number ({})", context.to_string(argument)?)
            } else if value.as_bool().is_some() {
                format!("type boolean ({})", context.to_string(argument)?)
            } else {
                "an instance of Object".to_owned()
            };
            let name = match request {
                Request::Require => "id",
                Request::Resolve => "request",
            };
            let error = context.type_error_rooted(&format!(
                "The \"{name}\" argument must be of type string. Received {received}"
            ))?;
            let code = context.string_rooted("ERR_INVALID_ARG_TYPE");
            set(context, error, "code", code)?;
            Err(context.throw(error))
        }
    }
}

fn resolve_filename(
    context: &mut Context<'_>,
    specifier: &str,
    parent: RootId,
) -> Result<PathBuf, RootedError> {
    resolve_filename_in(context, specifier, parent, None)
}

/// `Module._resolveFilename`: `lookup` holds `options.paths`, the directories a request
/// resolves from in order instead of its parent's directory.
fn resolve_filename_in(
    context: &mut Context<'_>,
    specifier: &str,
    parent: RootId,
    lookup: Option<&[PathBuf]>,
) -> Result<PathBuf, RootedError> {
    let filename = get(context, parent, "filename")?;
    let filename = context.string_text(filename)?;
    #[cfg(feature = "native-execution")]
    if lookup.is_none() {
        if let Some(target) = filename.as_deref().and_then(|parent| context.host_as::<crate::host::NodeHost>().embedded_resolution(Path::new(parent), specifier)) {
            return Ok(target);
        }
    }
    let resolved = resolve_filename_from_host(context, specifier, parent, lookup, filename.as_deref());
    if lookup.is_none() {
        if let (Some(parent), Ok(target)) = (filename.as_deref(), &resolved) {
            context.host_as::<crate::host::NodeHost>().record_module_resolution(Path::new(parent), specifier, target).map_err(RootedError::host)?;
        }
    }
    resolved
}

fn resolve_filename_from_host(
    context: &mut Context<'_>, specifier: &str, parent: RootId,
    lookup: Option<&[PathBuf]>, filename: Option<&str>,
) -> Result<PathBuf, RootedError> {
    let directory = match filename {
        Some(filename) => Path::new(filename).parent().unwrap_or_else(|| Path::new(".")).to_owned(),
        None => {
            let directory = get(context, parent, "path")?;
            let directory = context
                .string_text(directory)?
                .ok_or_else(|| RootedError::host("invalid parent module path"))?;
            PathBuf::from(directory)
        }
    };
    #[cfg(feature = "native-execution")]
    {
        let virtual_path = if specifier.starts_with("./") || specifier.starts_with("../") {
            Some(directory.join(specifier).with_extension("js"))
        } else {
            None
        };
        if let Some(path) = virtual_path {
            if context.host_as::<crate::host::NodeHost>().embedded_module(&path).is_some() {
                return Ok(path);
            }
        }
    }
    let bases = lookup.map_or_else(|| vec![directory], <[PathBuf]>::to_vec);
    let resolved_specifier = specifier.to_owned();
    // Each base in order: an existing explicit file, else the resolver's answer. The first
    // that is not "not found" decides, as does the last base's; a failure keeps its base.
    let resolve_in_bases = |resolver: &oxc_resolver::Resolver| {
        let mut failure = (
            bases.first().map_or_else(|| PathBuf::from("."), PathBuf::clone),
            oxc_resolver::ResolveError::NotFound(resolved_specifier.clone()),
        );
        for directory in &bases {
            if let Some(path) = exact_file_path(directory, &resolved_specifier) {
                return Ok(Err(path));
            }
            match resolver.resolve(directory, &resolved_specifier) {
                Ok(resolution) => return Ok(Ok(resolution)),
                Err(error @ oxc_resolver::ResolveError::NotFound(_)) => failure = (directory.clone(), error),
                Err(error) => return Err((directory.clone(), error)),
            }
        }
        Err(failure)
    };
    let addons_enabled = context.host_as::<crate::host::NodeHost>().shared_state().borrow().cli_options.enabled("--addons");
    let (outcome, missing_package) = with_commonjs_resolver_for(addons_enabled, |resolver| match resolve_kept(resolver, resolve_in_bases) {
        Ok(found) => (Ok(found), None),
        Err((base, error)) => {
            let missing_package = (matches!(error, oxc_resolver::ResolveError::NotFound(_))
                && is_bare_specifier(specifier))
            .then(|| super::esm_errors::missing_package_file(resolver, &base, specifier))
            .flatten();
            (Err(error), missing_package)
        }
    });
    let outcome = match outcome {
        Ok(Err(exact)) => {
            return crate::host::real_path::real_path(&exact).map_err(|error| RootedError::host(error.to_string()));
        }
        Ok(Ok(resolution)) => Ok(resolution),
        Err(error) => Err(error),
    };
    match outcome {
        Ok(resolution) => Ok(resolution.full_path()),
        Err(oxc_resolver::ResolveError::NotFound(_)) if let Some(super::esm_errors::MissingPackageFile::ExportsTarget { target, package }) =
            missing_package =>
        {
            // `finalizeEsmResolution`: the missing target, with the package as `path`.
            let error = context.error_rooted(&format!("Cannot find module '{}'", target.display()))?;
            let code = context.string_rooted("MODULE_NOT_FOUND");
            set(context, error, "code", code)?;
            let path = context.string_rooted(&package.to_string_lossy());
            set(context, error, "path", path)?;
            Err(context.throw(error))
        }
        Err(oxc_resolver::ResolveError::NotFound(_) | oxc_resolver::ResolveError::Specifier(_)) => {
            let mut stack = Vec::new();
            let mut module = parent;
            loop {
                let name = get(context, module, "filename")?;
                if let Some(name) = context.string_text(name)? {
                    stack.push(name);
                }
                module = get(context, module, "parent")?;
                if context
                    .rooted_value(module)
                    .is_some_and(|value| value.is_null() || value.is_undefined())
                {
                    break;
                }
            }
            let message = format!(
                "Cannot find module '{specifier}'\nRequire stack:\n{}",
                stack
                    .iter()
                    .map(|name| format!("- {name}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            let error = context.error_rooted(&message)?;
            let code = context.string_rooted("MODULE_NOT_FOUND");
            set(context, error, "code", code)?;
            let names = stack
                .iter()
                .map(|name| context.string_rooted(name))
                .collect::<Vec<_>>();
            let stack = context.array_rooted(&names)?;
            set(context, error, "requireStack", stack)?;
            Err(context.throw(error))
        }
        Err(error) => match super::esm_errors::require_unresolved(&error) {
            Some(error) => Err(throw_module_load_error(context, error)?),
            None => Err(RootedError::host(error.to_string())),
        },
    }
}

/// Captured once by bootstrap's first module, before preloads or guest code.
/// The weak keys preserve Node's private first-parent relation independently of
/// the mutable public module.parent projection.
fn module_parent_api(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(api) = context.host_as::<crate::host::NodeHost>().shared_state().borrow().module_parent_api {
        return Ok(api);
    }
    let global = context.global_root()?;
    let constructor = get(context, global, "WeakMap")?;
    let map = context.construct_rooted(constructor, constructor, &[])?;
    let prototype = get(context, constructor, "prototype")?;
    let setter = get(context, prototype, "set")?;
    let api = context.null_object_rooted()?;
    set(context, api, "map", map)?;
    set(context, api, "set", setter)?;
    let array = get(context, global, "Array")?;
    let prototype = get(context, array, "prototype")?;
    for name in ["push", "join"] {
        let method = get(context, prototype, name)?;
        set(context, api, name, method)?;
    }
    let reflect = get(context, global, "Reflect")?;
    let delete = get(context, reflect, "deleteProperty")?;
    set(context, api, "deleteProperty", delete)?;
    let map_constructor = get(context, global, "Map")?;
    let paths = context.construct_rooted(map_constructor, map_constructor, &[])?;
    set(context, api, "relativePaths", paths)?;
    let prototype = get(context, map_constructor, "prototype")?;
    for (key, name) in [("mapGet", "get"), ("mapSet", "set")] {
        let method = get(context, prototype, name)?;
        set(context, api, key, method)?;
    }
    let api = context.retain(api)?;
    context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow_mut()
        .module_parent_api = Some(api);
    Ok(api)
}

/// Records the public CJS module prototype while the `node:module` builtin is
/// being initialized. CommonJS module records created after this point inherit
/// the real Module prototype, so `module.parent` goes through its getter and
/// setter instead of being shadowed by an own data property.
pub(crate) fn register_module_parent_accessors(
    context: &mut Context<'_>,
    prototype: RootId,
    native_parent_setter: RootId,
) -> Result<(), RootedError> {
    let api = module_parent_api(context)?;
    set(context, api, "modulePrototype", prototype)?;
    set(context, api, "moduleParentSetter", native_parent_setter)
}

fn delete_relative_resolution(
    context: &mut Context<'_>,
    cache: RootId,
    specifier: &str,
) -> Result<(), RootedError> {
    let api = module_parent_api(context)?;
    let delete = get(context, api, "deleteProperty")?;
    let key = context.string_rooted(specifier);
    let undefined = context.undefined();
    context.call_rooted(delete, undefined, &[cache, key])?;
    Ok(())
}

pub(crate) fn commonjs_cache(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    use crate::host::node_host::CommonJsCache;
    let shared = context.host_as::<crate::host::NodeHost>().shared_state();
    let owner = shared.borrow().commonjs_cache;
    match owner {
        Some(CommonJsCache::Bootstrap(cache)) => Ok(cache),
        Some(CommonJsCache::Module(module)) => get(context, module, "_cache"),
        None => {
            let cache = context.null_object_rooted()?;
            let cache = context.retain(cache)?;
            shared.borrow_mut().commonjs_cache = Some(CommonJsCache::Bootstrap(cache));
            Ok(cache)
        }
    }
}

pub(crate) fn attach_module_cache(
    context: &mut Context<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    use crate::host::node_host::CommonJsCache;
    let cache = commonjs_cache(context)?;
    set(context, module, "_cache", cache)?;
    let owner = context.retain(module)?;
    let previous = context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow_mut()
        .commonjs_cache
        .replace(CommonJsCache::Module(owner));
    if let Some(CommonJsCache::Bootstrap(root) | CommonJsCache::Module(root)) = previous {
        context.release_root(root);
    }
    Ok(())
}

/// Deletes the cache entry of a module whose load failed, as Node's loader does.
fn remove_cached_module(context: &mut Context<'_>, cache: RootId, name: &str) -> Result<(), RootedError> {
    let api = module_parent_api(context)?;
    let delete = get(context, api, "deleteProperty")?;
    let key = context.string_rooted(name);
    let undefined = context.undefined();
    let deleted = context.call_rooted(delete, undefined, &[cache, key])?;
    if !context.truthy_rooted(deleted)? {
        let error = context.type_error_rooted(&format!("Cannot delete property '{name}' of [object Object]"))?;
        return Err(context.throw(error));
    }
    Ok(())
}

fn first_module_parent(context: &mut Context<'_>, module: RootId) -> Result<RootId, RootedError> {
    let api = module_parent_api(context)?;
    let map = get(context, api, "map")?;
    context.weak_map_get_rooted(map, module)
}

fn require_stack(context: &mut Context<'_>, parent: RootId) -> Result<RootId, RootedError> {
    let api = module_parent_api(context)?;
    let push = get(context, api, "push")?;
    let stack = context.array_rooted(&[])?;
    let mut cursor = parent;
    while context.truthy_rooted(cursor)? {
        let filename = get(context, cursor, "filename")?;
        let name = if context.truthy_rooted(filename)? {
            filename
        } else {
            get(context, cursor, "id")?
        };
        context.call_rooted(push, stack, &[name])?;
        cursor = first_module_parent(context, cursor)?;
    }
    Ok(stack)
}

fn module_record(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
    is_main: bool,
) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let exports = context.object_rooted()?;
    set(context, module, "exports", exports)?;
    let hot = context.host_as::<crate::host::NodeHost>().shared_state().borrow().hmr.is_some()
        && crate::host::hmr::HmrState::watches(filename);
    if hot {
        let hot = crate::host::hmr::create_hot(context, &filename.to_string_lossy())?;
        set(context, module, "hot", hot)?;
    }
    let id = if parent.is_none() {
        if is_main {
            "."
        } else {
            "[eval]"
        }
    } else {
        filename
            .to_str()
            .ok_or_else(|| RootedError::host("module filename is not UTF-8"))?
    };
    let id = context.string_rooted(id);
    set(context, module, "id", id)?;
    let name = context.string_rooted(&filename.to_string_lossy());
    set(context, module, "filename", name)?;
    let directory = filename.parent().unwrap_or_else(|| Path::new("."));
    let path = context.string_rooted(&directory.to_string_lossy());
    set(context, module, "path", path)?;
    let parent = parent.unwrap_or_else(|| context.null());
    let api = module_parent_api(context)?;
    let module_prototype = get(context, api, "modulePrototype")?;
    if context.is_object_rooted(module_prototype)? {
        if !context.set_prototype_rooted(module, module_prototype)? {
            context.release_root(module_prototype);
            return Err(RootedError::host(
                "CommonJS module rejected the public Module prototype",
            ));
        }
        let parent_setter = get(context, api, "moduleParentSetter")?;
        let set_parent = context.call_rooted(parent_setter, module, &[parent]);
        context.release_root(parent_setter);
        set_parent?;
    } else {
        set(context, module, "parent", parent)?;
    }
    context.release_root(module_prototype);
    let map = get(context, api, "map")?;
    let setter = get(context, api, "set")?;
    context.call_rooted(setter, map, &[module, parent])?;
    let loaded = context.boolean(false);
    set(context, module, "loaded", loaded)?;
    let children = context.array_rooted(&[])?;
    set(context, module, "children", children)?;
    let paths = crate::modules::module_shared_vm::node_search_paths(directory)
        .map(|path| context.string_rooted(&path.to_string_lossy()))
        .collect::<Vec<_>>();
    let paths = context.array_rooted(&paths)?;
    set(context, module, "paths", paths)?;
    let process = match context.host_as::<crate::host::NodeHost>().shared_state().borrow().process_module {
        Some(root) => root,
        _ => {
            return Err(RootedError::host(
                "shared process module is not initialized",
            ));
        }
    };
    if is_main
        && context
            .rooted_value(parent)
            .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        set(context, process, "mainModule", module)?;
    }
    let require = context.host_function_with_data(crate::host::shared_vm::operation!("require"), module)?;
    install_resolve(context, require, module)?;
    let main = get(context, process, "mainModule")?;
    set(context, require, "main", main)?;
    let cache = commonjs_cache(context)?;
    set(context, require, "cache", cache)?;
    let extensions = crate::modules::module_shared_vm::extensions(context)?;
    set(context, require, "extensions", extensions)?;
    set(context, module, "require", require)?;
    Ok(module)
}

/// `require.resolve` and `require.resolve.paths` for `module` (`makeRequireFunction`).
fn install_resolve(context: &mut Context<'_>, require: RootId, module: RootId) -> Result<(), RootedError> {
    let resolve = context.host_function_with_data(crate::host::shared_vm::operation!("resolve"), module)?;
    let paths = context.host_function_named_with_data(crate::host::shared_vm::operation!("resolvePaths"), "paths", module)?;
    set(context, resolve, "paths", paths)?;
    set(context, require, "resolve", resolve)
}

pub(crate) fn create_require(
    context: &mut Context<'_>,
    filename: &Path,
) -> Result<RootId, RootedError> {
    let module = module_record(context, filename, None, false)?;
    get(context, module, "require")
}

fn require_module_error(
    context: &mut Context<'_>,
    code: &'static str,
    message: &str,
) -> Result<RootedError, RootedError> {
    let error = context.error_rooted(message)?;
    crate::modules::node_errors_shared_vm::decorate_error(context, error, code)?;
    Ok(context.throw(error))
}

/// Throw a module-load failure as Node's coded error.
fn throw_module_load_error(context: &mut Context<'_>, error: quench_runtime::ModuleLoadError) -> Result<RootedError, RootedError> {
    let exception = match error.kind {
        quench_runtime::ModuleLoadErrorKind::Error => context.error_rooted(&error.message)?,
        quench_runtime::ModuleLoadErrorKind::TypeError => context.type_error_rooted(&error.message)?,
    };
    match (error.kind, error.code) {
        (_, None) => {}
        (quench_runtime::ModuleLoadErrorKind::Error, Some(code)) => crate::modules::node_errors_shared_vm::decorate_error(context, exception, code)?,
        (quench_runtime::ModuleLoadErrorKind::TypeError, Some(code)) => {
            crate::modules::node_errors_shared_vm::decorate_type_error(context, exception, code)?
        }
    }
    Ok(context.throw(exception))
}

fn require_es_module(context: &mut Context<'_>, filename: &Path, parent: Option<RootId>) -> Result<RootId, RootedError> {
    if super::esm_errors::node_modules_typescript(filename) {
        let error = super::esm_errors::type_stripping_unsupported(&filename.to_string_lossy());
        return Err(throw_module_load_error(context, error)?);
    }
    let url = url::Url::from_file_path(filename).map_err(|_| RootedError::host("invalid ES module filename"))?;
    let module = match context.host_as::<crate::host::NodeHost>().resolve_required_module(&filename.to_string_lossy(), url.as_str()) {
        Ok(module) => module,
        Err(error) => return Err(throw_module_load_error(context, error)?),
    }
    .ok_or_else(|| RootedError::host("ES module source unavailable"))?;
    let namespace = match context.evaluate_module_sync_rooted(&module)? {
        quench_runtime::SynchronousModule::Namespace(namespace) => namespace,
        quench_runtime::SynchronousModule::AsyncGraph => {
            let mut units = format!("require() cannot be used on an ESM graph with top-level await. Use import() instead. To see where the top-level await comes from, use --experimental-print-required-tla.\nRequired module: {}", filename.display()).encode_utf16().collect::<Vec<_>>();
            let stack = if let Some(parent) = parent {
                Some(require_stack(context, parent)?)
            } else {
                None
            };
            if let Some(stack) = stack {
                let length = get(context, stack, "length")?;
                if context.truthy_rooted(length)? {
                    let api = module_parent_api(context)?;
                    let join = get(context, api, "join")?;
                    let separator = context.string_rooted("\n- ");
                    let joined = context.call_rooted(join, stack, &[separator])?;
                    units.extend("\nRequire stack:\n- ".encode_utf16());
                    units.extend(context.to_string_code_units(joined)?);
                }
            }
            let error = context.error_rooted("")?;
            let message = context.string_units_rooted(&units);
            context.assign_named_property_rooted(error, "message", message)?;
            crate::modules::node_errors_shared_vm::decorate_error(
                context,
                error,
                "ERR_REQUIRE_ASYNC_MODULE",
            )?;
            if let Some(stack) = stack {
                let key = context.string_rooted("requireStack");
                context.define_data_property_rooted(error, key, stack, true, false, true)?;
            }
            return Err(context.throw(error));
        }
        quench_runtime::SynchronousModule::Evaluating => {
            let mut message = format!(
                "Cannot require() ES Module {} in a cycle.",
                filename.display()
            );
            if let Some(parent) = parent {
                let name = get(context, parent, "filename")?;
                message.push_str(&format!(" (from {})", context.to_string(name)?));
            }
            message.push_str(" A cycle involving require(esm) is not allowed to maintain invariants mandated by the ECMAScript specification. Try making at least part of the dependency in the graph lazily loaded.");
            return Err(require_module_error(
                context,
                "ERR_REQUIRE_CYCLE_MODULE",
                &message,
            )?);
        }
    };
    let key = context.string_rooted("module.exports");
    if context.has_property_rooted(namespace, key)? {
        return context.get_property_rooted(namespace, key);
    }
    let default = context.string_rooted("default");
    let marker = context.string_rooted("__esModule");
    if context.has_property_rooted(namespace, default)?
        && !context.has_property_rooted(namespace, marker)?
    {
        let yes = context.boolean(true);
        context.module_namespace_with_export_rooted(namespace, "__esModule", yes)
    } else {
        Ok(namespace)
    }
}



/// Read a module's original bytes through the selected module input provider.
fn module_file_bytes(context: &mut Context<'_>, path: &Path, kind: quench_runtime::SourceKind) -> std::io::Result<Vec<u8>> {
    #[cfg(feature = "native-execution")]
    { context.host_as::<crate::host::NodeHost>().module_bytes(path, kind) }
    #[cfg(not(feature = "native-execution"))]
    { let _ = (context, kind); std::fs::read(path) }
}

fn load(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
    goal: EntryGoal,
) -> Result<RootId, RootedError> {
    load_with_resolution(context, filename, parent, goal, None)
}

fn load_with_resolution(
    context: &mut Context<'_>,
    filename: &Path,
    parent: Option<RootId>,
    goal: EntryGoal,
    resolution: Option<(RootId, &str)>,
) -> Result<RootId, RootedError> {
    record_hmr_load(context, parent, filename, resolution.map(|(_, specifier)| specifier))?;
    let key = filename.to_string_lossy().into_owned();
    let roots = context.host_as::<crate::host::NodeHost>().shared_state();
    let active = roots.borrow().active_esm_requires.get(&key).copied();
    if let Some(active) = active {
        let mut message = format!("Cannot require() ES Module {key} in a cycle.");
        let parent = first_module_parent(context, active)?;
        if context.truthy_rooted(parent)? {
            let name = get(context, parent, "filename")?;
            message.push_str(&format!(" (from {})", context.to_string(name)?));
        }
        return Err(require_module_error(
            context,
            "ERR_REQUIRE_CYCLE_MODULE",
            &message,
        )?);
    }
    let cache = commonjs_cache(context)?;
    let cached = get(context, cache, &key)?;
    if !context
        .rooted_value(cached)
        .is_some_and(|value| value.is_undefined())
    {
        if let Some(parent) = parent {
            transition_child(context, parent, cached, ChildTransition::Attach)?;
        }
        return get(context, cached, "exports");
    }
    // A file whose goal its text decides compiles as CommonJS first, as Node's loader does:
    // only a wrapper that does not compile asks the text for ES module syntax, so a CommonJS
    // file is parsed once, not again for detection (typescript.js: a 9 MB text's tree and
    // tables, the peak of loading it).
    #[cfg(feature = "native-execution")]
    let archived_kind = context.host_as::<crate::host::NodeHost>().embedded_module(filename).map(|file| file.kind);
    #[cfg(not(feature = "native-execution"))]
    let archived_kind: Option<quench_runtime::SourceKind> = None;
    let declared = match goal {
        EntryGoal::Node if archived_kind.is_some() => archived_kind,
        EntryGoal::Node => declared_source_kind(&real_path_for_kind(filename).map_err(RootedError::host)?)
            .map_err(RootedError::host)?,
        _ => Some(quench_runtime::SourceKind::Script),
    };
    let is_main = parent.is_none() && context.host_as::<crate::host::NodeHost>().commonjs_entry.is_some();
    let module = module_record(context, filename, parent, is_main)?;
    if let Some(parent) = parent {
        transition_child(context, parent, module, ChildTransition::Attach)?;
    }
    context.assign_named_property_rooted(cache, &key, module)?;
    if let Some((directory, specifier)) = resolution {
        let name = context.string_rooted(&key);
        set(context, directory, specifier, name)?;
    }
    let source = ModuleSource { key: &key, module, filename, parent, declared, is_main };
    let result = match crate::modules::module_shared_vm::replaced_extension_handler(context, filename)? {
        Some(handler) => run_extension_handler(context, handler, module, filename),
        None => execute_module(context, source),
    };
    if let Some(retained) = roots.borrow_mut().active_esm_requires.remove(&key) {
        context.release_root(retained);
    }
    if result.is_err() {
        remove_cached_module(context, cache, &key)?;
        if let Some((directory, specifier)) = resolution {
            delete_relative_resolution(context, directory, specifier)?;
        }
        if let Some(parent) = parent {
            transition_child(context, parent, module, ChildTransition::Detach)?;
        }
    }
    result
}

/// Record a CommonJS load in the HMR graph: `filename` as `parent`'s dependency, or as a
/// root module.
fn record_hmr_load(
    context: &mut Context<'_>,
    parent: Option<RootId>,
    filename: &Path,
    specifier: Option<&str>,
) -> Result<(), RootedError> {
    if context.host_as::<crate::host::NodeHost>().shared_state().borrow().hmr.is_none() {
        return Ok(());
    }
    let importer = match parent {
        Some(parent) => {
            let importer = get(context, parent, "filename")?;
            context.string_text(importer)?.map(PathBuf::from)
        }
        None => None,
    };
    crate::host::hmr::with_state(context, |state| match importer {
        Some(importer) => state.record_dependency(&importer, filename, specifier),
        None => state.record_module(filename),
    });
    Ok(())
}

/// Whether the CommonJS loader holds `path`'s module record.
pub(crate) fn hmr_loaded(context: &mut Context<'_>, path: &Path) -> Result<bool, RootedError> {
    let cache = commonjs_cache(context)?;
    let module = get(context, cache, &path.to_string_lossy())?;
    context.is_object_rooted(module)
}

/// Replace the CommonJS module at `path` with a new record executed from its file, when
/// it or its importers accept the update; false when it must restart instead. A failure
/// restores the prior record, its graph edges and its importers' children.
pub(crate) fn hmr_replace(context: &mut Context<'_>, path: &Path) -> Result<bool, RootedError> {
    if path.extension().is_some_and(|extension| extension == "json") {
        return Ok(false);
    }
    let declared = declared_source_kind(&real_path_for_kind(path).map_err(RootedError::host)?).map_err(RootedError::host)?;
    if declared == Some(quench_runtime::SourceKind::Module) {
        return Ok(false);
    }
    let key = path.to_string_lossy().into_owned();
    let cache = commonjs_cache(context)?;
    let old_module = get(context, cache, &key)?;
    let old_hot = get(context, old_module, "hot")?;
    if !context.is_object_rooted(old_hot)? {
        return Ok(false);
    }
    let (entry, importer_paths) =
        crate::host::hmr::with_state(context, |state| (state.entry() == path, state.importers(path)));
    let mut importers = Vec::with_capacity(importer_paths.len());
    let mut importer_hots = Vec::with_capacity(importer_paths.len());
    for (importer, specifiers) in importer_paths {
        let module = get(context, cache, &importer.to_string_lossy())?;
        let hot = if context.is_object_rooted(module)? {
            importers.push(module);
            let hot = get(context, module, "hot")?;
            context.is_object_rooted(hot)?.then_some(hot)
        } else {
            None
        };
        importer_hots.push((hot, specifiers));
    }
    let system = crate::host::hmr::ModuleSystem::CommonJs;
    let Some(plan) = crate::host::hmr::accept_plan(context, system, Some(old_hot), &importer_hots)? else {
        return Ok(false);
    };
    let process = context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow()
        .process_module
        .ok_or_else(|| RootedError::host("shared process module is not initialized"))?;
    let old_main = get(context, process, "mainModule")?;
    let old_parent = first_module_parent(context, old_module)?;
    let data = crate::host::hmr::dispose(context, old_hot)?;
    if crate::host::hmr::rejected(context, old_hot)? {
        return Ok(false);
    }
    crate::host::hmr::set_active(context, old_hot, false)?;
    let dependencies = crate::host::hmr::with_state(context, |state| state.take_dependencies(path));
    let parent = if entry { None } else { importers.first().copied() };
    let mut parents = importers.clone();
    if context.is_object_rooted(old_parent)? && !parents.iter().any(|&parent| context.rooted_value(parent) == context.rooted_value(old_parent)) {
        parents.push(old_parent);
    }
    let mut new_module = None;
    let replaced = (|| {
        let module = module_record(context, path, parent, entry)?;
        new_module = Some(module);
        let hot = get(context, module, "hot")?;
        crate::host::hmr::set_data(context, hot, data)?;
        context.assign_named_property_rooted(cache, &key, module)?;
        let source = ModuleSource { key: &key, module, filename: path, parent, declared, is_main: entry };
        let exports = execute_module(context, source)?;
        for &parent in &parents {
            transition_child(context, parent, old_module, ChildTransition::Detach)?;
        }
        for &importer in &importers {
            transition_child(context, importer, module, ChildTransition::Attach)?;
        }
        crate::host::hmr::invoke_accept_callbacks(context, &plan.callbacks, exports)?;
        let mut accepted = !crate::host::hmr::rejected(context, hot)?;
        for hot in std::iter::once(old_hot).chain(plan.importer_hots.iter().copied()) {
            accepted &= !crate::host::hmr::rejected(context, hot)?;
        }
        Ok(accepted)
    })();
    if replaced.is_err() {
        crate::host::hmr::with_state(context, |state| state.restore_dependencies(path, dependencies));
        if let Some(module) = new_module {
            for &importer in &importers {
                transition_child(context, importer, module, ChildTransition::Detach)?;
            }
        }
        for &parent in &parents {
            transition_child(context, parent, old_module, ChildTransition::Attach)?;
        }
        set(context, process, "mainModule", old_main)?;
        context.assign_named_property_rooted(cache, &key, old_module)?;
        crate::host::hmr::set_active(context, old_hot, true)?;
    }
    replaced
}

/// What compiling one module's file needs to know about it.
#[derive(Clone, Copy)]
struct ModuleSource<'a> {
    key: &'a str,
    module: RootId,
    filename: &'a Path,
    parent: Option<RootId>,
    declared: Option<quench_runtime::SourceKind>,
    is_main: bool,
}

/// A replaced `Module._extensions` handler loading `module`: `handler(module, filename)`,
/// then the exports it left.
fn run_extension_handler(context: &mut Context<'_>, handler: RootId, module: RootId, filename: &Path) -> Result<RootId, RootedError> {
    let name = context.string_rooted(&filename.to_string_lossy());
    let extensions = crate::modules::module_shared_vm::extensions(context)?;
    context.call_rooted(handler, extensions, &[module, name])?;
    let loaded = context.boolean(true);
    set(context, module, "loaded", loaded)?;
    get(context, module, "exports")
}

/// Node's own `Module._extensions[ext](module, filename)` for a user module, as script calls
/// it (a replaced handler delegating to the original).
pub(crate) fn execute_user_module(context: &mut Context<'_>, module: RootId, filename: &Path) -> Result<RootId, RootedError> {
    let key = filename.to_string_lossy().into_owned();
    let declared = declared_source_kind(&real_path_for_kind(filename).map_err(RootedError::host)?).map_err(RootedError::host)?;
    let parent = get(context, module, "parent")?;
    let parent = context.is_object_rooted(parent)?.then_some(parent);
    let source = ModuleSource { key: &key, module, filename, parent, declared, is_main: false };
    execute_module(context, source)
}

/// Compile and run one module's file into `module` by its kind and extension.
///
/// Single parse order for an undeclared `.js`/`.ts` file: its CommonJS wrapper compiles once
/// (`evaluate_wrapper`, which the program keeps); only a syntax failure of that compile asks
/// the module-syntax step whether the file is an ES module (`failed_wrapper_goal`). Undeclared
/// text whose goal the compile cache already knows as a module skips the wrapper compile.
fn execute_module(context: &mut Context<'_>, source: ModuleSource<'_>) -> Result<RootId, RootedError> {
    let ModuleSource { key, module, filename, parent, declared, is_main } = source;
    if declared == Some(quench_runtime::SourceKind::Module) {
        return load_es_module(context, key, module, filename, parent);
    }
    if filename
        .extension()
        .and_then(|extension| extension.to_str())
        == Some("node")
    {
        // Module._extensions['.node']: process.dlopen(module, filename).
        let path = context.string_rooted(&filename.to_string_lossy());
        crate::modules::napi::dlopen(context, module, &[module, path])?;
        let exports = get(context, module, "exports")?;
        let loaded = context.boolean(true);
        set(context, module, "loaded", loaded)?;
        return Ok(exports);
    }
    let file_text: std::borrow::Cow<'static, str> =
        match module_file_bytes(context, filename, declared.unwrap_or(quench_runtime::SourceKind::Script)) {
            Ok(bytes) => String::from_utf8(bytes)
                .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
                .into(),
            Err(error) => return Err(RootedError::host(error.to_string())),
        };
    #[cfg(feature = "native-execution")]
    let prepared = context.host_as::<crate::host::NodeHost>().embedded_module(filename).and_then(|file| file.prepared);
    #[cfg(not(feature = "native-execution"))]
    let prepared: Option<()> = None;
    let file_text: std::borrow::Cow<'static, str> = match prepared {
        #[cfg(feature = "native-execution")]
        Some(crate::aot::PreparedModuleSource::Original) => file_text,
        #[cfg(feature = "native-execution")]
        Some(crate::aot::PreparedModuleSource::Projected(text)) => text.to_owned().into(),
        _ => file_text,
    };
    if TypeScriptFile::of(filename).is_some_and(TypeScriptFile::loads_as_commonjs) {
        context.host_as::<crate::host::NodeHost>().record_prepared_module(filename, &file_text).map_err(RootedError::host)?;
    }

    // An embedded file is static text the compiled program can retain as is; a
    // projected one is new text.
    let embedded = match file_text {
        std::borrow::Cow::Borrowed(text) => Some(script_body(text)),
        std::borrow::Cow::Owned(_) => None,
    };
    let text = file_text.as_ref();
    match filename
        .extension()
        .and_then(|extension| extension.to_str())
    {
        Some("json") => {
            let exports = context.parse_json_rooted(text.strip_prefix('\u{feff}').unwrap_or(text))?;
            set(context, module, "exports", exports)?;
        }
        Some("mjs") => {
            return Err(RootedError::host(
                "this module format is not implemented on the shared VM",
            ));
        }
        _ => {
            let text = script_body(text);
            let exports = get(context, module, "exports")?;
            let require = get(context, module, "require")?;
            let name = context.string_rooted(key);
            let directory = context.string_rooted(
                &filename
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .to_string_lossy(),
            );
            let (prefix, suffix) = (WRAPPER_PREFIX, WRAPPER_SUFFIX);
            if parent.is_none() {
                crate::host::resident_pages::release_before_entry_compile();
            }
            let wrapper = match embedded {
                // The program retains the embedded text itself, not a wrapped copy.
                Some(body) => context
                    .evaluate_specialized_static_body_rooted(prefix, body, suffix, key)?,
                // A text an earlier run detected as a module loads as one, without the
                // CommonJS compile that would fail again (a failed compile is not cached).
                None if declared.is_none() && cached_source_kind(text) == Some(quench_runtime::SourceKind::Module) => {
                    drop(file_text);
                    return load_es_module(context, key, module, filename, parent);
                }
                None => {
                    // The wrapper is built in the file's own buffer: growing a large one
                    // remaps its pages, where a second copy of typescript.js (9 MB) was
                    // briefly resident beside it. Its byte-order mark and `#!` line are
                    // what the prefix replaces.
                    let body_start = file_text.len() - text.len();
                    let disk_offset_utf16 = file_text[..body_start].encode_utf16().count() as u32;
                    let mut wrapper_source = file_text.into_owned();
                    wrapper_source.reserve_exact(prefix.len() + suffix.len());
                    wrapper_source.replace_range(..body_start, prefix);
                    wrapper_source.push_str(suffix);
                    let typescript = TypeScriptFile::of(filename).is_some_and(TypeScriptFile::loads_as_commonjs);
                    if typescript {
                        crate::host::ts_checker::prepare(
                            filename, &wrapper_source, prefix.len()..wrapper_source.len() - suffix.len(), disk_offset_utf16,
                        );
                    }
                    // The compiled program keeps the wrapper it compiled, shared with this call.
                    let wrapper_source = std::rc::Rc::new(wrapper_source);
                    // Single parse order: this compile is the wrapper's parse. A syntax failure of it
                    // asks only the module-syntax step (`failed_wrapper_goal`), never the wrapper again.
                    let wrapper = match evaluate_wrapper(context, prefix, std::rc::Rc::clone(&wrapper_source), key, is_main, typescript) {
                        Ok(wrapper) => wrapper,
                        Err(error) if !quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY && declared.is_none()
                            && failed_wrapper_goal(&error, filename, &wrapper_source[prefix.len()..wrapper_source.len() - suffix.len()])
                                == quench_runtime::SourceKind::Module =>
                        {
                            drop(wrapper_source);
                            return load_es_module(context, key, module, filename, parent);
                        }
                        Err(error) => return Err(error),
                    };
                    crate::modules::source_map_shared_vm::maybe_cache(
                        context,
                        filename,
                        &wrapper_source[prefix.len()..wrapper_source.len() - suffix.len()],
                    )?;
                    // The module body runs inside this call, so the wrapper is released before it.
                    drop(wrapper_source);
                    wrapper
                }
            };
            if parent.is_none() {
                crate::host::resident_pages::release_after_entry_compile();
                crate::host::resident_pages::release_free_heap_pages();
                crate::host::resident_pages::quench_entry_compiled();
            }
            context.call_rooted(wrapper, exports, &[exports, require, module, name, directory])?;
        }
    }
    let exports = get(context, module, "exports")?;
    let loaded = context.boolean(true);
    set(context, module, "loaded", loaded)?;
    Ok(exports)
}

/// `require` of an ES module: `module` is active until `load_with_resolution` finishes, so a
/// cycle back to it is the error Node reports.
fn load_es_module(
    context: &mut Context<'_>,
    key: &str,
    module: RootId,
    filename: &Path,
    parent: Option<RootId>,
) -> Result<RootId, RootedError> {
    let retained = context.retain(module)?;
    context.host_as::<crate::host::NodeHost>().shared_state().borrow_mut().active_esm_requires.insert(key.to_owned(), retained);
    let exports = require_es_module(context, filename, parent)?;
    set(context, module, "exports", exports)?;
    let loaded = context.boolean(true);
    set(context, module, "loaded", loaded)?;
    Ok(exports)
}

/// A CommonJS module's executed text without its initial hashbang comment. Keep
/// terminators and BOM whitespace: a BOM before `#!` is not a hashbang in Node.
pub(crate) fn script_body(text: &str) -> &str {
    if text.starts_with("#!") {
        text.find(oxc_syntax::line_terminator::is_line_terminator).map_or("", |end| &text[end..])
    } else {
        text
    }
}

/// Native compilation uses the ordinary loader's wrapper and source admission.
pub(crate) fn native_commonjs_source(
    filename: &Path, bytes: &[u8], entry: bool,
) -> Result<quench_runtime::NativeSourceKey, String> {
    let decoded = source_text(bytes);
    let body = script_body(&decoded);
    let typescript = TypeScriptFile::of(filename).is_some_and(TypeScriptFile::loads_as_commonjs);
    if typescript && super::esm_errors::node_modules_typescript(filename) {
        return Err(format!("TypeScript in node_modules is not supported: {}", filename.display()));
    }
    let options = quench_runtime::HostScriptOptions {
        origin: Some(quench_runtime::wrapper_origin(WRAPPER_PREFIX).ok_or("CommonJS wrapper origin exceeds compiler positions")?),
        keep_records: entry, typescript,
    };
    let source = [WRAPPER_PREFIX, body, WRAPPER_SUFFIX].concat();
    quench_runtime::NativeSourceKey::new(&filename.to_string_lossy(), &["specialized", &options.cache_goal(), &source])
}

/// Compiles and evaluates a CommonJS wrapper. An entry module's functions keep their compiled
/// records: an application's own code mostly runs, so compiling it again on first call would
/// only repeat work; the modules it loads compile their functions on first call.
fn evaluate_wrapper(
    context: &mut Context<'_>,
    prefix: &str,
    source: std::rc::Rc<String>,
    filename: &str,
    entry: bool,
    typescript: bool,
) -> Result<RootId, RootedError> {
    let (line_offset, column_offset) = quench_runtime::wrapper_origin(prefix)
        .ok_or_else(|| RootedError::host("CommonJS wrapper origin exceeds compiler positions"))?;
    if typescript && super::esm_errors::node_modules_typescript(Path::new(filename)) {
        let error = super::esm_errors::type_stripping_unsupported(filename);
        return Err(throw_module_load_error(context, error)?);
    }
    context.evaluate_owned_script_with_origin_rooted(source, filename, line_offset, column_offset, entry, typescript)
}

pub(crate) fn compile_public(
    context: &mut Context<'_>,
    module: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let content = args.first().copied().unwrap_or_else(|| context.undefined());
    let filename = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let content = context.string_text(content)?.ok_or_else(|| RootedError::host("Module._compile content must be a string"))?;
    let name = context.string_text(filename)?.ok_or_else(|| RootedError::host("Module._compile filename must be a string"))?;
    let text = script_body(content.as_str());
    let source = std::rc::Rc::new([WRAPPER_PREFIX, text, WRAPPER_SUFFIX].concat());
    let wrapper = evaluate_wrapper(context, WRAPPER_PREFIX, source, &name, false, false)?;
    let exports = get(context, module, "exports")?;
    let require = context.host_function_with_data(crate::host::shared_vm::operation!("require"), module)?;
    install_resolve(context, require, module)?;
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let main = get(context, process, "mainModule")?;
    set(context, require, "main", main)?;
    let directory = crate::modules::path_shared_vm::host_dirname(context, filename)?;
    context.call_rooted(
        wrapper,
        exports,
        &[exports, require, module, filename, directory],
    )?;
    Ok(context.undefined())
}

enum ChildTransition {
    Attach,
    Detach,
}

fn transition_child(
    context: &mut Context<'_>,
    parent: RootId,
    module: RootId,
    transition: ChildTransition,
) -> Result<(), RootedError> {
    let children = get(context, parent, "children")?;
    let length = get(context, children, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("invalid module children length"))?
        as usize;
    let mut position = None;
    for index in 0..length {
        let child = get(context, children, &index.to_string())?;
        if context.rooted_value(child) == context.rooted_value(module) {
            position = Some(index);
            break;
        }
    }
    match (transition, position) {
        (ChildTransition::Attach, None) => set(context, children, &length.to_string(), module),
        (ChildTransition::Detach, Some(position)) => {
            for index in position..length - 1 {
                let next = get(context, children, &(index + 1).to_string())?;
                set(context, children, &index.to_string(), next)?;
            }
            let length = context.number((length - 1) as f64);
            set(context, children, "length", length)
        }
        _ => Ok(()),
    }
}

use crate::modules::util_shared_vm::named_get as get;

fn set(
    context: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted(name);
    if context.set_property_rooted(object, key, value, object)? {
        Ok(())
    } else {
        Err(RootedError::host(format!(
            "cannot set module property {name}"
        )))
    }
}

/// Run the unchanged SDK worker policy after native process IPC and require
/// exist, matching initializeClusterIPC's startup boundary.
pub(crate) fn initialize_cluster_worker(context: &mut Context<'_>) -> Result<(), RootedError> {
    let shared = context.host_as::<crate::host::NodeHost>().shared_state();
    let process = shared
        .borrow()
        .process_module
        .ok_or_else(|| RootedError::host("process module owner unavailable"))?;
    // The environment as `process.env` starts from: reading `process.env` itself would copy
    // every variable on each run that is no cluster worker. Tested before `process.argv`,
    // which a run that is no cluster worker then leaves unread.
    if !crate::modules::process_shared_vm::environment_names(context, "NODE_UNIQUE_ID") {
        return Ok(());
    }
    let argv = get(context, process, "argv")?;
    let entry = get(context, argv, "1")?;
    if !context.truthy_rooted(entry)? {
        return Ok(());
    }
    let env = get(context, process, "env")?;
    // Linked only in an image whose program names `cluster`: a cluster worker runs the
    // primary's program.
    let Some(cluster) = linked_builtin(context, "cluster")? else {
        return Ok(());
    };
    let setup = get(context, cluster, "_setupWorker")?;
    context.call_rooted(setup, cluster, &[])?;
    context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        let reflect = get(context, global, "Reflect")?;
        let delete = get(context, reflect, "deleteProperty")?;
        let key = context.string_rooted("NODE_UNIQUE_ID");
        context.call_rooted(delete, reflect, &[env, key])?;
        let undefined = context.undefined();
        crate::modules::process_shared_vm::delete_env(context, undefined, &[key])?;
        Ok(())
    })
}

#[cfg(test)]
mod builtin_table_tests {
    use super::is_builtin_specifier;
    use crate::modules::module_shared_vm::BUILTIN_MODULES;

    /// Builtins of the targeted Node release the export table knows and Quench does not load,
    /// so does not list either.
    const NOT_LISTED: &[&str] =
        &["bench", "bench/reporters", "stream/iter", "zlib/iter"];

    #[test]
    fn every_public_builtin_loads_bare_and_with_the_node_prefix() {
        for name in BUILTIN_MODULES {
            if !name.starts_with("node:") {
                assert!(is_builtin_specifier(name), "{name}");
            }
            let prefixed = if name.starts_with("node:") { (*name).to_owned() } else { format!("node:{name}") };
            assert!(is_builtin_specifier(&prefixed), "{prefixed}");
        }
    }

    #[test]
    fn node_only_builtins_need_the_prefix() {
        for name in BUILTIN_MODULES.iter().filter_map(|name| name.strip_prefix("node:")) {
            assert!(!is_builtin_specifier(name), "{name}");
        }
    }

    #[test]
    fn the_export_table_names_only_public_builtins() {
        let exports: std::collections::BTreeMap<String, Vec<String>> =
            serde_json::from_str(include_str!("../builtin_esm_exports.json")).unwrap();
        for name in exports.keys().map(String::as_str).filter(|name| !NOT_LISTED.contains(name)) {
            let prefixed = format!("node:{name}");
            assert!(BUILTIN_MODULES.contains(&name) || BUILTIN_MODULES.contains(&prefixed.as_str()), "{name}");
        }
    }
}
