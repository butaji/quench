//! Process exit for CLI binaries that enter directly from the C runtime.

#[path = "cli_unwind.rs"]
mod cli_unwind;

pub fn exit(status: std::process::ExitCode) -> ! {
    let _ = std::io::Write::flush(&mut std::io::stdout());
    status.exit_process()
}
