//! The pure-ECMAScript image driver: the same compiled program and image tables as the Node
//! driver, executed on the runtime's own host. It links `quench_runtime` alone, so the
//! executable carries no Node host, no bootstrap snapshot and no operation table.

// Every runtime layer (engine, intl, stencils) links through this facade: the core calls their
// `extern "Rust"` symbols, so a binary that uses the core must name the crate.
extern crate quench_layers;

/// The runtime's size-classed small-object allocator (`quench_alloc`), which the Node driver
/// also installs (`quench::GLOBAL_ALLOCATOR`).
#[cfg(unix)]
#[global_allocator]
static GLOBAL_ALLOCATOR: quench_alloc::QuenchAlloc = quench_alloc::QuenchAlloc::new();

include!(env!("QUENCH_NATIVE_CATALOG"));

fn main() -> std::process::ExitCode {
    let outcome = quench_runtime::native_link::run_image(
        quench_runtime::native_link::CoreImage::new(&BUILTINS),
        // SAFETY: the compiler emits the catalog, metadata and objects together.
        || unsafe { bind_entry() },
        // SAFETY: this resolver belongs to the same compiler-owned image.
        |namespace, name, parts| unsafe { resolve(namespace, name, parts) },
    );
    match outcome {
        Ok(exit) => exit.exit_code(),
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
