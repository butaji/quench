//! Shared direct-execution entry points for `quench` and `quench-lua`.

use crate::facts::Facts;
use crate::{LuaHost, lex, lower, parse};
use quench_runtime::{ExecutionMode, ResidualProgram, Runtime};
use std::path::Path;

/// Runs a `.lua` file directly on `LuaHost` with the given CLI arguments and execution mode.
pub fn run_file(path: &Path, args: &[String], mode: ExecutionMode) -> Result<(), String> {
    let name = path.to_string_lossy();
    let source = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
    let program = lower::compile_lua(&source, &name).map_err(|e| format!("{name}:{e}"))?;
    execute_program(path, args, mode, &program)
}

/// Runs a `.lua` file directly when `Facts::supports_direct` holds; returns `Ok(None)` to fall back.
pub fn try_run_direct(
    path: &Path,
    args: &[String],
    mode: ExecutionMode,
) -> Result<Option<()>, String> {
    let name = path.to_string_lossy();
    let source = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
    let tokens = lex::tokenize(&source).map_err(|e| format!("{name}:{e}"))?;
    let (chunk, slots) = parse::parse_chunk(tokens, &source).map_err(|e| format!("{name}:{e}"))?;
    let facts = Facts::analyze(&chunk, slots);
    if !facts.supports_direct() {
        return Ok(None);
    }
    let program =
        lower::compile_parsed(&chunk, slots, &facts, &name).map_err(|e| format!("{name}:{e}"))?;
    execute_program(path, args, mode, &program).map(Some)
}

fn execute_program(
    path: &Path,
    args: &[String],
    mode: ExecutionMode,
    program: &ResidualProgram,
) -> Result<(), String> {
    let mut runtime = Runtime::new(LuaHost::for_file(path, args));
    runtime.set_execution_mode(mode);
    runtime.execute_core(program).map_err(|e| e.to_string())
}
