//! Standalone `quench-lua` CLI binary running directly on the main thread.

#![cfg_attr(
    all(target_os = "linux", target_env = "gnu", not(test)),
    no_main,
    feature(exitcode_exit_method)
)]

use std::process::ExitCode;

#[cfg(unix)]
#[global_allocator]
static GLOBAL_ALLOCATOR: quench_alloc::QuenchAlloc = quench_alloc::QuenchAlloc::new();

#[cfg(all(target_os = "linux", target_env = "gnu", not(test)))]
#[path = "../../../cli_entry.rs"]
mod cli_entry;
#[cfg(all(target_os = "linux", target_env = "gnu", not(test)))]
#[path = "../../../cli_stdio.rs"]
mod cli_stdio;

// Like the combined CLI, enter from glibc without the Rust stack-map scan.
// glibc has already supplied std::env::args through the init array.
#[cfg(all(target_os = "linux", target_env = "gnu", not(test)))]
#[unsafe(no_mangle)]
extern "C" fn main(_: libc::c_int, _: *const *const libc::c_char) -> libc::c_int {
    cli_stdio::open_standard_streams();
    // SAFETY: preserve the Rust executable's SIGPIPE disposition before I/O.
    if unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) } == libc::SIG_ERR {
        cli_entry::exit(ExitCode::FAILURE);
    }
    cli_entry::exit(run())
}

#[cfg(not(all(target_os = "linux", target_env = "gnu", not(test))))]
fn main() -> ExitCode {
    let status = run();
    let _ = std::io::Write::flush(&mut std::io::stdout());
    status
}

fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--print-modes") {
        quench_runtime::jit_mode::print_modes();
        return ExitCode::SUCCESS;
    }
    match quench_lua::run_cli(&args) {
        Ok(exit) => exit,
        Err(err) => {
            eprintln!("quench-lua: {err}");
            ExitCode::FAILURE
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/cli_link_inputs.rs"));
