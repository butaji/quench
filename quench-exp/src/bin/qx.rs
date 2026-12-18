//! `qx`: the instant feedback loop. QuenchCode and Lua run from disk on the bytecode VM, and the
//! Lua compiler is built from `qc/lua-*.qc` at start, so no edit to a `.qc` or `.lua` file waits
//! for rustc.
//!
//! ```text
//! qx run FILE.qc|FILE.lua [args]   run a program
//! qx cost FILE [NAME]              static cost of each function; listing of NAME
//! qx laws [FILTER]                 run the laws, in parallel
//! qx diff [-u] REV1 REV2 [FILE]    bytecode and cost changes between revisions
//! qx repl [--lua]                  a line REPL
//! qx prof FILE.lua [args]          dynamic op counts, op pairs, Ir per handler
//! qx prim [--rebase] [NAME...]     Ir per iteration of bench/prims/NAME against lua5.4, luajit
//! qx ledger [--update]             the Rust ledger: files by class, violations
//! ```

use ql::dev::{cost, diff, laws, ledger, prim, prof, repl, run};

/// The exit status of a failed subcommand.
const FAILURE: i32 = 1;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("usage: qx run|cost|laws|diff|repl|prof|prim|ledger ...");
        std::process::exit(FAILURE);
    };
    let result = match cmd.as_str() {
        "run" => run::command(rest),
        "cost" => cost::command(rest),
        "laws" => laws::command(rest),
        laws::ONE => laws::one(rest),
        "diff" => diff::command(rest),
        "repl" => repl::command(rest),
        "ledger" => ledger::command(rest),
        "prof" => prof::command(rest),
        "prim" => prim::command(rest),
        _ => Err(format!("unknown subcommand {cmd}")),
    };
    if let Err(e) = result {
        eprintln!("qx: {e}");
        std::process::exit(FAILURE);
    }
}
