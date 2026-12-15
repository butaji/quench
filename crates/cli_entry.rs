//! Process exit for CLI binaries that enter directly from the C runtime.

// Only the executable owns this dependency. Linking the library into a
// different host must leave that host's choice of unwinder intact.
#[cfg(quench_static_unwinder)]
#[link(name = "gcc_eh", kind = "static", modifiers = "-bundle")]
unsafe extern "C" {}

pub fn exit(status: std::process::ExitCode) -> ! {
    let _ = std::io::Write::flush(&mut std::io::stdout());
    status.exit_process()
}
