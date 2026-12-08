#![no_main]

use quench::NodeHost;

#[cfg(quench_native_dynamic_source)]
const SUPPORT: quench_runtime::NativeImageSupport =
    quench_runtime::NativeImageSupport::DynamicSource;
#[cfg(not(quench_native_dynamic_source))]
const SUPPORT: quench_runtime::NativeImageSupport = quench_runtime::NativeImageSupport::Static;
const _: () = assert!(
    SUPPORT.is_available()
        && (SUPPORT.allows_dynamic_source() || quench::NATIVE_SUPPORT_IS_EXECUTION_ONLY),
    "native image SDK does not provide its selected execution support"
);

include!(env!("QUENCH_NATIVE_CATALOG"));

/// The arguments of the process: the executable, the application entry and the command line's own.
fn process_arguments(entry_path: &str) -> Result<Vec<String>, String> {
    let mut argv = vec![
        quench::shared_run::current_executable()
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .into_owned(),
        entry_path.to_owned(),
    ];
    argv.extend(std::env::args().skip(1));
    Ok(argv)
}

/// The optional layers the image links, each only where its program can reach it: the source
/// frontend, where the program can make code (`MAKES_CODE`) or its entry runs from its start,
/// compiling what it loads, and never for a strict image whose entry runs from its startup
/// snapshot in a runtime that never installs its host (`RESTORED`) or that resumes saved runs
/// (`RESUME_ONLY`); the Intl and Temporal layer (`REACHES_INTL`); the WebAssembly frontend
/// (`RUNS_WASM`).
fn enable_optional_layers() {
    if SUPPORT.allows_dynamic_source() && (MAKES_CODE || !(RESUME_ONLY || RESTORED)) {
        quench::host::enable_dynamic_source();
    }
    if REACHES_INTL {
        quench_runtime::install_intl();
    }
    if RUNS_WASM {
        quench::host::enable_wasm();
    }
}

/// The host the image's entry runs on: its arguments, its embedded modules, and the native
/// programs its namespace resolves.
fn native_host(
    argv: Vec<String>,
    assets: &'static quench::aot::EmbeddedModules,
    namespace: quench_runtime::NativeProgramNamespace,
) -> Result<NodeHost, String> {
    Ok(NodeHost::with_capabilities(argv, CAPABILITIES)
        .with_exec_argv(Vec::new())?
        .with_embedded_modules(assets)
        .with_native_programs(move |name, parts| {
            // SAFETY: this resolver belongs to the same compiler-owned image.
            unsafe { resolve(&namespace, name, parts) }
        }))
}

/// Runs the entry as this image links it. A run saved at its first wait for input, whose answers
/// hold, resumes from there (`RESUMES_AT_REST`); else the entry runs, from the startup snapshot
/// where there is one. An image with saved runs has one for every start (`RESUME_ONLY`) and
/// links no entry run.
fn execute_entry(
    host: NodeHost,
    entry: quench_runtime::NativeJsProgram,
) -> Result<quench::shared_run::SharedCompletion, String> {
    match quench::aot::saved_wait(RESUMES_AT_REST) {
        Some((index, wait)) => {
            quench::aot::resume_native_process_entry(host, entry, SUPPORT, index, wait)
        }
        None if RESUME_ONLY => Err("no saved run answers this start".into()),
        #[cfg(quench_native_bootstrap)]
        None if RESTORED => quench::aot::execute_native_process_entry_restored(
            host,
            &entry,
            SUPPORT,
            include_bytes!(env!("QUENCH_NATIVE_BOOTSTRAP")),
        ),
        #[cfg(quench_native_bootstrap)]
        None => quench::aot::execute_native_process_entry_with_bootstrap(
            host,
            &entry,
            SUPPORT,
            include_bytes!(env!("QUENCH_NATIVE_BOOTSTRAP")),
        ),
        #[cfg(not(quench_native_bootstrap))]
        None => quench::aot::execute_native_process_entry_with_support(host, &entry, SUPPORT),
    }
}

#[cfg(quench_residual_linked)]
unsafe extern "C" {
    /// The residual program's entry (`residual::engine_object`).
    fn quench_residual_main() -> i32;
}

fn run() -> Result<u8, String> {
    // The residual program runs first, as `quench` runs a script; the engine runs only after a failed check.
    #[cfg(quench_residual_linked)]
    if let Some(status) =
        quench::aot::run_linked_residual(quench_residual_main, &std::env::args().skip(1).collect::<Vec<_>>())
    {
        return Ok(status as u8);
    }
    // The lane handlers this image's programs run.
    install_lanes();
    quench::host::resident_pages::phase_peak("native worker entry");
    let assets = embedded_modules();
    let entry_path = assets
        .entry
        .ok_or("native image has no application entry")?;
    let argv = process_arguments(entry_path)?;
    // SAFETY: the compiler emits this catalog, metadata and objects together.
    let entry = unsafe { bind_entry() }?;
    let namespace = quench_runtime::NativeProgramNamespace::from_entry(entry.residual())?;
    quench::host::resident_pages::phase_peak("native entry bound");
    let host = native_host(argv, assets, namespace)?;
    quench::host::resident_pages::phase_peak("native host ready");
    enable_optional_layers();
    execute_entry(host, entry).map(|completion| completion.exit_status())
}

quench::install_process_start!();

/// The process's start: std's runtime start is left out (`quench::aot::run_image_process`).
#[unsafe(no_mangle)]
extern "C" fn main(_: std::ffi::c_int, _: *const *const std::ffi::c_char) -> std::ffi::c_int {
    quench::aot::run_image_process(run)
}
