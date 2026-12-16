//! The module sources the host builds from a file's text and from the builtins' export lists.

use super::*;

/// The text of an ES module file, which a TypeScript module's checker prepares when it is one.
pub(super) fn module_file_text(
    path: &std::path::Path,
    extension: &str,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let source = String::from_utf8(bytes)
        .map_err(|error| format!("module {} is not UTF-8: {error}", path.display()))?;
    if TypeScriptFile::of_extension(extension).is_some_and(TypeScriptFile::loads_as_module) {
        crate::host::ts_checker::prepare(path, &source, 0..source.len(), 0);
    }
    Ok(source)
}

/// The source of a builtin module: its exports bound to the values the host reads for it.
pub(super) fn builtin_module_source(
    builtin_name: &str,
) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError> {
    let exports = builtin_export_names(builtin_name);
    let require_specifier = format!("node:{builtin_name}");
    let mut source = format!(
        "const __quenchModule = globalThis[\"\\0quench:require\"]({});\nexport default __quenchModule;\n",
        serde_json::to_string(&require_specifier).map_err(|error| error.to_string())?
    );
    // lib/internal/bootstrap/realm.js `syncExports`: each name is read with `getOwn`,
    // in the order the module lists its own keys (`builtin_export_values`). A member
    // still a pending lazy data property is bound to its pending value instead, and
    // the listener gives the binding the member's value when its group materializes.
    let assignments: String = exports
        .iter()
        .enumerate()
        .map(|(index, name)| format!("case {index}: {name} = value; break; "))
        .collect();
    source.push_str(&format!(
        "const __quenchExports = globalThis[{}](__quenchModule, {}, (index, value) => {{ switch (index) {{ {assignments}}} }});\n",
        serde_json::to_string(crate::host::shared_vm::commonjs::BUILTIN_EXPORT_VALUES)
            .map_err(|error| error.to_string())?,
        serde_json::to_string(exports).map_err(|error| error.to_string())?
    ));
    for (index, name) in exports.iter().enumerate() {
        source.push_str(&format!("export let {name} = __quenchExports[{index}];\n"));
    }
    Ok(quench_runtime::ModuleSource::text(
        format!("node:quench-builtin/{builtin_name}"),
        source,
    ))
}
