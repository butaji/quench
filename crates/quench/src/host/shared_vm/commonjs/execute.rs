//! Compiling and running one CommonJS module's file: its text, its wrapper, its native extension, and the module's exports.

use super::*;

/// Read a module's original bytes through the selected module input provider.
pub(super) fn module_file_bytes(
    context: &mut Context<'_>,
    path: &Path,
    kind: quench_runtime::SourceKind,
) -> std::io::Result<Vec<u8>> {
    #[cfg(feature = "native-execution")]
    {
        node_host(context).module_bytes(path, kind)
    }
    #[cfg(not(feature = "native-execution"))]
    {
        let _ = (context, kind);
        std::fs::read(path)
    }
}
/// What compiling one module's file needs to know about it.
#[derive(Clone, Copy)]
pub(super) struct ModuleSource<'a> {
    pub(super) key: &'a str,
    pub(super) module: RootId,
    pub(super) filename: &'a Path,
    pub(super) parent: Option<RootId>,
    pub(super) declared: Option<quench_runtime::SourceKind>,
    pub(super) is_main: bool,
}

/// A replaced `Module._extensions` handler loading `module`: `handler(module, filename)`,
/// then the exports it left.
pub(super) fn run_extension_handler(
    context: &mut Context<'_>,
    handler: RootId,
    module: RootId,
    filename: &Path,
) -> Result<RootId, RootedError> {
    let name = context.string_rooted(&filename.to_string_lossy());
    let extensions = crate::modules::module_shared_vm::extensions(context)?;
    context.call_rooted(handler, extensions, &[module, name])?;
    let loaded = context.boolean(true);
    set(context, module, "loaded", loaded)?;
    get(context, module, "exports")
}

/// Node's own `Module._extensions[ext](module, filename)` for a user module, as script calls
/// it (a replaced handler delegating to the original).
pub(crate) fn execute_user_module(
    context: &mut Context<'_>,
    module: RootId,
    filename: &Path,
) -> Result<RootId, RootedError> {
    let key = filename.to_string_lossy().into_owned();
    let declared = declared_source_kind(&real_path_for_kind(filename).map_err(RootedError::host)?)
        .map_err(RootedError::host)?;
    let parent = get(context, module, "parent")?;
    let parent = context.is_object_rooted(parent)?.then_some(parent);
    let source = ModuleSource {
        key: &key,
        module,
        filename,
        parent,
        declared,
        is_main: false,
    };
    execute_module(context, source)
}
/// Compile and run one module's file into `module` by its kind and extension.
///
/// Single parse order for an undeclared `.js`/`.ts` file: its CommonJS wrapper compiles once
/// (`evaluate_wrapper`, which the program keeps); only a syntax failure of that compile asks
/// the module-syntax step whether the file is an ES module (`failed_wrapper_goal`). Undeclared
/// text whose goal the compile cache already knows as a module skips the wrapper compile.
pub(super) fn execute_module(
    context: &mut Context<'_>,
    source: ModuleSource<'_>,
) -> Result<RootId, RootedError> {
    let ModuleSource {
        key,
        module,
        filename,
        parent,
        declared,
        ..
    } = source;
    if declared == Some(quench_runtime::SourceKind::Module) {
        return load_es_module(context, key, module, filename, parent);
    }
    if file_extension(filename) == Some("node") {
        return load_native_module(context, module, filename);
    }
    if filename.extension().is_some_and(|extension| extension == "lua") {
        return execute_commonjs(context, source, lua_program_text(filename)?.into());
    }
    let file_text = module_file_text(context, filename, declared)?;
    match file_extension(filename) {
        Some("json") => execute_json(context, module, &file_text),
        Some("mjs") => Err(RootedError::host(
            "this module format is not implemented on the shared VM",
        )),
        _ => execute_commonjs(context, source, file_text),
    }
}

/// The file name's extension, where it is UTF-8.
fn file_extension(filename: &Path) -> Option<&str> {
    filename.extension().and_then(|extension| extension.to_str())
}

/// A Lua program's text on the JavaScript goal: the Lua front-end lowers the main chunk and
/// the modules beside it (`quench_lua::lower_program`); `load` compiles through the front-end's
/// WebAssembly build beside the executable.
fn lua_program_text(filename: &Path) -> Result<String, RootedError> {
    let compiler = std::env::current_exe()
        .map(|exe| exe.with_file_name("quench_lua.wasm"))
        .unwrap_or_default();
    quench_lua::lower_program(filename, &compiler).map_err(RootedError::host)
}

/// The text a module's file loads as: its bytes, or the prepared text an image carries for it.
/// A CommonJS TypeScript file's prepared text is recorded for the checker.
fn module_file_text(
    context: &mut Context<'_>,
    filename: &Path,
    declared: Option<quench_runtime::SourceKind>,
) -> Result<std::borrow::Cow<'static, str>, RootedError> {
    let file_text: std::borrow::Cow<'static, str> = match module_file_bytes(
        context,
        filename,
        declared.unwrap_or(quench_runtime::SourceKind::Script),
    ) {
        Ok(bytes) => String::from_utf8(bytes)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
            .into(),
        Err(error) => return Err(RootedError::host(error.to_string())),
    };
    #[cfg(feature = "native-execution")]
    let prepared = node_host(context)
        .embedded_module(filename)
        .and_then(|file| file.prepared);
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
        node_host(context)
            .record_prepared_module(filename, &file_text)
            .map_err(RootedError::host)?;
    }
    Ok(file_text)
}

/// A `.json` module: its text parsed as JSON, without a byte-order mark, becomes its exports.
fn execute_json(
    context: &mut Context<'_>,
    module: RootId,
    text: &str,
) -> Result<RootId, RootedError> {
    let exports = context.parse_json_rooted(text.strip_prefix('\u{feff}').unwrap_or(text))?;
    set(context, module, "exports", exports)?;
    mark_loaded(context, module)
}

/// A CommonJS module: its wrapper, called with the module's own `exports`, `require`, `module`,
/// `__filename` and `__dirname`. An ES module that the text turns out to be loads as one.
fn execute_commonjs(
    context: &mut Context<'_>,
    source: ModuleSource<'_>,
    file_text: std::borrow::Cow<'static, str>,
) -> Result<RootId, RootedError> {
    let ModuleSource {
        key,
        module,
        filename,
        parent,
        ..
    } = source;
    let exports = get(context, module, "exports")?;
    let require = get(context, module, "require")?;
    let name = context.string_rooted(key);
    let directory = module_directory(context, filename);
    if parent.is_none() {
        crate::host::resident_pages::release_before_entry_compile();
    }
    let Some(wrapper) = compile_wrapper(context, source, file_text)? else {
        return load_es_module(context, key, module, filename, parent);
    };
    if parent.is_none() {
        crate::host::resident_pages::release_after_entry_compile();
        crate::host::resident_pages::release_free_heap_pages();
        crate::host::resident_pages::quench_entry_compiled();
    }
    context.call_rooted(
        wrapper,
        exports,
        &[exports, require, module, name, directory],
    )?;
    mark_loaded(context, module)
}

/// The `__dirname` of a module's wrapper: the directory of its file.
fn module_directory(context: &mut Context<'_>, filename: &Path) -> RootId {
    context.string_rooted(
        &filename
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy(),
    )
}

/// The compiled wrapper of a CommonJS module's text, or `None` when the text is an ES module
/// that loads as one: a text an earlier run detected as a module, and a wrapper that fails to
/// compile with module syntax. Embedded text is retained as it is; any other is wrapped anew.
fn compile_wrapper(
    context: &mut Context<'_>,
    source: ModuleSource<'_>,
    file_text: std::borrow::Cow<'static, str>,
) -> Result<Option<RootId>, RootedError> {
    let embedded = match &file_text {
        std::borrow::Cow::Borrowed(text) => Some(script_body(text)),
        std::borrow::Cow::Owned(_) => None,
    };
    match embedded {
        // The program retains the embedded text itself, not a wrapped copy.
        Some(body) => context
            .evaluate_specialized_static_body_rooted(
                WRAPPER_PREFIX,
                body,
                WRAPPER_SUFFIX,
                source.key,
            )
            .map(Some),
        None => compile_owned_wrapper(context, source, file_text),
    }
}

/// The wrapped source of a file whose text is owned, built in that text's own buffer: growing a
/// large one remaps its pages, where a second copy of typescript.js (9 MB) was briefly resident
/// beside it. The text's byte-order mark and `#!` line are what the prefix replaces. Also gives
/// the UTF-16 offset of the body within the file.
fn owned_wrapper_source(file_text: std::borrow::Cow<'static, str>) -> (String, u32) {
    let (prefix, suffix) = (WRAPPER_PREFIX, WRAPPER_SUFFIX);
    let body_start = file_text.len() - script_body(&file_text).len();
    let disk_offset_utf16 = file_text[..body_start].encode_utf16().count() as u32;
    let mut wrapper_source = file_text.into_owned();
    wrapper_source.reserve_exact(prefix.len() + suffix.len());
    wrapper_source.replace_range(..body_start, prefix);
    wrapper_source.push_str(suffix);
    (wrapper_source, disk_offset_utf16)
}

/// Compiles the wrapper of a file whose text is owned. A syntax failure that the module-syntax
/// step reads as an ES module gives `None`.
fn compile_owned_wrapper(
    context: &mut Context<'_>,
    source: ModuleSource<'_>,
    file_text: std::borrow::Cow<'static, str>,
) -> Result<Option<RootId>, RootedError> {
    let (prefix, suffix) = (WRAPPER_PREFIX, WRAPPER_SUFFIX);
    let (wrapper_source, disk_offset_utf16) = owned_wrapper_source(file_text);
    let filename = source.filename;
    let typescript = TypeScriptFile::of(filename).is_some_and(TypeScriptFile::loads_as_commonjs);
    if typescript {
        crate::host::ts_checker::prepare(
            filename,
            &wrapper_source,
            prefix.len()..wrapper_source.len() - suffix.len(),
            disk_offset_utf16,
        );
    }
    // The compiled program keeps the wrapper it compiled, shared with this call.
    let wrapper_source = std::rc::Rc::new(wrapper_source);
    let Some(wrapper) = evaluate_owned_wrapper(
        context,
        source,
        std::rc::Rc::clone(&wrapper_source),
        typescript,
    )?
    else {
        drop(wrapper_source);
        return Ok(None);
    };
    crate::modules::source_map_shared_vm::maybe_cache(
        context,
        filename,
        &wrapper_source[prefix.len()..wrapper_source.len() - suffix.len()],
    )?;
    // The module body runs inside this call, so the wrapper is released before it.
    drop(wrapper_source);
    Ok(Some(wrapper))
}

/// Compiles and evaluates the wrapper of a file's owned text. This compile is the wrapper's
/// parse: a syntax failure of it asks only the module-syntax step (`failed_wrapper_goal`), never
/// the wrapper again, and gives `None` when that step reads the text as an ES module.
fn evaluate_owned_wrapper(
    context: &mut Context<'_>,
    source: ModuleSource<'_>,
    wrapper_source: std::rc::Rc<String>,
    typescript: bool,
) -> Result<Option<RootId>, RootedError> {
    let ModuleSource {
        key,
        filename,
        declared,
        is_main,
        ..
    } = source;
    let (prefix, suffix) = (WRAPPER_PREFIX, WRAPPER_SUFFIX);
    match evaluate_wrapper(
        context,
        prefix,
        std::rc::Rc::clone(&wrapper_source),
        key,
        is_main,
        typescript,
    ) {
        Ok(wrapper) => Ok(Some(wrapper)),
        Err(error)
            if !quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY
                && declared.is_none()
                && failed_wrapper_goal(
                    &error,
                    filename,
                    &wrapper_source[prefix.len()..wrapper_source.len() - suffix.len()],
                ) == quench_runtime::SourceKind::Module =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The end of a module's load: its exports, with the module marked loaded.
fn mark_loaded(context: &mut Context<'_>, module: RootId) -> Result<RootId, RootedError> {
    let exports = get(context, module, "exports")?;
    let loaded = context.boolean(true);
    set(context, module, "loaded", loaded)?;
    Ok(exports)
}

/// `Module._extensions['.node']`: `process.dlopen(module, filename)`, then `module` is loaded.
pub(super) fn load_native_module(
    context: &mut Context<'_>,
    module: RootId,
    filename: &Path,
) -> Result<RootId, RootedError> {
    let path = context.string_rooted(&filename.to_string_lossy());
    crate::modules::napi::dlopen(context, module, &[module, path])?;
    mark_loaded(context, module)
}
/// Native compilation uses the ordinary loader's wrapper and source admission.
pub(crate) fn native_commonjs_source(
    filename: &Path,
    bytes: &[u8],
    entry: bool,
) -> Result<quench_runtime::NativeSourceKey, String> {
    let decoded = source_text(bytes);
    let body = script_body(&decoded);
    let typescript = TypeScriptFile::of(filename).is_some_and(TypeScriptFile::loads_as_commonjs);
    if typescript && super::super::esm_errors::node_modules_typescript(filename) {
        return Err(format!(
            "TypeScript in node_modules is not supported: {}",
            filename.display()
        ));
    }
    let options = quench_runtime::HostScriptOptions {
        origin: Some(
            quench_runtime::wrapper_origin(WRAPPER_PREFIX)
                .ok_or("CommonJS wrapper origin exceeds compiler positions")?,
        ),
        keep_records: entry,
        typescript,
    };
    let source = [WRAPPER_PREFIX, body, WRAPPER_SUFFIX].concat();
    quench_runtime::NativeSourceKey::new(
        &filename.to_string_lossy(),
        &["specialized", &options.cache_goal(), &source],
    )
}

/// Compiles and evaluates a CommonJS wrapper. An entry module's functions keep their compiled
/// records: an application's own code mostly runs, so compiling it again on first call would
/// only repeat work; the modules it loads compile their functions on first call.
pub(super) fn evaluate_wrapper(
    context: &mut Context<'_>,
    prefix: &str,
    source: std::rc::Rc<String>,
    filename: &str,
    entry: bool,
    typescript: bool,
) -> Result<RootId, RootedError> {
    let (line_offset, column_offset) = quench_runtime::wrapper_origin(prefix)
        .ok_or_else(|| RootedError::host("CommonJS wrapper origin exceeds compiler positions"))?;
    if typescript && super::super::esm_errors::node_modules_typescript(Path::new(filename)) {
        let error = super::super::esm_errors::type_stripping_unsupported(filename);
        return Err(throw_module_load_error(context, error)?);
    }
    context.evaluate_owned_script_with_origin_rooted(
        source,
        filename,
        line_offset,
        column_offset,
        entry,
        typescript,
    )
}

pub(crate) fn compile_public(
    context: &mut Context<'_>,
    module: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let content = args.first().copied().unwrap_or_else(|| context.undefined());
    let filename = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let content = context
        .string_text(content)?
        .ok_or_else(|| RootedError::host("Module._compile content must be a string"))?;
    let name = context
        .string_text(filename)?
        .ok_or_else(|| RootedError::host("Module._compile filename must be a string"))?;
    let text = script_body(content.as_str());
    let source = std::rc::Rc::new([WRAPPER_PREFIX, text, WRAPPER_SUFFIX].concat());
    let wrapper = evaluate_wrapper(context, WRAPPER_PREFIX, source, &name, false, false)?;
    let exports = get(context, module, "exports")?;
    let require =
        context.host_function_with_data(crate::host::shared_vm::operation!("require"), module)?;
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
