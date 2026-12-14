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
/// frontend, wherever the support allows dynamic source, so the program may compile what it
/// loads; the Intl and Temporal layer (`REACHES_INTL`); the WebAssembly frontend (`RUNS_WASM`).
fn enable_optional_layers() {
    if SUPPORT.allows_dynamic_source() {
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

/// The startup snapshot the image links, aligned to a page in the executable: a snapshot's arena
/// sections are mapped from its file at page-aligned offsets (`heap::image_pages`), so the
/// snapshot's first byte must lie on a page boundary of the file.
#[cfg(quench_native_bootstrap)]
#[repr(C, align(4096))]
struct PageAligned<T: ?Sized>(T);

#[cfg(quench_native_bootstrap)]
static NATIVE_BOOTSTRAP: &PageAligned<[u8]> =
    &PageAligned(*include_bytes!(env!("QUENCH_NATIVE_BOOTSTRAP")));

/// Runs the entry as this image links it, from the startup snapshot where there is one.
#[cfg(quench_native_bootstrap)]
fn execute_entry(
    host: NodeHost,
    entry: quench_runtime::NativeJsProgram,
) -> Result<quench::shared_run::SharedCompletion, String> {
    quench::aot::execute_native_process_entry_with_bootstrap(
        host,
        &entry,
        SUPPORT,
        &NATIVE_BOOTSTRAP.0,
    )
}

/// Runs the entry as this image links it, which starts from no snapshot.
#[cfg(not(quench_native_bootstrap))]
fn execute_entry(
    host: NodeHost,
    entry: quench_runtime::NativeJsProgram,
) -> Result<quench::shared_run::SharedCompletion, String> {
    quench::aot::execute_native_process_entry_with_support(host, &entry, SUPPORT)
}

fn run() -> Result<u8, String> {
    // Every lane handler, as the image's programs may run any of them.
    quench::install_all_lane_rows();
    let assets = embedded_modules();
    let entry_path = assets
        .entry
        .ok_or("native image has no application entry")?;
    let argv = process_arguments(entry_path)?;
    // SAFETY: the compiler emits this catalog, metadata and objects together.
    let entry = unsafe { bind_entry() }?;
    let namespace = quench_runtime::NativeProgramNamespace::from_entry(entry.residual())?;
    let host = native_host(argv, assets, namespace)?;
    enable_optional_layers();
    execute_entry(host, entry).map(|completion| completion.exit_status())
}

quench::install_process_start!();

/// The process's start: std's runtime start is left out (`quench::aot::run_image_process`).
#[unsafe(no_mangle)]
extern "C" fn main(_: std::ffi::c_int, _: *const *const std::ffi::c_char) -> std::ffi::c_int {
    quench::aot::run_image_process(run)
}
