//! Start-up memory policy for every quench executable: the CLI and each native image expand
//! [`install_process_start!`](crate::install_process_start) and call [`begin_main`] first, so a
//! compiled program keeps resident only what it touches, as the CLI does.

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use super::resident_pages::fault_only_touched_pages;
pub(crate) use super::resident_pages::{
    at_native_compilation as default_native_compilation, default_collection_boundary,
};

/// The start of `main`: the CLI's signal dispositions and the allocator's
/// mapping threshold.
pub fn begin_main() -> Result<(), String> {
    #[cfg(unix)]
    cli_stdio::open_standard_streams();
    #[cfg(unix)]
    // SAFETY: a plain system call at process start before any guest execution.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
    super::resident_pages::configure_main_allocator();
    Ok(())
}

#[cfg(unix)]
#[path = "../../../cli_stdio.rs"]
mod cli_stdio;

/// Installs [`fault_only_touched_pages`] in the expanding executable's `.preinit_array`. A library
/// cannot: its hook would run in every binary that links it, test runners included.
#[macro_export]
macro_rules! install_process_start {
    () => {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        #[used]
        #[unsafe(link_section = ".preinit_array")]
        static FAULT_ONLY_TOUCHED_PAGES: extern "C" fn() =
            $crate::host::process_start::fault_only_touched_pages;
    };
}
