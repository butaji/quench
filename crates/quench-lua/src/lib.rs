//! Minimal Lua 5.4 front-end compiled onto `quench-runtime`'s bare VM realm.

#[cfg(feature = "layers")]
extern crate quench_layers;

pub mod ast;
pub mod compiler;
pub mod error;
pub mod lexer;
pub mod parser;
pub mod stdlib;

use quench_runtime::experiments::{self, Experiments};
use quench_runtime::{DepthCap, EntryRuntime, ExecutionMode, MemoryPolicy, Teardown, jit_mode};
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
    format!("usage: quench-lua [{jit_flags}] [--compile=inline|background] [-e CODE] [SCRIPT [ARGS...]]")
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

fn execute_chunk(
    input: &[u8],
    source_name: &str,
    script_args: Vec<String>,
    mode: ExecutionMode,
    teardown: Teardown,
) -> Result<(), String> {
    let program = compiler::compile_chunk(input, source_name).map_err(|err| err.to_string())?;
    let host = stdlib::LuaHost::new(source_name, script_args);
    EntryRuntime::run_bare_scalar_cli(
        host,
        program,
        mode,
        memory_policy(mode),
        teardown,
        compiler::GLOBAL_ENV_NAME,
        stdlib::LuaHost::initialize_scalar,
    )
    .map_err(|err| format!("{err}"))
}

/// Parses Lua CLI flags/arguments and executes the selected chunks on the calling thread.
pub fn run_cli(args: &[String]) -> Result<ExitCode, String> {
    let Some(cli) = parse_cli_args(args)? else {
        println!("{}", usage());
        return Ok(ExitCode::SUCCESS);
    };
    run_selected_with(cli, |_| {})
}

/// Only a script operand selects Lua in the shared CLI. In particular, a trailing
/// `.lua` argument after JavaScript `-e` belongs to the evaluated program.
pub fn run_if_script(args: &[String]) -> Option<Result<ExitCode, String>> {
    run_if_script_with(args, |_| {})
}

/// As [`run_if_script`], invoking `on_policy` with the selected [`MemoryPolicy`] once Lua
/// mode selection completes and before allocating the VM.
pub fn run_if_script_with(
    args: &[String],
    on_policy: impl FnOnce(MemoryPolicy),
) -> Option<Result<ExitCode, String>> {
    let mut cli = CliArgs::new(args);
    while let Some((flag, rest)) = cli.remaining.split_first() {
        if !flag.starts_with('-') {
            let extension = std::path::Path::new(flag).extension();
            return (extension == Some(SOURCE_EXTENSION.as_ref()))
                .then(|| run_selected_with(cli, on_policy));
        }
        cli.apply(flag)?.ok()?;
        cli.remaining = rest;
    }
    None
}

fn run_selected_with(
    cli: CliArgs<'_>,
    on_policy: impl FnOnce(MemoryPolicy),
) -> Result<ExitCode, String> {
    let CliArgs { mode, experiments, evals, remaining } = cli;
    experiments::choose(experiments)
        .map_err(|_| "development experiments were fixed before the command line".to_owned())?;
    let mode = jit_mode::install(mode.unwrap_or_default());
    on_policy(memory_policy(mode));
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
struct CliArgs<'a> {
    mode: Option<DepthCap>,
    experiments: Experiments,
    evals: Vec<&'a str>,
    remaining: &'a [String],
}

impl<'a> CliArgs<'a> {
    fn new(remaining: &'a [String]) -> Self {
        Self { mode: None, experiments: Experiments::default(), evals: Vec::new(), remaining }
    }

    fn apply(&mut self, flag: &str) -> Option<Result<(), String>> {
        if jit_mode::is_flag(flag) {
            Some(jit_mode::select(&mut self.mode, flag))
        } else {
            self.experiments.apply_flag(flag)
        }
    }
}

fn parse_cli_args(mut args: &[String]) -> Result<Option<CliArgs<'_>>, String> {
    let mut cli = CliArgs::new(args);
    while let Some((arg, rest)) = args.split_first() {
        args = match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--" => {
                args = rest;
                break;
            }
            "-" => break,
            "-e" => {
                let (code, tail) = rest.split_first().ok_or("'-e' needs argument")?;
                cli.evals.push(code.as_str());
                tail
            }
            flag if flag.starts_with("-e") => {
                cli.evals.push(&flag["-e".len()..]);
                rest
            }
            flag if flag.starts_with('-') => {
                cli.apply(flag).ok_or_else(|| format!("unrecognized option '{flag}'"))??;
                rest
            }
            _ => break,
        };
    }
    cli.remaining = args;
    Ok(Some(cli))
}
