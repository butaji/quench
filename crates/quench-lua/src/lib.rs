//! Minimal Lua 5.4 front-end compiled onto `quench-runtime`'s bare VM realm.

extern crate quench_layers;

pub mod ast;
pub mod compiler;
pub mod lexer;
mod numeric_for;
pub mod parser;
pub mod stdlib;

use quench_runtime::{DepthCap, EntryRuntime, ExecutionMode, Runtime, Teardown, jit_mode};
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
    mode: DepthCap,
) -> Result<(), String> {
    execute_chunk(
        input,
        source_name,
        script_args,
        jit_mode::install(mode),
        Teardown::Free,
    )
}

fn execute_chunk(
    input: &[u8],
    source_name: &str,
    script_args: Vec<String>,
    mode: ExecutionMode,
    teardown: Teardown,
) -> Result<(), String> {
    let program = compiler::compile_chunk(input, source_name)?;
    let host = stdlib::LuaHost::new(source_name, script_args);
    let mut runtime = EntryRuntime::new(Runtime::new_bare(host), mode, LUA_MEMORY_POLICY, teardown);
    runtime
        .execute_bare(&program)
        .map_err(|err| format!("{err}"))
}

/// Parses Lua CLI flags/arguments and executes the selected chunks on the calling thread.
pub fn run_cli(args: &[String]) -> Result<ExitCode, String> {
    let Some((mode, evals, remaining)) = parse_cli_args(args)? else {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };
    let mode = jit_mode::install(mode);
    let entry = remaining.split_first();
    let script_args = entry.map_or(&[][..], |(_, tail)| tail);
    for (index, code) in evals.iter().enumerate() {
        let teardown = if entry.is_none() && index + 1 == evals.len() {
            Teardown::ProcessExit
        } else {
            Teardown::Free
        };
        execute_chunk(
            code.as_bytes(),
            "=(command line)",
            script_args.to_vec(),
            mode,
            teardown,
        )?;
    }
    if entry.is_some() || evals.is_empty() {
        let path = entry.map_or("-", |(path, _)| path.as_str());
        execute_file(path, script_args.to_vec(), mode)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn execute_file(path: &str, script_args: Vec<String>, mode: ExecutionMode) -> Result<(), String> {
    let bytes = read_source_bytes(path)?;
    let source_name = if path == "-" {
        "=stdin".to_owned()
    } else {
        file_chunk_name(path)
    };
    execute_chunk(
        &bytes,
        &source_name,
        script_args,
        mode,
        Teardown::ProcessExit,
    )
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

/// Borrow source and arguments until a chunk actually needs an owned host.
type CliArgs<'a> = (DepthCap, Vec<&'a str>, &'a [String]);

fn parse_cli_args(mut args: &[String]) -> Result<Option<CliArgs<'_>>, String> {
    let mut mode = None;
    let mut evals = Vec::new();
    while let Some((arg, rest)) = args.split_first() {
        args = match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--" => {
                args = rest;
                break;
            }
            "-" => break,
            flag if jit_mode::is_flag(flag) => {
                jit_mode::select(&mut mode, flag)?;
                rest
            }
            "-e" => {
                let (code, tail) = rest.split_first().ok_or("'-e' needs argument")?;
                evals.push(code.as_str());
                tail
            }
            flag if flag.starts_with("-e") => {
                evals.push(&flag["-e".len()..]);
                rest
            }
            flag if flag.starts_with('-') => return Err(format!("unrecognized option '{flag}'")),
            _ => break,
        };
    }
    Ok(Some((mode.unwrap_or_default(), evals, args)))
}
