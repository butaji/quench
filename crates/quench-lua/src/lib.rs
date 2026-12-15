//! Minimal Lua 5.4 front-end compiled onto `quench-runtime`'s bare VM realm.

extern crate quench_layers;

pub mod ast;
pub mod compiler;
pub mod error;
pub mod lexer;
pub mod parser;
pub mod stdlib;

use quench_runtime::{DepthCap, EntryRuntime, ExecutionMode, MemoryPolicy, Runtime, Teardown, jit_mode};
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

fn usage() -> String {
    let jit_flags = jit_mode::flags().collect::<Vec<_>>().join("|");
    format!("usage: quench-lua [{jit_flags}] [-e CODE] [SCRIPT [ARGS...]]")
}

/// Memory-first disables both function and loop compilation in the shared
/// runtime. Keep its tighter heap pacing for interpreter-only execution.
fn memory_policy(mode: ExecutionMode) -> MemoryPolicy {
    if mode == ExecutionMode::Compiled {
        MemoryPolicy::Throughput
    } else {
        MemoryPolicy::MemoryFirst
    }
}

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
    let program = compiler::compile_chunk(input, source_name).map_err(|err| err.to_string())?;
    let host = stdlib::LuaHost::new(source_name, script_args);
    let mut runtime = EntryRuntime::new(Runtime::new_bare(host), mode, memory_policy(mode), teardown);
    runtime
        .execute_bare(&program)
        .map_err(|err| format!("{err}"))
}

/// Parses Lua CLI flags/arguments and executes the selected chunks on the calling thread.
pub fn run_cli(args: &[String]) -> Result<ExitCode, String> {
    let Some((mode, evals, remaining)) = parse_cli_args(args)? else {
        println!("{}", usage());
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
        let file = entry.map_or(ChunkFile::Stdin, |(path, _)| ChunkFile::from_arg(path));
        execute_file(file, script_args.to_vec(), mode)?;
    }
    Ok(ExitCode::SUCCESS)
}

/// Where a script's source is read from: standard input (the argument `-`) or a file.
#[derive(Clone, Copy)]
enum ChunkFile<'a> {
    Stdin,
    Path(&'a str),
}

impl<'a> ChunkFile<'a> {
    fn from_arg(arg: &'a str) -> Self {
        if arg == "-" { Self::Stdin } else { Self::Path(arg) }
    }
}

fn execute_file(file: ChunkFile<'_>, script_args: Vec<String>, mode: ExecutionMode) -> Result<(), String> {
    let bytes = read_source_bytes(file)?;
    let source_name = match file {
        ChunkFile::Stdin => "=stdin".to_owned(),
        ChunkFile::Path(path) => file_chunk_name(path),
    };
    execute_chunk(
        &bytes,
        &source_name,
        script_args,
        mode,
        Teardown::ProcessExit,
    )
}

fn read_source_bytes(file: ChunkFile<'_>) -> Result<Vec<u8>, String> {
    match file {
        ChunkFile::Stdin => {
            let mut buf = Vec::new();
            std::io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| format!("cannot read stdin: {e}"))?;
            Ok(buf)
        }
        ChunkFile::Path(path) => {
            std::fs::read(path).map_err(|e| format!("cannot open {path}: {e}"))
        }
    }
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
