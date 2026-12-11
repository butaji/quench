//! `quench-lua [--no-jit] MAIN.lua` (or `quench-lua --emit-js MAIN.lua [OUT.js]`).

#[cfg(feature = "runtime")]
extern crate quench_layers;

const USAGE_EXIT: u8 = 2;
const EMIT_OUT_ARG: usize = 2;

#[cfg(feature = "runtime")]
fn run_direct(path: &str, no_jit: bool) -> Result<(), String> {
    let source = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let program = quench_lua::compile_lua(&source, path).map_err(|e| format!("{path}:{e}"))?;
    let mut runtime = quench_runtime::Runtime::new(quench_lua::LuaHost::new());
    let mode = if no_jit {
        quench_runtime::ExecutionMode::Interpreted
    } else {
        quench_runtime::ExecutionMode::Compiled
    };
    runtime.set_execution_mode(mode);
    runtime.execute_core(&program).map_err(|e| e.to_string())
}

fn emit_js(main: &str, out: Option<&str>) -> Result<(), String> {
    let js = quench_lua::lower_program(std::path::Path::new(main), &compiler_path())?;
    match out {
        Some(path) => std::fs::write(path, js).map_err(|e| format!("{e}")),
        None => std::io::Write::write_all(&mut std::io::stdout(), js.as_bytes()).map_err(|e| format!("{e}")),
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
        eprintln!("usage: quench-lua [--no-jit] MAIN.lua | quench-lua --emit-js MAIN.lua [OUT.js]");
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
    let Some(file) = args.get(usize::from(no_jit)) else {
        return std::process::ExitCode::from(USAGE_EXIT);
    };
    #[cfg(feature = "runtime")]
    if let Err(err) = run_direct(file, no_jit) {
        eprintln!("quench-lua: {err}");
        return std::process::ExitCode::FAILURE;
    }
    #[cfg(not(feature = "runtime"))]
    if let Err(err) = emit_js(file, None) {
        eprintln!("quench-lua: {err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
