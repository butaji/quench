#![no_main]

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

/// The startup snapshot the image links, aligned to a page in the executable: a snapshot's arena
/// sections are mapped from its file at page-aligned offsets (`heap::image_pages`), so the
/// snapshot's first byte must lie on a page boundary of the file.
#[cfg(quench_native_bootstrap)]
#[repr(C, align(4096))]
struct PageAligned<T: ?Sized>(T);

#[cfg(quench_native_bootstrap)]
static NATIVE_BOOTSTRAP: &PageAligned<[u8]> =
    &PageAligned(*include_bytes!(env!("QUENCH_NATIVE_BOOTSTRAP")));

/// The startup snapshot this image starts from, where it links one.
#[cfg(quench_native_bootstrap)]
fn bootstrap() -> Option<&'static [u8]> {
    Some(&NATIVE_BOOTSTRAP.0)
}

/// An image that links no startup snapshot starts from none.
#[cfg(not(quench_native_bootstrap))]
fn bootstrap() -> Option<&'static [u8]> {
    None
}

fn run() -> Result<u8, String> {
    // Every lane handler, as the image's programs may run any of them.
    quench::install_all_lane_rows();
    let assets = embedded_modules();
    let entry_path = assets
        .entry
        .ok_or("native image has no application entry")?;
    let image = quench::aot::NodeImage::new(
        process_arguments(entry_path)?,
        assets,
        CAPABILITIES,
        SUPPORT,
        REACHES_INTL,
        RUNS_WASM,
        bootstrap(),
    );
    quench_runtime::native_link::run_image(
        image,
        // SAFETY: the compiler emits this catalog, metadata and objects together.
        || unsafe { bind_entry() },
        // SAFETY: this resolver belongs to the same compiler-owned image.
        |namespace, name, parts| unsafe { resolve(namespace, name, parts) },
    )
    .map(|exit| exit.exit_status())
}

quench::install_process_start!();

/// The process's start: std's runtime start is left out (`quench::aot::run_image_process`).
#[unsafe(no_mangle)]
extern "C" fn main(_: std::ffi::c_int, _: *const *const std::ffi::c_char) -> std::ffi::c_int {
    quench::aot::run_image_process(run)
}
