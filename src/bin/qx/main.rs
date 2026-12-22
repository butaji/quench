//! `qx`: the instant feedback loop on the QuenchCode kernel (src/kernel). A `.qc`, `.lua` or `.js`
//! program file needs no rustc.
//!
//! ```text
//! qx laws [FILTER]                 run the laws, in parallel
//! qx kernel FILE                  run a KQ program (src/kernel), print its final value
//! qx kq-run FILE                 the same program run as bytecode (src/kernel/bc, bcvm)
//! qx kq-surf FILE...             surface QC files expanded as one program, run as bytecode
//! qx parse LANG FILE             a file's tree from the QC front end (qc/kernel/syntax.qc + LANG-syntax.qc)
//! qx parse-diff LANG FILE...      those trees against the oracle front end, in parallel
//! qx jstree FILE.js               a script's tree as KQ quoted data (the JS front end's lowering)
//! qx kq-js FILE.js                a JS script on the kernel as bytecode: its output
//! qx kq-lua FILE.lua [ARGS...]    a Lua chunk on the kernel as bytecode: its output, phase times on stderr
//! qx prof CMD ARGS...             run a qx command counting the instructions and entries of each QC
//!                                 function in its kernel runs (on this thread): the top functions
//! qx kq-p1 FILE.lua              the P1 residual of a Lua chunk, as a KQ program
//! qx oracle                       every corpus on every tier, diffed against its oracle
//! qx rss CMD ARGS...               print peak resident set size in KB
//! ```

mod dev;

use dev::{jstree, kernel, laws, lua_kernel, oracle, parse, rss};

/// The exit status of a failed subcommand.
const FAILURE: i32 = 1;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = command(&args) {
        eprintln!("qx: {e}");
        std::process::exit(FAILURE);
    }
}

fn command(args: &[String]) -> Result<(), String> {
    let Some((cmd, rest)) = args.split_first() else {
        return Err("usage: qx laws|kernel|kq-run|parse|parse-diff|jstree|kq-js|kq-lua|kq-p1|oracle|rss|prof ...".into());
    };
    match cmd.as_str() {
        "laws" => laws::command(rest),
        laws::ONE => laws::one(rest),
        "kernel" => kernel::command("kernel", rest, ql::kernel::run_source),
        "kq-run" => kernel::command("kq-run", rest, ql::kernel::run_bc_source),
        "kq-surf" => kernel::surface(rest),
        "parse" => parse::command(rest),
        "parse-diff" => parse::diff(rest),
        "jstree" => jstree::command(rest),
        "kq-js" => jstree::run(rest),
        "kq-lua" => lua_kernel::command(rest),
        "prof" => dev::prof::command(rest, command),
        "kq-p1" => lua_kernel::p1_command(rest),
        "oracle" => oracle::command(rest),
        "rss" => rss::command(rest),
        _ => Err(format!("unknown subcommand {cmd}")),
    }
}
