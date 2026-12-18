//! `QUENCH_DEV=mix-interp` and `QUENCH_DEV=mix`: the chunk's AST term (`qc_ast`) runs on the Lua
//! interpreter written in QuenchCode (`dsl/lua-interp.qc`), either directly or specialized first
//! by the partial evaluator `mix` (`dsl/mix.qc`): the first Futamura projection. This file makes
//! no Lua decisions; it loads the modules and evaluates the terms.

use quench_core::dsl;
use quench_core::eval;
use quench_core::kernel::Machine;
use quench_core::pipeline::fault_message;
use quench_core::term::T;
use quench_core::trace::{Phases, dev};
use quench_lua_syntax::ast::Block;

use crate::qc_ast;

/// The dev switch that selects the mix path: `mix` specializes, `mix-interp` interprets.
#[must_use]
pub fn requested() -> bool {
    dev("mix") || dev("mix-interp")
}

/// Runs `chunk` (with the script arguments) through the interpreter, or its P1 residual.
pub fn run_mix(m: &mut Machine, chunk: &Block, script: &str, args: &[String], clock: &Phases) -> Result<(), String> {
    load_modules(m)?;
    let ast = qc_ast::block(&mut m.store, chunk);
    m.pinned.push(ast);
    let interp = m.store.atom("lua-interp-prog");
    let quoted_ast = m.store.app("quote", &[ast]);
    let (program, inputs) = if dev("mix-interp") {
        (interp, vec![quoted_ast])
    } else {
        let mix_call = m.store.app("mx-mix", &[interp, quoted_ast]);
        let residual = eval_term(m, mix_call)?;
        clock.mark("mix", m.store.live());
        (m.store.app("quote", &[residual]), Vec::new())
    };
    // Built after mix: a collection during mix frees what no root holds.
    let call = run_call(m, program, inputs, script, args);
    let result = run_term(m, call);
    clock.mark("run", m.store.live());
    result
}

/// `(mx-run-c program (list inputs... args script))`, the run of `program` on the script inputs.
fn run_call(m: &mut Machine, program: T, mut inputs: Vec<T>, script: &str, args: &[String]) -> T {
    let arg_ts: Vec<T> = args.iter().map(|a| m.store.bytes(a.as_bytes())).collect();
    let arg_list = m.store.list(&arg_ts);
    let script_t = m.store.bytes(script.as_bytes());
    inputs.push(m.store.app("quote", &[arg_list]));
    inputs.push(m.store.app("quote", &[script_t]));
    let call_args = m.store.app("list", &inputs);
    m.store.app("mx-run-c", &[program, call_args])
}

/// Loads the manifest's support modules (`mix`, `lua-interp`, ...) into `m`, live under
/// `QUENCH_DEV=qc-live`.
fn load_modules(m: &mut Machine) -> Result<(), String> {
    for module in dsl::modules(dsl::Kind::Support) {
        eval::run(m, &module.text).map_err(|f| format!("module {}: {}", module.name, fault_message(m, f)))?;
    }
    Ok(())
}

fn eval_term(m: &mut Machine, term: T) -> Result<T, String> {
    eval::eval(m, term).map_err(|f| fault_message(m, f))
}

fn run_term(m: &mut Machine, term: T) -> Result<(), String> {
    eval_term(m, term).map(|_| ())
}
