use super::super::cli::read_bootstrap_sidecar;
use super::*;
use std::path::PathBuf;

/// The image's inputs with its startup snapshot (`--bootstrap-worker`), or without one when the
/// snapshot cannot be prepared; the catalog gains the start's constants either way.
/// Also the host operations the snapshot's heap holds (`build_bootstrap`).
pub(super) fn bootstrap_inputs(
    graph: &DependencyGraph,
    work: &Path,
    native_entry: &Path,
    inputs: NativeImageInputs,
    report: &mut Value,
) -> Result<
    (
        NativeImageInputs,
        Option<(Vec<u32>, Vec<(Vec<String>, Vec<u32>)>)>,
    ),
    String,
> {
    let bootstrap = work.join("bootstrap.bin");
    let mut worker =
        Command::new(crate::shared_run::current_executable().map_err(|error| error.to_string())?);
    worker
        .args(["compile", BOOTSTRAP_WORKER_OPTION])
        .arg(native_entry)
        .arg(&bootstrap)
        .args(graph.snapshot_builtins());
    crate::host::startup_snapshot::neutralize_native_bootstrap_environment(&mut worker);
    match quench_runtime::native_link::checked_output(&mut worker, "native bootstrap preparation") {
        Ok(_) => record_bootstrap(graph, bootstrap, inputs, report),
        Err(error) => {
            report["bootstrap"] = json!({"status": "unavailable", "diagnostic": error});
            Ok((inputs, None))
        }
    }
}

/// Records a prepared bootstrap: the catalog's ABI assertion, the report, and the held operations of
/// the snapshot's heap, with the bootstrap file as the inputs' own.
fn record_bootstrap(
    graph: &DependencyGraph,
    bootstrap: PathBuf,
    inputs: NativeImageInputs,
    report: &mut Value,
) -> Result<
    (
        NativeImageInputs,
        Option<(Vec<u32>, Vec<(Vec<String>, Vec<u32>)>)>,
    ),
    String,
> {
    let mut catalog = fs::OpenOptions::new()
        .append(true)
        .open(inputs.catalog())
        .map_err(|error| error.to_string())?;
    writeln!(catalog, "const _: () = assert!(quench::aot::BOOTSTRAP_ABI == {:#x}, \"native bootstrap host ABI mismatch\");", super::super::BOOTSTRAP_ABI)
        .map_err(|error| error.to_string())?;
    let sidecar = fs::read(bootstrap.with_extension("held")).map_err(|error| error.to_string())?;
    let (held, (programs, functions, instructions)) = read_bootstrap_sidecar(&sidecar)?;
    report["bootstrap"] = json!({"status": "prepared", "builtins": graph.snapshot_builtins(), "bytes": fs::metadata(&bootstrap).map_err(|error| error.to_string())?.len(),
        "configuration": "neutral", "namespace": "native entry atom IDs preserved", "host_abi": format!("{:#x}", super::super::BOOTSTRAP_ABI),
        // The code the startup heap's programs carry, which runs on the interpreter.
        "heap_code": {"programs": programs, "functions": functions, "instructions": instructions}});
    Ok((inputs.with_bootstrap(bootstrap), Some(held)))
}
