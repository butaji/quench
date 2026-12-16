//! Print the shared-VM residual bytecode lowered from a Wasm binary or text module.

use std::{env, fs, process::ExitCode};

fn main() -> ExitCode {
    let Some(path) = env::args().nth(1) else {
        eprintln!("usage: wasm-disasm <module.wasm|module.wat>");
        return ExitCode::from(2);
    };
    let (bytes, features) = if path.ends_with(".wat") {
        let bytes = fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                quench_wasm_test::text::encode(&text).map_err(|e| format!("parse error: {e}"))
            });
        (bytes, wasmparser::WasmFeatures::all())
    } else {
        (
            fs::read(&path).map_err(|error| error.to_string()),
            quench_wasm::js_api_features(),
        )
    };
    let module = bytes.and_then(|bytes| {
        quench_wasm::Engine::new()
            .compile_bytes(bytes.into(), features)
            .map_err(|error| error.to_string())
    });
    match module.and_then(|module| module.lower_shared_module().map_err(|e| e.to_string())) {
        Ok(module) => {
            print!("{}", module.residual().disassemble());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}
