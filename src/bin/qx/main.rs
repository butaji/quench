//! `qx`: the instant feedback loop. QuenchCode and Lua run on the bytecode VM, and the Lua compiler
//! is the natively compiled generated one (`qc/gen/lua-compiler.qc`) this binary carries. Edits to
//! `qc/` take effect after `qx gen` and a rebuild; a `.qc` or `.lua` program file needs no rustc.
//!
//! ```text
//! qx build [-o OUT]               the runtime binary: the bootstrap and its image
//! qx watch [-o OUT]               the dev loop: each edit (.qc .lua .rs) runs the laws it affects
//! qx run FILE.qc|FILE.lua [args]   run a program
//! qx cost FILE [NAME]              static cost of each function; listing of NAME
//! qx laws [FILTER]                 run the laws, in parallel
//! qx diff [-u] REV1 REV2 [FILE]    bytecode and cost changes between revisions
//! qx repl [--lua]                  a line REPL
//! qx prof FILE.lua [args]          dynamic op counts, op pairs, Ir per handler
//! qx prim [--rebase] [NAME...]     Ir per iteration of bench/prims/NAME against lua5.4, luajit
//! qx test262 [opts]                run Test262 in parallel
//! qx js [--check] FILE.js           run JavaScript (the generated compiler, qc/gen/js-compiler.qc)
//! qx kernel FILE                  run a KQ program (src/kernel), print its final value
//! qx kq-run FILE                 the same program run as bytecode (src/kernel/bc, bcvm)
//! qx parse LANG FILE             a file's tree from the QC front end (qc/kernel/syntax.qc + LANG-syntax.qc)
//! qx parse-diff LANG FILE...      those trees against the oracle front end, in parallel
//! qx jstree FILE.js               a script's tree as KQ quoted data (the JS front end's lowering)
//! qx re-diff FILE|@LIST             the RegExps of JS files: the QC pattern parser against OXC, trees as KQ data
//! qx kq-js FILE.js                a JS script on the kernel as bytecode: its output
//! qx kq-lua FILE.lua [ARGS...]    a Lua chunk on the kernel as bytecode: its output, phase times on stderr
//! qx oracle                       every corpus on every tier, diffed against its oracle; the Test262 sample
//! qx rss CMD ARGS...               print peak resident set size in KB
//! qx gen                          src/vm/ops_gen.rs printed from qc/ops by qc/rust-ops.qc; src/qc/native/ from the programs
//! qx lint                         the single-source gate: repeated facts across Rust and QuenchCode
//! ```

mod dev;

use dev::{cost, diff, generate, js, jstree, kernel, laws, lua_kernel, oracle, parse, prim, prof, quench, re_diff, repl, rss, run, test262, watch};
#[cfg(feature = "lint")]
use dev::lint;

/// `qx` runs laws and par-map workers on many threads (`pool_alloc`).
#[global_allocator]
static ALLOC: ql::image::alloc::ImageAlloc<ql::pool_alloc::PoolAlloc> = ql::image::alloc::ImageAlloc::with_fallback(ql::pool_alloc::PoolAlloc);

/// The exit status of a failed subcommand.
const FAILURE: i32 = 1;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("usage: qx build|watch|run|cost|laws|diff|repl|prof|prim ...");
        std::process::exit(FAILURE);
    };
    #[cfg(feature = "clif")]
    if matches!(cmd.as_str(), "js" | "laws" | "test262" | "cost" | "oracle" | "diff" | "repl" | "watch") {
        ql::vm::clif::tier_native();
    }
    let result = match cmd.as_str() {
        quench::WORKER => quench::snapshot(rest),
        "build" => quench::command(rest),
        "watch" => watch::command(rest),
        "run" => run::command(rest),
        "cost" => cost::command(rest),
        "laws" => laws::command(rest),
        laws::ONE => laws::one(rest),
        "diff" => diff::command(rest),
        "gen" => generate::command(rest),
        "repl" => repl::command(rest),
        "prof" => prof::command(rest),
        "prim" => prim::command(rest),
        "test262" => test262::command(rest),
        "js" => js::command(rest),
        "kernel" => kernel::command("kernel", rest, ql::kernel::run_source),
        "kq-run" => kernel::command("kq-run", rest, ql::kernel::run_bc_source),
        "parse" => parse::command(rest),
        "parse-diff" => parse::diff(rest),
        "jstree" => jstree::command(rest),
        "re-diff" => re_diff::command(rest),
        "kq-js" => jstree::run(rest),
        "kq-lua" => lua_kernel::command(rest),
        "kq-p1" => lua_kernel::p1_command(rest),
        "oracle" => oracle::command(rest),
        "rss" => rss::command(rest),
        #[cfg(feature = "lint")]
        "lint" => lint::command(rest),
        #[cfg(not(feature = "lint"))]
        "lint" => Err("qx lint requires feature `lint`".into()),
        _ => Err(format!("unknown subcommand {cmd}")),
    };
    if let Err(e) = result {
        eprintln!("qx: {e}");
        std::process::exit(FAILURE);
    }
}
