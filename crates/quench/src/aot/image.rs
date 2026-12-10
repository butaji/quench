//! Image staging: the sources an image compiles, the host services and bootstrap it links, and the
//! driver its executable is linked from.

use super::cli::BOOTSTRAP_WORKER_OPTION;
use super::{CompiledSources, DependencyGraph, NativeSupport, SourceManifest};
use quench_runtime::bitset::BitSet;
use quench_runtime::native_link::{NativeImageInputs, NativeLinkAudit};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path, process::Command};

mod bootstrap;
use bootstrap::bootstrap_inputs;
mod graph_queries;
use graph_queries::*;
mod helpers;
use helpers::*;

/// Stage the Node bootstrap's source units for a Node image; a core image runs no bootstrap.
pub(super) fn capture_bootstrap(
    core: bool,
    graph: &DependencyGraph,
    manifest: &mut SourceManifest,
) -> Result<(), String> {
    if !core {
        manifest.extend(SourceManifest::capture_for_graph(graph)?)?;
    }
    Ok(())
}

/// Compile the image's sources: the Node loader's empty entry plus its graph units, or a core
/// image's whole source as the entry itself.
pub(super) fn compile_sources(
    core: bool,
    graph: &DependencyGraph,
    entry: &Path,
    manifest: SourceManifest,
) -> Result<CompiledSources, String> {
    if !core {
        return manifest.compile();
    }
    let file = graph
        .files
        .get(entry)
        .ok_or("core entry is not in the module graph")?;
    let source = crate::host::shared_vm::commonjs::source_text(&file.bytes);
    manifest.compile_closed(&source, file.kind)
}

/// Stage the host services and bootstrap an image links: a core image links none, a Node image
/// takes the operation table its program can reach and a snapshot of the builtins it names.
/// Returns the image inputs and the operations the image keeps.
// AUDIT(TOD-2543 #71e) open work order (do it, then delete this comment; never delete it unfixed): take an ImageMode enum instead of the core bool.
pub(super) fn stage_image(
    core: bool,
    graph: &DependencyGraph,
    work: &Path,
    native_entry: &Path,
    inputs: NativeImageInputs,
    report: &mut Value,
) -> Result<(NativeImageInputs, Option<BitSet>), String> {
    if core {
        return Ok(core_stage(inputs, report));
    }
    let (inputs, startup_held) = bootstrap_inputs(graph, work, native_entry, inputs, report)?;
    append_image_flags(&inputs, graph)?;
    // An image that starts from the startup snapshot starts from the operations that heap holds,
    // and the builders of the builtins its program may name only as it runs (`require`, a lazy
    // global's module): every one the graph names.
    let held = startup_held.map(|held| kept_operations(&held, graph, report));
    Ok((inputs, held))
}

/// Appends the image's build flags to its catalog: whether it runs WebAssembly and reaches `Intl`.
fn append_image_flags(inputs: &NativeImageInputs, graph: &DependencyGraph) -> Result<(), String> {
    fs::OpenOptions::new()
        .append(true)
        .open(inputs.catalog())
        .and_then(|mut catalog| {
            catalog.write_all(
                format!(
                    "const RUNS_WASM: bool = {};\nconst REACHES_INTL: bool = {};\n",
                    runs_wasm(graph),
                    reaches_intl(graph)
                )
                .as_bytes(),
            )
        })
        .map_err(|error| error.to_string())
}

/// The host operations the image keeps: those of the startup heap, the builders of the builtins its
/// program names as it runs, and the bindings it may load as it runs.
fn kept_operations(
    held: &(Vec<u32>, Vec<(Vec<String>, Vec<u32>)>),
    graph: &DependencyGraph,
    report: &mut Value,
) -> BitSet {
    // What the global object holds only for globals no loaded code names (a pending lazy
    // global's initializer, an accessor's getter) runs only when code reads one of those
    // names: code the program holds names it, code it loads may, and so may a computed read
    // of the global object, which code reaches by an alias's name or a sloppy call's `this`.
    let names_any = reads_any_global(graph);
    // A compression stream builds `zlib` by name (`commonjs::zlib_module_named`): kept where
    // the program can reach the class, by its global or `stream/web`.
    let compresses = names_any || compresses_streams(graph);
    // A group is read where the program names one of its globals, or where host code reads
    // one by name as it runs (`shared_vm::HOST_READ_GLOBALS`).
    let kept = |names: &Vec<String>| {
        names_any
            || names.iter().any(|name| {
                graph.global_names.contains(name)
                    || crate::host::shared_vm::HOST_READ_GLOBALS.contains(&name.as_str())
            })
    };
    record_unnamed_globals(report, held, &kept);
    let lazy = held
        .1
        .iter()
        .filter(|(names, _)| kept(names))
        .flat_map(|(_, operations)| operations.iter().copied());
    super::host_operations::kept_set(
        held.0
            .iter()
            .copied()
            .chain(lazy)
            .chain(builtin_builders(graph, names_any, compresses))
            .chain(bound_operations(graph)),
    )
}

/// The operations of the builtins the program may name as it runs, by name.
fn builtin_builders(
    graph: &DependencyGraph,
    names_any: bool,
    compresses: bool,
) -> impl Iterator<Item = u32> + '_ {
    graph
        .snapshot_builtins()
        .into_iter()
        .chain(crate::modules::util_lazy_shared_vm::lazy_global_modules().map(str::to_owned))
        .chain(compresses.then(|| "zlib".to_owned()))
        .chain(
            crate::host::shared_vm::commonjs::replaceable_lazy_global_modules()
                .filter(move |(name, _)| {
                    names_any
                        || graph.global_names.contains(*name)
                        || crate::host::shared_vm::HOST_READ_GLOBALS.contains(name)
                })
                .map(|(_, module)| module.to_owned()),
        )
        .filter_map(|name| crate::host::shared_vm::commonjs::builtin_operation_of(&name))
        .map(|operation| operation.0)
}

/// The `unnamed_globals` report: each held group's names, operation count and whether it is kept.
fn record_unnamed_globals(
    report: &mut Value,
    held: &(Vec<u32>, Vec<(Vec<String>, Vec<u32>)>),
    kept: &dyn Fn(&Vec<String>) -> bool,
) {
    report["unnamed_globals"] = json!(
        held.1
            .iter()
            .map(|(names, operations)| json!({
                "names": names, "operations": operations.len(), "kept": kept(names),
            }))
            .collect::<Vec<_>>()
    );
}

/// Link the staged image with the driver of its host: the Node host's loader image, or the
/// runtime's own host for a core image.  // AUDIT(TOD-2543 #71e) open work order (do it, then delete this comment; never delete it unfixed): take the ImageMode enum instead of the core bool.
pub(super) fn link_image(
    core: bool,
    support: &NativeSupport,
    inputs: &NativeImageInputs,
    work: &Path,
    staged: &Path,
    graph: &DependencyGraph,
    held: Option<BitSet>,
    report: &mut Value,
) -> Result<NativeLinkAudit, String> {
    let driver = work.join("driver.rs");
    let source = if core {
        include_str!("image_driver_core.rs")
    } else {
        include_str!("image_driver.rs")
    };
    fs::write(&driver, source).map_err(|error| error.to_string())?;
    if core {
        return support.link_audited_core(inputs, &driver, staged);
    }
    super::host_operations::link_with_reached_operations(
        support, inputs, &driver, staged, graph, held, report,
    )
}

/// The image's recorded dynamic dependencies (`otool -L`/`readelf -d`), for the report.
pub(super) fn native_dependencies(executable: &Path) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    let output = quench_runtime::native_link::checked_output(
        Command::new("otool").arg("-L").arg(executable),
        "native dependency audit",
    )?;
    #[cfg(target_os = "linux")]
    let output = quench_runtime::native_link::checked_output(
        Command::new("readelf").arg("-d").arg(executable),
        "native dependency audit",
    )?;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = executable;
        return Err("native image dependency auditing supports macOS and Linux".into());
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    String::from_utf8(output).map_err(|error| error.to_string())
}
