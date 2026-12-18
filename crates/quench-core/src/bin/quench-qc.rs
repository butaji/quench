//! `quench-qc`: runs QuenchCode.
//!
//! * `quench-qc FILE.qc` loads FILE's module forms and runs its last form specialized on words;
//!   `--eval` runs it on the term evaluator instead. The value is printed unless it is `()`.
//! * `quench-qc --profile-check FILE.qc` specializes and prints FILE's main form without running
//!   it, and reports startup times, residual size and the cost of its loops.
//! * `quench-qc --test [--all | NAME]` runs the DSL test modules (`dsl/tests/*.qc`, listed in
//!   `dsl/modules.txt`): the quick ones, with `--all` also the `slow` ones, or only NAME (any kind).
//!   Each module's time is reported.
//! * `quench-qc --calibrate [--declared] OUT.rs` measures each kernel row's price under callgrind and
//!   writes the generated table (`kernel/prim_costs.rs`); `--declared` writes the declared prices.
//!
//! With `QUENCH_DEV=qc-live` the DSL (`dsl/*.qc`) is read from disk at start, so edits to the
//! interpreter, PE, rules and Lua semantics run without a Rust rebuild. Reports:
//! `QUENCH_TRACE=phases,rss,residual,loops,profile` (see `quench_core::trace`).

use std::io::Write;
use std::process::ExitCode;

use quench_core::calibrate;
use quench_core::calibrate::alloc::Counting;
use quench_core::qc::{self, Mode};
use quench_core::trace::Phases;
use quench_core::{dsl, read};

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--test"] => run_tests(None, false),
        ["--test", "--all"] => run_tests(None, true),
        ["--test", name] => run_tests(Some(name), false),
        ["--calibrate", out] => calibrate_to(out, false),
        ["--calibrate", "--declared", out] => calibrate_to(out, true),
        ["--calibrate-probe", name, size, calls] => probe(name, size, calls),
        ["--eval", file] => run_file(file, Mode::Eval),
        ["--profile-check", file] => run_file(file, Mode::Check),
        [file] => run_file(file, Mode::Words),
        _ => {
            eprintln!("usage: quench-qc [--eval | --profile-check] FILE.qc | quench-qc --test [--all | NAME]");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    outcome.map_or_else(
        |e| {
            eprintln!("quench-qc: {e}");
            ExitCode::from(EXIT_FAILURE)
        },
        |()| ExitCode::SUCCESS,
    )
}

fn run_tests(only: Option<&str>, all: bool) -> Result<(), String> {
    let timings = dsl::run_tests(only, all)?;
    for (name, time) in &timings {
        println!("{name:<24} {:>8} ms", time.as_millis());
    }
    println!("{} QuenchCode test modules pass", timings.len());
    Ok(())
}

fn calibrate_to(out: &str, declared_only: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find quench-qc: {e}"))?;
    let report = calibrate::run(&exe, std::path::Path::new(out), declared_only)?;
    print!("{report}");
    Ok(())
}

/// One probe process (`calibrate::probe`): its report line goes to stdout.
fn probe(name: &str, size: &str, calls: &str) -> Result<(), String> {
    let size = size.parse().map_err(|e| format!("bad size {size}: {e}"))?;
    let calls = calls.parse().map_err(|e| format!("bad call count {calls}: {e}"))?;
    println!("{}", calibrate::probe_main(name, size, calls)?);
    Ok(())
}

fn run_file(path: &str, mode: Mode) -> Result<(), String> {
    let src = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let clock = Phases::start();
    let mut m = dsl::boot().map_err(|(module, f)| format!("boot {module}: {f:?}"))?;
    clock.mark("boot", m.store.live());
    let value = qc::run_source(&mut m, &src, mode, &clock)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&m.out).map_err(|e| e.to_string())?;
    if value != m.store.nil {
        writeln!(out, "{}", read::print(&m.store, value)).map_err(|e| e.to_string())?;
    }
    Ok(())
}
