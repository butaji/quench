//! `qx`: the instant feedback loop on the QuenchCode kernel (src/kernel). A `.qc`, `.lua` or `.js`
//! program file needs no rustc.
//!
//! ```text
//! qx check [WORD...]             every check (qc/qx/check/, on the kernel); WORDs pick corpora or tiers
//! qx build [OUT]                 the quench binary (default target/quench): the seed and the prebuilt QC programs
//! qx qc FILE [ARGS...]            a surface-QC program on the kernel, as bytecode
//! qx job TIER KIND FILE [ARGS]    one program on one kernel tier: its outcome (a job of qx check)
//! qx kernel FILE                  run a KQ program (src/kernel), print its final value
//! qx kq-run FILE                 the same program run as bytecode (src/kernel/bc, bcvm)
//! qx kq-surf FILE...             surface QC files expanded as one program, run as bytecode
//! qx kq-clif FILE                the same program as machine code (qc/kernel/clif.qc, src/clif/print)
//! qx kq-forms FILE               its machine forms
//! qx kq-image FILE OUT            its machine-code image; qx kq-native IMAGE ARGS... runs one
//! qx parse LANG FILE             a file's tree from the QC front end (qc/kernel/syntax/core.qc + qc/kernel/syntax/LANG*.qc)
//! qx parse-diff LANG FILE...      those trees against the oracle front end, in parallel
//! qx jstree FILE.js               a script's tree as KQ quoted data (the JS front end's lowering)
//! qx kq-js FILE.js                a JS script on the kernel as bytecode: its output
//! qx kq-lua FILE.lua [ARGS...]    a Lua chunk on the kernel as bytecode: its output, phase times on stderr
//! qx prof CMD ARGS...             run a qx command counting the instructions and entries of each QC
//!                                 function in its kernel runs (on this thread): the top functions
//! qx kq-p1 FILE.lua              the P1 residual of a Lua chunk, as a KQ program
//! ```

mod dev;

use dev::{check, job, jstree, kernel, lua_kernel, parse};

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
        return Err("usage: qx check|qc|job|kernel|kq-run|kq-clif|kq-forms|kq-image|kq-native|parse|parse-diff|jstree|kq-js|kq-lua|kq-p1|prof ...".into());
    };
    match cmd.as_str() {
        "check" => check::command(rest),
        "qc" => check::qc(rest),
        "build" => check::build(rest),
        "job" => job::command(rest),
        "kernel" => kernel::command("kernel", rest, ql::kernel::run_source),
        "kq-run" => kernel::command("kq-run", rest, ql::kernel::run_source),
        "kq-surf" => kernel::surface(rest),
        "kq-clif" => kernel::command("kq-clif", rest, ql::kernel::native::run),
        "kq-forms" => kernel::forms(rest),
        "kq-image" => kernel::image(rest),
        "kq-native" => kernel::native(rest),
        "parse" => parse::command(rest),
        "parse-diff" => parse::diff(rest),
        "jstree" => jstree::command(rest),
        "kq-js" => jstree::run(rest),
        "kq-lua" => lua_kernel::command(rest),
        "prof" => dev::prof::command(rest, command),
        "kq-p1" => lua_kernel::p1_command(rest),
        _ => Err(format!("unknown subcommand {cmd}")),
    }
}
