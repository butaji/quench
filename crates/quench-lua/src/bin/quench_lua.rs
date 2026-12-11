//! Standalone `quench-lua` CLI binary running directly on the main thread.

use std::io::Write;
use std::process::ExitCode;

#[cfg(unix)]
#[global_allocator]
static GLOBAL_ALLOCATOR: quench_alloc::QuenchAlloc = quench_alloc::QuenchAlloc::new();

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match quench_lua::run_cli(&args) {
        Ok(exit) => exit,
        Err(err) => {
            eprintln!("quench-lua: {err}");
            ExitCode::FAILURE
        }
    };
    let _ = std::io::stdout().flush();
    code
}
