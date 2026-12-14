//! Minimal Lua 5.4 front-end compiled onto `quench-runtime`'s bare VM realm.

extern crate quench_layers;

pub mod ast;
pub mod compiler;
pub mod lexer;
mod numeric_for;
pub mod parser;
pub mod stdlib;

use quench_runtime::{JitMode, Runtime};
use std::io::Read;
use std::process::ExitCode;

/// The extension of a Lua chunk: the CLI runs such a file, and `quench compile` projects it,
/// through this front-end.
pub const SOURCE_EXTENSION: &str = "lua";

/// The marker that opens the chunk name of a chunk loaded from a file (lua5.4 `@path`).
pub const FILE_CHUNK_PREFIX: &str = "@";

/// The chunk name of the Lua file at `path`: its error locations show `path` as given.
pub fn file_chunk_name(path: &str) -> String {
    format!("{FILE_CHUNK_PREFIX}{path}")
}

const USAGE: &str = "usage: quench-lua [--no-jit|--b-jit|--u-jit] [-e CODE] [SCRIPT [ARGS...]]";

struct CliOptions {
    mode: JitMode,
    evals: Vec<String>,
    script: Option<String>,
    script_args: Vec<String>,
    help: bool,
}

/// A Lua run's heap pacing: memory-first, which collects young objects every sixty-fourth of a
/// live set. Against throughput pacing (AWFY harness, --no-jit, x86_64 4 vCPU, 2026-12-12, max
/// RSS MB / wall s): Storage 13.2 / 0.15 -> 7.4 / 0.13, CD 13.4 / 0.87 -> 8.0 / 0.91, List 7.9 /
/// 1.37 -> 5.5 / 1.36, Bounce 9.6 / 0.65 -> 6.0 / 0.65, Json 10.5 / 0.33 -> 8.6 / 0.36, Havlak
/// 42.3 / 8.4 -> 28.7 / 9.9, Richards 6.2 / 2.5 unchanged. A Lua run keeps the system allocator
/// and its trim threshold, the allocator side of the same policy (`quench::allocator_policy`).
const LUA_MEMORY_POLICY: quench_runtime::MemoryPolicy = quench_runtime::MemoryPolicy::MemoryFirst;

/// Compiles and executes a Lua chunk in a bare `quench-runtime` VM realm.
pub fn execute_bytes(
    input: &[u8],
    source_name: &str,
    script_args: Vec<String>,
    mode: JitMode,
) -> Result<(), String> {
    mode.set_process_mode();
    let program = compiler::compile_chunk(input, source_name)?;
    let mut runtime = std::mem::ManuallyDrop::new(Runtime::new_bare(stdlib::LuaHost::new(
        source_name,
        script_args,
    )));
    runtime.set_execution_mode(mode.execution_mode());
    runtime.set_memory_policy(LUA_MEMORY_POLICY);
    let result = runtime
        .execute_bare(&program)
        .map_err(|err| format!("{err}"));
    // A chunk's heap lives until the process exits, which reclaims it without a walk of the
    // heap; only the host ends here.
    // SAFETY: `runtime` is ended once, here, and never used again.
    unsafe { Runtime::end_for_process_exit(&mut runtime) };
    result
}

/// Parses Lua CLI flags/arguments and executes the selected chunks on the calling thread.
pub fn run_cli(args: &[String]) -> Result<ExitCode, String> {
    let opts = parse_cli_args(args)?;
    if opts.help {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    for code in &opts.evals {
        execute_bytes(code.as_bytes(), "=(command line)", opts.script_args.clone(), opts.mode)?;
    }
    if let Some(path) = opts.script {
        let bytes = read_source_bytes(&path)?;
        let source_name = if path == "-" { "=stdin".to_owned() } else { file_chunk_name(&path) };
        execute_bytes(&bytes, &source_name, opts.script_args, opts.mode)?;
    } else if opts.evals.is_empty() {
        let bytes = read_source_bytes("-")?;
        execute_bytes(&bytes, "=stdin", opts.script_args, opts.mode)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn read_source_bytes(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut buf = Vec::new();
        std::io::stdin()
            .read_to_end(&mut buf)
            .map_err(|e| format!("cannot read stdin: {e}"))?;
        return Ok(buf);
    }
    std::fs::read(path).map_err(|e| format!("cannot open {path}: {e}"))
}

fn parse_cli_args(args: &[String]) -> Result<CliOptions, String> {
    let mut chosen_mode = None;
    let mut evals = Vec::new();
    let mut i = 0;
    while let Some(stop) = step_cli_arg(args, &mut i, &mut chosen_mode, &mut evals)? {
        if stop == CliStep::Help {
            return Ok(CliOptions { mode: JitMode::default(), evals, script: None, script_args: Vec::new(), help: true });
        }
    }
    let script = args.get(i).cloned();
    let script_args = if i < args.len() { args[i + usize::from(script.is_some())..].to_vec() } else { Vec::new() };
    Ok(CliOptions { mode: chosen_mode.unwrap_or_default(), evals, script, script_args, help: false })
}

#[derive(PartialEq, Eq)]
enum CliStep {
    Continue,
    Help,
}

fn step_cli_arg(
    args: &[String],
    i: &mut usize,
    chosen_mode: &mut Option<JitMode>,
    evals: &mut Vec<String>,
) -> Result<Option<CliStep>, String> {
    let Some(arg) = args.get(*i) else { return Ok(None); };
    if arg == "-h" || arg == "--help" {
        return Ok(Some(CliStep::Help));
    }
    if JitMode::is_flag(arg) {
        JitMode::select(chosen_mode, arg)?;
        *i += 1;
    } else if let Some(inline) = take_eval_flag(args, i)? {
        evals.push(inline);
    } else if arg == "--" {
        *i += 1;
        return Ok(None);
    } else if arg.starts_with('-') && arg != "-" {
        return Err(format!("unrecognized option '{arg}'"));
    } else {
        return Ok(None);
    }
    Ok(Some(CliStep::Continue))
}

fn take_eval_flag(args: &[String], i: &mut usize) -> Result<Option<String>, String> {
    let arg = &args[*i];
    if arg == "-e" {
        *i += 1;
        let code = args.get(*i).ok_or_else(|| "'-e' needs argument".to_owned())?;
        *i += 1;
        return Ok(Some(code.clone()));
    }
    if let Some(rest) = arg.strip_prefix("-e") {
        *i += 1;
        return Ok(Some(rest.to_owned()));
    }
    Ok(None)
}
