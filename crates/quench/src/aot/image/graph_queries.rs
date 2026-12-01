use super::*;

/// Whether the program may read a global by a name it computes or loads code that may, so that
/// every global's operations are kept.
pub(super) fn reads_any_global(graph: &DependencyGraph) -> bool {
    super::super::host_operations::loads_code(graph)
        || graph.script_reads_this
        || graph
            .builtins
            .iter()
            .any(|name| name.trim_start_matches("node:") == "vm")
        || super::super::graph::GLOBAL_OBJECT_NAMES
            .iter()
            .any(|alias| graph.global_names.contains(*alias))
}

/// Whether the program names a compression stream's global, or `stream/web`, which builds `zlib`
/// by name.
pub(super) fn compresses_streams(graph: &DependencyGraph) -> bool {
    ["CompressionStream", "DecompressionStream"]
        .iter()
        .any(|name| graph.global_names.contains(*name))
        || graph
            .builtins
            .iter()
            .chain(&graph.esm_builtins)
            .any(|name| name.trim_start_matches("node:") == "stream/web")
}

/// The operations of the internal bindings the program may load as it runs: all of them where it
/// loads dynamically, else those of the bindings it names.
pub(super) fn bound_operations(graph: &DependencyGraph) -> Vec<u32> {
    if graph.dynamic_bindings {
        crate::host::shared_vm::commonjs::binding_operations()
            .map(|operation| operation.0)
            .collect()
    } else {
        graph
            .bindings
            .iter()
            .filter_map(|name| crate::modules::trace_shared_vm::binding_operation(name))
            .map(|operation| operation.0)
            .collect()
    }
}

/// Whether the program can make code as it runs, so its image links the source frontend
/// (`quench::host::enable_dynamic_source`): it loads code (`loads_code`), evaluates an
/// `import()`, names eval, `Function` or `Reflect`, imports a module that compiles source, or
/// reads the global object by a computed name. An image of any other program refuses code
/// generation from strings, as Node does under `--disallow-code-generation-from-strings`.
pub(super) fn makes_code(graph: &DependencyGraph) -> bool {
    const COMPILING_MODULES: &[&str] = &["vm", "repl", "module", "worker_threads", "inspector"];
    const CODE_NAMES: &[&str] = &[
        "eval",
        "Function",
        "Reflect",
        "WebAssembly",
        "Worker",
        "ShadowRealm",
    ];
    super::super::host_operations::loads_code(graph)
        || graph.imports_at_run_time
        || graph.script_reads_this
        || graph
            .builtins
            .iter()
            .chain(&graph.esm_builtins)
            .any(|name| COMPILING_MODULES.contains(&name.trim_start_matches("node:")))
        || CODE_NAMES
            .iter()
            .chain(super::super::graph::GLOBAL_OBJECT_NAMES.iter())
            .any(|name| graph.global_names.contains(*name))
}

/// Whether the program can reach WebAssembly, so its image links the Wasm frontend
/// (`quench::host::enable_wasm`): it can make code (`makes_code`, which a `WebAssembly` name
/// implies) or imports a `.wasm` module.
pub(super) fn runs_wasm(graph: &DependencyGraph) -> bool {
    makes_code(graph)
        || graph
            .requirements
            .iter()
            .any(|requirement| matches!(requirement, super::super::GraphRequirement::Wasm { .. }))
}

/// Whether the program can reach Intl or Temporal, so its image links that layer
/// (`quench_runtime::install_intl`). Their entries are reached only through the `Intl` and
/// `Temporal` globals and the locale-sensitive methods (`toLocale*` on every prototype and
/// `localeCompare`), by name. Host code calls none of them. So the layer links where the program
/// makes code (`makes_code`), names either global, spells a locale method's name anywhere in its
/// source, reads a member by a non-literal key (`dynamic_reflective_sites`: the key may be any
/// name), or writes an escape that could spell a name the text does not show; and wherever its
/// support links the layer (`DependencyGraph::needs_intl`).
pub(super) fn reaches_intl(graph: &DependencyGraph) -> bool {
    const SPELLINGS: &[&[u8]] = &[
        b"Intl",
        b"Temporal",
        b"toLocale",
        b"localeCompare",
        b"\\u",
        b"\\x",
    ];
    graph.needs_intl()
        || makes_code(graph)
        || !graph.dynamic_reflective_sites.is_empty()
        || ["Intl", "Temporal"]
            .iter()
            .any(|name| graph.global_names.contains(*name))
        || graph.files.values().any(|file| {
            SPELLINGS.iter().any(|spelling| {
                file.bytes
                    .windows(spelling.len())
                    .any(|window| window == *spelling)
            })
        })
}
