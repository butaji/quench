//! `quench-lua [--no-jit] MAIN.lua [ARGS...]` (or `quench-lua --emit-js MAIN.lua [OUT.js]`).

#[cfg(feature = "runtime")]
extern crate quench_layers;

const USAGE_EXIT: u8 = 2;
const EMIT_OUT_ARG: usize = 2;

fn emit_js(main: &str, out: Option<&str>) -> Result<(), String> {
    let js = quench_lua::lower_program(std::path::Path::new(main), &compiler_path())?;
    match out {
        Some(path) => std::fs::write(path, js).map_err(|e| format!("{e}")),
        None => std::io::Write::write_all(&mut std::io::stdout(), js.as_bytes())
            .map_err(|e| format!("{e}")),
    }
}

fn compiler_path() -> std::path::PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let target = exe
        .parent()
        .and_then(std::path::Path::parent)
        .unwrap_or_else(|| std::path::Path::new("."));
    let path = target.join("wasm32-unknown-unknown/release/quench_lua.wasm");
    std::fs::canonicalize(&path).unwrap_or(path)
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: quench-lua [--no-jit] MAIN.lua [ARGS...] | quench-lua --emit-js MAIN.lua [OUT.js]");
        return std::process::ExitCode::from(USAGE_EXIT);
    }
    if args[0] == "--emit-js" {
        let Some(main) = args.get(1) else {
            return std::process::ExitCode::from(USAGE_EXIT);
        };
        if let Err(err) = emit_js(main, args.get(EMIT_OUT_ARG).map(String::as_str)) {
            eprintln!("quench-lua: {err}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    let no_jit = args[0] == "--no-jit";
    let file_idx = usize::from(no_jit);
    let Some(file) = args.get(file_idx) else {
        return std::process::ExitCode::from(USAGE_EXIT);
    };
    run_entry(file, &args[file_idx + 1..], no_jit)
}

#[cfg(feature = "runtime")]
fn run_entry(file: &str, guest_args: &[String], no_jit: bool) -> std::process::ExitCode {
    let mode = if no_jit {
        quench_runtime::ExecutionMode::Interpreted
    } else {
        quench_runtime::ExecutionMode::Compiled
    };
    if let Err(err) = quench_lua::run_file(std::path::Path::new(file), guest_args, mode) {
        eprintln!("quench-lua: {err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(not(feature = "runtime"))]
fn run_entry(file: &str, _guest_args: &[String], _no_jit: bool) -> std::process::ExitCode {
    if let Err(err) = emit_js(file, None) {
        eprintln!("quench-lua: {err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
