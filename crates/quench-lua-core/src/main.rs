//! `quench-lua-core <file.lua> [args...]`: runs a Lua program on the new core and writes its
//! standard output. An uncaught error prints `lua: <message>` to stderr and exits with 1.
//! `quench-lua-core --why time <file.lua> [args...]` runs the program and reports its costliest
//! residual functions on stderr (`why.rs`).
//! `quench-lua-core --profile-check <file.lua> [args...]` specializes the program without running
//! it and prints the profile check report (startup, residual size, loop costs).

use std::io::Write;
use std::process::ExitCode;

use quench_core::trace::Phases;
use quench_lua_core::run::run_chunk;
use quench_lua_core::why::{self, Mode};
use quench_lua_syntax::parse_chunk;
use quench_lua_core::run::check_chunk;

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

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let (action, rest) = match argv.split_first() {
        Some((flag, rest)) if flag == PROFILE_CHECK => (Action::Check, rest),
        Some((flag, rest)) if flag == why::WHY_FLAG => match why::parse(rest) {
            Ok((mode, rest)) => {
                why::enable(mode);
                (Action::Run(Some(mode)), rest)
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
    let code = match load_and_run(path, args, action) {
        Ok(()) => ExitCode::SUCCESS,
        Err(status) => ExitCode::from(status),
    };
    limits_report();
    code
}

const LIMITS: &str = "limits";
const PROC_STATUS: &str = "/proc/self/status";
const RSS_KEYS: [&str; 3] = ["VmRSS:", "RssAnon:", "RssFile:"];
const KB_FIELD: usize = 0;

/// `QUENCH_TRACE=limits`: one line on stderr with the memory this process holds at exit (`VmRSS`,
/// `RssAnon` and `RssFile` from `/proc/self/status`, in kB) and its page faults so far (`getrusage`).
fn limits_report() {
    if !quench_core::trace::on(LIMITS) {
        return;
    }
    let status = std::fs::read_to_string(PROC_STATUS).unwrap_or_default();
    let kb = |key: &str| {
        status.lines().find_map(|line| line.strip_prefix(key)?.split_whitespace().nth(KB_FIELD)?.parse::<u64>().ok()).unwrap_or(0)
    };
    // SAFETY: rusage is plain old data; zeroed is a valid value, and getrusage fills it.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: valid pointer to a local rusage.
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) };
    let [rss, anon, file] = RSS_KEYS.map(kb);
    eprintln!(
        "QUENCH_LIMITS VmRSS_kb={rss} RssAnon_kb={anon} RssFile_kb={file} minflt={} majflt={}",
        usage.ru_minflt, usage.ru_majflt
    );
}

/// Parses and runs the program, then writes its output. `Err` is the exit status; the
/// diagnostic has been printed.
fn load_and_run(path: &str, args: &[String], action: Action) -> Result<(), u8> {
    let clock = Phases::start();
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
    let outcome = match action {
        Action::Run(_) => run_chunk(&mut machine, &chunk, path, args, &clock),
        Action::Check => check_chunk(&mut machine, &chunk, path, args, &clock),
    };
    write_stdout(&machine.out).map_err(|e| {
        eprintln!("quench-lua-core: cannot write stdout: {e}");
        EXIT_FAILURE
    })?;
    if let Action::Run(Some(mode)) = action {
        why::report(mode, &clock);
    }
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
