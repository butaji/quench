//! The mini host: an image whose Node surface is the small family its program names. A program
//! that reads only `process` and imports only the builtin modules this host implements in
//! JavaScript (`mini_stdio.js`, `mini_readline.js`) compiles to the runtime's own realm plus
//! those compiled sources, links no Node host library and starts from no bootstrap snapshot.
//! Anything else keeps the Node image. The mini surface is the non-terminal line interface: a
//! method outside it is missing rather than silently different.

use super::assets::ModuleAssets;
use super::compiler::SourceManifest;
use super::variant::Variant;
use super::DependencyGraph;
use quench_runtime::NativeSourceKey;
use std::{io::Write, path::Path, sync::Arc};

/// The entry unit's source name: the synthetic module whose import names the application.
const ENTRY_NAME: &str = super::compiler::NATIVE_ENTRY_NAME;

/// The host globals the mini host provides (`MiniHost` installs `process`; the realm's own
/// `console` needs nothing).
const HOST_GLOBALS: &[&str] = &["process"];

/// The builtin modules the mini host implements in JavaScript, by specifier.
const BUILTIN_MODULES: &[&str] = &["node:readline", "node:readline/promises"];

/// The stdio surface every mini image starts with: `process.stdin`'s stream methods over the
/// host's chunk read.
const STDIO_SOURCE: &str = include_str!("mini_stdio.js");

fn builtin_source(specifier: &str) -> Option<&'static str> {
    BUILTIN_MODULES.contains(&specifier).then(|| include_str!("mini_readline.js"))
}

/// The demands the realm itself serves: a read of the `console` global records a `node:console`
/// load, and the realm's own console is that module's surface.
fn served_by_realm(specifier: &str) -> bool {
    specifier == "node:console"
}

/// One module entry that resolves nothing and loads nothing as it runs.
fn one_module(graph: &DependencyGraph) -> bool {
    graph.files.len() == 1
        && graph.resolutions.is_empty()
        && graph.requirements.is_empty()
        && !graph.imports_at_run_time
}

/// Nothing that can make code or read a name first known at run time.
fn closed_forms(graph: &DependencyGraph) -> bool {
    graph.bindings.is_empty()
        && !graph.requires_dynamic_source
        && !graph.dynamic_bindings
        && graph.dynamic_eval_sites.is_empty()
        && graph.dynamic_function_sites.is_empty()
        && graph.dynamic_reflective_sites.is_empty()
}

/// No host global but `process`, and no builtin module but those the mini host serves.
fn served_names(graph: &DependencyGraph) -> bool {
    graph.host_globals.iter().all(|name| HOST_GLOBALS.contains(&name.as_str()))
        && graph.host_only_globals.iter().all(|name| HOST_GLOBALS.contains(&name.as_str()))
        && graph.builtins.iter().all(|name| served_by_realm(name) || builtin_source(name).is_some())
        && graph.esm_builtins.iter().all(|name| builtin_source(name).is_some())
}

/// Whether the graph names only the mini host's surface.
pub(super) fn eligible(graph: &DependencyGraph) -> bool {
    one_module(graph) && closed_forms(graph) && served_names(graph)
}

/// Stages the mini host for `variant`, or makes it `Static` (the Node host) when the program
/// names more than the mini host serves; `report` then names the variant the image links.
pub(super) fn stage(
    variant: &mut Variant,
    graph: &DependencyGraph,
    entry: &Path,
    manifest: &mut SourceManifest,
    report: &mut serde_json::Value,
) -> Result<(), String> {
    if *variant == Variant::Mini {
        match prepare(graph, entry)? {
            Some(staged) => *manifest = staged,
            None => *variant = Variant::Static,
        }
        report["support_variant"] = serde_json::json!(variant.name());
    }
    Ok(())
}

/// Whether the program's entry is an ES module, the only kind these builtins serve.
fn module_entry(graph: &DependencyGraph, entry: &Path) -> bool {
    graph
        .files
        .get(entry)
        .is_some_and(|file| matches!(file.kind, quench_runtime::SourceKind::Module))
}

/// The application's module name: its file URL, as the entry's `import` names it and as the
/// module's own imports refer to it.
pub(super) fn entry_url(entry: &Path) -> Result<String, String> {
    url::Url::from_file_path(entry)
        .map(|url| url.as_str().to_owned())
        .map_err(|()| format!("{}: not a file URL", entry.display()))
}

/// The unit that compiles `source` as module `name`: a specialized static ES module, the key
/// the runtime asks its host for (`kept_native_module_program`).
fn insert_module(manifest: &mut SourceManifest, name: &str, source: &str) -> Result<(), String> {
    manifest.insert_key(NativeSourceKey::new(name, &["specialized", quench_runtime::STATIC_MODULE_GOAL, source])?);
    Ok(())
}

/// Stages `graph`'s program for the mini host: the stdio script and each named builtin unit,
/// the application's module as the entry's import names it, and the edge each specifier
/// resolves by. `None` when the program names more than the mini host serves.
pub(super) fn prepare(
    graph: &DependencyGraph,
    entry: &Path,
) -> Result<Option<SourceManifest>, String> {
    if !eligible(graph) || !module_entry(graph, entry) {
        return Ok(None);
    }
    // The graph was discovered against the Node host, which stages the builtin modules it
    // serves; the mini host stages its own, so its manifest starts empty.
    let mut manifest = SourceManifest::default();
    let entry = entry.canonicalize().map_err(|error| error.to_string())?;
    let url = entry_url(&entry)?;
    let file = graph.files.get(&entry).ok_or("the entry is not in the module graph")?;
    let source: Arc<str> = crate::host::shared_vm::commonjs::source_text(&file.bytes).as_ref().into();
    manifest.assets.files.insert(entry.clone(), file.clone());
    manifest.assets.entry = Some(entry);
    manifest.assets.modules.insert(url.clone(), (source.clone(), false));
    manifest.assets.imports.insert((ENTRY_NAME.to_owned(), url.clone()), url.clone());
    insert_module(&mut manifest, &url, &source)?;
    for specifier in graph.esm_builtins.iter().chain(&graph.builtins) {
        if served_by_realm(specifier) {
            continue;
        }
        let text = builtin_source(specifier).ok_or_else(|| format!("the mini host has no {specifier}"))?;
        manifest.assets.modules.insert(specifier.clone(), (text.into(), false));
        manifest.assets.imports.insert((url.clone(), specifier.clone()), specifier.clone());
        insert_module(&mut manifest, specifier, text)?;
    }
    manifest.insert_key(NativeSourceKey::global_script(true, STDIO_SOURCE));
    Ok(Some(manifest))
}

/// The catalog's host: every module the mini host serves, and the stdio script the driver
/// evaluates before the entry. Written beside the objects so the catalog can include it.
pub(super) fn write_catalog(
    catalog: &mut std::fs::File,
    directory: &Path,
    assets: &ModuleAssets,
) -> Result<(), String> {
    let stdio = directory.join("mini_stdio.js");
    std::fs::write(&stdio, STDIO_SOURCE).map_err(|error| error.to_string())?;
    writeln!(catalog, "const MINI_STDIO_SOURCE: &str = include_str!({:?});", stdio.to_str().ok_or("stdio path is not UTF-8")?)
        .map_err(|error| error.to_string())?;
    writeln!(catalog, "const MINI_APP_PATH: &str = {:?};", assets.entry.as_deref().and_then(Path::to_str).ok_or("entry path is not UTF-8")?)
        .map_err(|error| error.to_string())?;
    writeln!(catalog, "quench_runtime::linked_module_texts! {{ entry MINI_APP_PATH; modules {{").map_err(|error| error.to_string())?;
    for (name, (source, typescript)) in &assets.modules {
        writeln!(catalog, "{name:?} => ({:?}, {typescript}),", source.as_ref()).map_err(|error| error.to_string())?;
    }
    writeln!(catalog, "}} edges {{").map_err(|error| error.to_string())?;
    for ((parent, specifier), target) in &assets.imports {
        writeln!(catalog, "({parent:?}, {specifier:?}) => {target:?},").map_err(|error| error.to_string())?;
    }
    writeln!(catalog, "}} }}").map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readline_demo_is_eligible_for_the_mini_host() {
        let mut manifest = SourceManifest::default();
        let graph = manifest.add_module_graph(Path::new("../../quench-bench/primitives/p7_readline.js")).unwrap();
        assert!(eligible(&graph), "the readline demo names only the mini host's surface");
        let entry = graph.files.keys().next().unwrap();
        assert!(module_entry(&graph, entry), "the readline demo is an ES module");
    }
}
