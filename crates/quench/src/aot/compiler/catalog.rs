//! The native catalog's pieces and the exports an image links with: the source pool's texts,
//! one program's objects and metadata, the catalog header and entry tables, the required-export
//! file, and the host symbols.
use super::*;

/// The texts the source pool holds: every unit's and syntax error's parts, and the assets' files,
/// views and modules.
pub(super) fn pool_texts(sources: &CompiledSources) -> Vec<&str> {
    let mut texts = Vec::new();
    for unit in &sources.units {
        texts.extend(unit.key.parts());
        texts.extend(unit.program.source_text());
    }
    for error in &sources.syntax_errors {
        texts.extend(error.key.parts());
        texts.push(&error.message);
    }
    for file in sources.assets.files.values() {
        if let Ok(text) = std::str::from_utf8(&file.bytes) {
            texts.push(text);
        }
        if let Some(PreparedModuleSource::Projected(source)) = &file.prepared {
            texts.push(source.as_ref());
        }
    }
    texts.extend(sources.assets.views.values().map(|source| source.as_ref()));
    texts.extend(
        sources
            .assets
            .modules
            .values()
            .map(|(source, _)| source.as_ref()),
    );

    texts
}

/// The pool references of a key's `parts`, joined for a catalog's list.
pub(super) fn part_references<'p>(
    pool: &SourcePool,
    parts: impl Iterator<Item = &'p str>,
) -> String {
    parts
        .map(|part| pool.reference(part))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Compiles `program` into `directory` as the object and metadata `name` names, recording its
/// required imports and object. A program with a namespace encodes its external source too.
pub(super) fn write_program(
    program: &ResidualProgram,
    name: &str,
    namespace: Option<&quench_runtime::NativeProgramNamespace>,
    target: &NativeTarget,
    directory: &Path,
    required_exports: &mut BTreeSet<String>,
    objects: &mut Vec<PathBuf>,
) -> Result<(PathBuf, String), String> {
    program.freeze_native_diagnostics();
    let module = lower_native_js_module_for(program, &format!("quench_{name}"), target)?;
    let symbol = module.entry_table_symbol().to_owned();
    for function in &module.functions {
        if let quench_layers::engine::NativeFunction::Import { name, .. } = function {
            required_exports.insert(name.clone());
        }
    }
    let object = emit_native_module_for(name, module.functions, module.data, target)?;
    let object_path = directory.join(format!("{name}.o"));
    fs::write(&object_path, object).map_err(|error| error.to_string())?;
    objects.push(object_path);
    let metadata = directory.join(format!("{name}.bin"));
    match namespace {
        Some(namespace) => fs::write(&metadata, namespace.encode_with_external_source(program)?)
            .map_err(|error| error.to_string())?,
        None => program.write_binary(&metadata)?,
    }
    Ok((metadata, symbol))
}

/// Writes the catalog's source pool and runtime ABI lines, then the realm's builtin table of a
/// core image.
pub(super) fn write_pool_header(
    catalog: &mut fs::File,
    host: ImageHost,
    pool_path: &Path,
    families: quench_runtime::BuiltinFamilies,
) -> Result<(), String> {
    writeln!(
        catalog,
        "{}::linked_source_pool!(quench_native_source_text, {:?});",
        host.crate_path(),
        pool_path.to_str().ok_or("source pool path is not UTF-8")?
    )
    .map_err(|error| error.to_string())?;
    writeln!(catalog, "const _: () = assert!(quench_runtime::ResidualProgram::RUNTIME_ABI_FINGERPRINT == {:#x}, \"native metadata ABI mismatch\");", ResidualProgram::RUNTIME_ABI_FINGERPRINT)
            .map_err(|error| error.to_string())?;
    if host == ImageHost::Core {
        write_builtin_table(catalog, families)?;
    }
    Ok(())
}

/// Writes the catalog's linked-sources header and the entry table, for the entry `entry` whose
/// table symbol is `entry_symbol`.
pub(super) fn write_entry_head(
    catalog: &mut fs::File,
    host: ImageHost,
    entry_symbol: &str,
    entry: &Path,
) -> Result<(), String> {
    let sources_macro = match host {
        ImageHost::Node => "quench::linked_native_sources! {".to_owned(),
        ImageHost::Core => {
            "quench_runtime::linked_native_sources! {\nhost quench_runtime::SystemHost;".to_owned()
        }
    };
    writeln!(catalog, "{sources_macro}\nentry bind_entry: entry_table => ({entry_symbol:?}, {:?});\nresolver resolve {{", entry.to_str().ok_or("native image path is not UTF-8")?)
            .map_err(|error| error.to_string())?;
    Ok(())
}

/// Writes the required exports, one per line, to the image's required-exports file.
pub(super) fn write_required_exports(
    directory: &Path,
    required_exports: &BTreeSet<String>,
) -> Result<(), String> {
    fs::write(
        directory.join(REQUIRED_EXPORTS_FILENAME),
        required_exports
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// The exports the image's semantic operations list: the required imports, less the lane helpers
/// the image defines and the runtime exports by name, plus the lane helper symbols when the host
/// defines them.
pub(super) fn native_exports(required_exports: &BTreeSet<String>, host: ImageHost) -> Vec<String> {
    // The image's lane helper imports are defined by this library (`aot::lane_helper_symbols`), and the
    // attention byte its polls read and the narrow decode's table by the runtime (exported by name).
    let mut exports = required_exports
        .iter()
        .filter(|name| {
            !name.starts_with("quench_lane_helper_")
                && *name != quench_runtime::execution_interrupt::ATTENTION_SYMBOL
                && *name != quench_runtime::staged::value_encoding::NARROW_UPPER_WORDS_SYMBOL
        })
        .map(|name| format!("{name:?}"))
        .collect::<Vec<_>>();
    // The Node host defines the lane helper trampolines from its own library
    // (`aot::lane_helper_symbols`); a core image has no host library, so its catalog does.
    if host.exports_lane_helpers() {
        exports.push("\"quench_lane_helper_symbols\"".to_owned());
    }
    exports
}

/// The symbols the host exports to the image: the Node host's napi and entry symbols, or none.
pub(super) fn host_exports(host: ImageHost) -> BTreeSet<String> {
    match host {
        ImageHost::Node => crate::modules::napi::exported_symbol_names()
            .map(str::to_owned)
            .chain(std::iter::once(
                crate::host::resident_pages::COMPILED_ENTRY_SYMBOL.to_owned(),
            ))
            .collect(),
        ImageHost::Core => std::collections::BTreeSet::new(),
    }
}
