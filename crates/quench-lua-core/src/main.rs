//! `quench-lua-core <file.lua> [args...]`: runs a Lua program on the new core and writes its
//! standard output. An uncaught error prints `lua: <message>` to stderr and exits with 1.
//! `quench-lua-core --why time <file.lua> [args...]` runs the program and reports its costliest
//! residual functions on stderr (`why.rs`).
//! `quench-lua-core --profile-check <file.lua> [args...]` specializes the program without running
//! it and prints the profile check report (startup, residual size, loop costs).

#![cfg_attr(
    all(target_os = "linux", target_env = "gnu", not(test)),
    no_main,
    feature(exitcode_exit_method)
)]

use std::io::Write;
use std::process::ExitCode;

include!(concat!(env!("OUT_DIR"), "/cli_link_inputs.rs"));

use quench_core::pipeline::Teardown;
use quench_core::trace::Phases;
use quench_lua_core::run::{run_chunk, run_restored};
use quench_lua_core::snapshot::{self, Plan};
use quench_lua_core::why::{self, Mode};
use quench_lua_syntax::ast::Block;
use quench_lua_syntax::parse_chunk;
use quench_lua_core::run::check_chunk;

#[cfg(all(target_os = "linux", target_env = "gnu", not(test)))]
#[path = "../../cli_entry.rs"]
mod cli_entry;
#[cfg(all(target_os = "linux", target_env = "gnu", not(test)))]
#[path = "../../cli_stdio.rs"]
mod cli_stdio;

// Entered from the C runtime, as the other CLIs do: the Rust start would read `/proc/self/maps`
// for the main thread's stack guard, a cost every run pays before its first line.
#[cfg(all(target_os = "linux", target_env = "gnu", not(test)))]
#[unsafe(no_mangle)]
extern "C" fn main(_: libc::c_int, _: *const *const libc::c_char) -> libc::c_int {
    cli_stdio::open_standard_streams();
    // SAFETY: preserve the Rust executable's SIGPIPE disposition before I/O.
    if unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) } == libc::SIG_ERR {
        cli_entry::exit(ExitCode::FAILURE);
    }
    cli_entry::exit(run())
}

#[cfg(not(all(target_os = "linux", target_env = "gnu", not(test))))]
fn main() -> ExitCode {
    run()
}

/// Small requests come from Quench's size-classed allocator: the run frees cells and argument
/// buffers in bulk and asks for the same sizes again, which a general-purpose allocator pays a
/// size search and coalescing for on every call.
#[global_allocator]
static ALLOCATOR: quench_alloc::QuenchAlloc = quench_alloc::QuenchAlloc::new();

const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;
const PROFILE_CHECK: &str = "--profile-check";

/// What to do with the parsed program.
#[derive(Clone, Copy)]
enum Action {
    /// Run the program, then print the `--why` report of this mode, if any.
    Run(Option<Mode>),
    Check,
}

fn run() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let (action, rest) = match argv.split_first() {
        Some((flag, rest)) if flag == PROFILE_CHECK => (Action::Check, rest),
        Some((flag, rest)) if flag == why::WHY_FLAG => match why::parse(rest) {
            Ok((mode, rest)) => {
                why::enable(mode);
                (if mode.runs() { Action::Run(Some(mode)) } else { Action::Check }, rest)
            }
            Err(message) => {
                eprintln!("quench-lua-core: {message}");
                return ExitCode::from(EXIT_USAGE);
            }
        },
        _ => (Action::Run(None), &argv[..]),
    };
    let Some((path, args)) = rest.split_first() else {
        eprintln!("usage: quench-lua-core [--profile-check] <file.lua> [args...]");
        return ExitCode::from(EXIT_USAGE);
    };
    let plan = plan_for(action, path);
    quench_alloc::QuenchAlloc::enable();
    let code = match load_and_run(path, args, action, plan) {
        Ok(()) => ExitCode::SUCCESS,
        Err(status) => ExitCode::from(status),
    };
    limits_report();
    code
}

/// The snapshot decision comes before the allocator is enabled: a restore maps the dump arena, and
/// a recording starts it, both before the process allocates through the small-object allocator.
fn plan_for(action: Action, path: &str) -> Plan {
    match action {
        Action::Run(None) => snapshot::plan(std::path::Path::new(path)),
        _ => Plan::Off,
    }
}

const LIMITS: &str = "limits";
const RSS_KEYS: [&str; 3] = ["VmRSS:", "RssAnon:", "RssFile:"];

/// `QUENCH_TRACE=limits`: one line on stderr with the memory this process holds at exit (`VmRSS`,
/// `RssAnon` and `RssFile` from `/proc/self/status`, in kB) and its page faults so far (`getrusage`).
fn limits_report() {
    if !quench_core::trace::on(LIMITS) {
        return;
    }
    // SAFETY: rusage is plain old data; zeroed is a valid value, and getrusage fills it.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: valid pointer to a local rusage.
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) };
    let [rss, anon, file] = RSS_KEYS.map(quench_core::trace::proc_kb);
    eprintln!(
        "QUENCH_LIMITS VmRSS_kb={rss} RssAnon_kb={anon} RssFile_kb={file} minflt={} majflt={}",
        usage.ru_minflt, usage.ru_majflt
    );
}

/// Parses and runs the program, then writes its output. `Err` is the exit status; the
/// diagnostic has been printed.
fn load_and_run(path: &str, args: &[String], action: Action, plan: Plan) -> Result<(), u8> {
    let clock = Phases::start();
    let (outcome, machine, chunk) = match plan {
        Plan::Restore(restored) => {
            let snapshot::Restored { mut machine, printed } = restored;
            let outcome = run_restored(&mut machine, printed, path, args, &clock);
            (outcome, machine, None)
        }
        Plan::Off | Plan::Record(_) => {
            let (machine, chunk, outcome) = run_fresh(path, args, action, &plan, &clock)?;
            (outcome, machine, Some(chunk))
        }
    };
    let written = write_stdout(&machine.out);
    if let Action::Run(Some(mode)) = action {
        why::report(mode, &clock);
    }
    Teardown::Process.end((machine, chunk));
    written.map_err(|e| {
        eprintln!("quench-lua-core: cannot write stdout: {e}");
        EXIT_FAILURE
    })?;
    outcome.map_err(|message| {
        eprintln!("lua: {message}");
        EXIT_FAILURE
    })
}

/// Parses and runs `path` on a booted machine, recording its snapshot when the plan asks for one.
fn run_fresh(path: &str, args: &[String], action: Action, plan: &Plan, clock: &Phases) -> Result<(quench_core::kernel::Machine, Block, Result<(), String>), u8> {
    let source = std::fs::read(path).map_err(|e| {
        eprintln!("quench-lua-core: cannot read {path}: {e}");
        EXIT_FAILURE
    })?;
    clock.mark("read", 0);
    let chunk = parse_chunk(&source).map_err(|e| {
        eprintln!("lua: {path}:{e}");
        EXIT_FAILURE
    })?;
    clock.mark("parse", 0);
    let mut machine = quench_core::pipeline::boot().map_err(|(module, fault)| {
        eprintln!("quench-lua-core: boot {module}: {fault:?}");
        EXIT_USAGE
    })?;
    clock.mark("load", machine.store.live());
    machine.teardown = Teardown::Process;
    let record = match plan {
        Plan::Record(rec) => Some(rec),
        _ => None,
    };
    let outcome = match action {
        Action::Run(_) => run_chunk(&mut machine, &chunk, path, args, clock, record),
        Action::Check => check_chunk(&mut machine, &chunk, path, args, clock),
    };
    Ok((machine, chunk, outcome))
}

fn write_stdout(out: &[u8]) -> std::io::Result<()> {
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(out)?;
    stdout.flush()
}
