//! `quench-lua-core <file.lua> [args...]`: runs a Lua program on the new core and writes its
//! standard output. An uncaught error prints `lua: <message>` to stderr and exits with 1.

use std::io::Write;
use std::process::ExitCode;

use quench_core::dsl;
use quench_core::trace::Phases;
use quench_lua_core::run::run_chunk;
use quench_lua_syntax::parse_chunk;

const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    let mut argv = std::env::args().skip(1);
    let Some(path) = argv.next() else {
        eprintln!("usage: quench-lua-core <file.lua> [args...]");
        return ExitCode::from(EXIT_USAGE);
    };
    let args: Vec<String> = argv.collect();
    match load_and_run(&path, &args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(status) => ExitCode::from(status),
    }
}

/// Parses and runs the program, then writes its output. `Err` is the exit status; the
/// diagnostic has been printed.
fn load_and_run(path: &str, args: &[String]) -> Result<(), u8> {
    let clock = Phases::start();
    let source = std::fs::read(path).map_err(|e| {
        eprintln!("quench-lua-core: cannot read {path}: {e}");
        EXIT_FAILURE
    })?;
    let chunk = parse_chunk(&source).map_err(|e| {
        eprintln!("lua: {path}:{e}");
        EXIT_FAILURE
    })?;
    let mut machine = dsl::boot().map_err(|(module, fault)| {
        eprintln!("quench-lua-core: boot {module}: {fault:?}");
        EXIT_USAGE
    })?;
    clock.mark("boot+parse", machine.store.live());
    let outcome = run_chunk(&mut machine, &chunk, path, args, &clock);
    write_stdout(&machine.out).map_err(|e| {
        eprintln!("quench-lua-core: cannot write stdout: {e}");
        EXIT_FAILURE
    })?;
    outcome.map_err(|message| {
        eprintln!("lua: {message}");
        EXIT_FAILURE
    })
}

fn write_stdout(out: &[u8]) -> std::io::Result<()> {
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(out)?;
    stdout.flush()
}
