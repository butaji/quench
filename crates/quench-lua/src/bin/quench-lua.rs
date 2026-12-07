//! `quench-lua MAIN.lua [OUT.js]`: lower a Lua program for the `quench` engine.

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let Some(main) = args.get(1) else {
        eprintln!("usage: quench-lua MAIN.lua [OUT.js]");
        return std::process::ExitCode::from(2);
    };
    match quench_lua::lower_program(std::path::Path::new(main), &compiler_path()) {
        Ok(js) => {
            let written = match args.get(2) {
                Some(out) => std::fs::write(out, js),
                None => std::io::Write::write_all(&mut std::io::stdout(), js.as_bytes()),
            };
            if let Err(error) = written {
                eprintln!("quench-lua: {error}");
                return std::process::ExitCode::FAILURE;
            }
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("quench-lua: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// The compiler's WebAssembly build: `QUENCH_LUA_WASM`, else cargo's wasm32 release output
/// beside this executable's target directory.
fn compiler_path() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os("QUENCH_LUA_WASM") {
        return path.into();
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let target = exe.parent().and_then(std::path::Path::parent).unwrap_or(std::path::Path::new("."));
    let path = target.join("wasm32-unknown-unknown/release/quench_lua.wasm");
    std::fs::canonicalize(&path).unwrap_or(path)
}
