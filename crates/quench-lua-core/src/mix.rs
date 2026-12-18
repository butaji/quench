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

/// The DSL modules the mix paths need, in load order (on top of the booted DSL).
const MIX_MODULES: &[(&str, &str)] = &[
    ("mix", include_str!("../../quench-core/dsl/mix.qc")),
    ("lua-interp", include_str!("../../quench-core/dsl/lua-interp.qc")),
];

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
    let arg_ts: Vec<T> = args.iter().map(|a| m.store.bytes(a.as_bytes())).collect();
    let arg_list = m.store.list(&arg_ts);
    let quoted_ast = m.store.app("quote", &[ast]);
    let quoted_args = m.store.app("quote", &[arg_list]);
    let script_t = m.store.bytes(script.as_bytes());
    let quoted_script = m.store.app("quote", &[script_t]);
    let interp = m.store.atom("lua-interp-prog");
    let result = if dev("mix-interp") {
        let call_args = m.store.app("list", &[quoted_ast, quoted_args, quoted_script]);
        let call = m.store.app("mx-run-c", &[interp, call_args]);
        clock.mark("interp", m.store.live());
        run_term(m, call)
    } else {
        let mix_call = m.store.app("mx-mix", &[interp, quoted_ast]);
        let residual = eval_term(m, mix_call)?;
        m.pinned.push(residual);
        clock.mark("mix", m.store.live());
        let quoted_residual = m.store.app("quote", &[residual]);
        let call_args = m.store.app("list", &[quoted_args, quoted_script]);
        let call = m.store.app("mx-run-c", &[quoted_residual, call_args]);
        run_term(m, call)
    };
    clock.mark("run", m.store.live());
    result
}

/// Loads the mix modules into `m` (`dsl::source` honours `QUENCH_DEV=qc-live`).
fn load_modules(m: &mut Machine) -> Result<(), String> {
    for (name, text) in MIX_MODULES {
        let src = dsl::source(name, text);
        eval::run(m, &src).map_err(|f| format!("module {name}: {}", fault_message(m, f)))?;
    }
    Ok(())
}

fn eval_term(m: &mut Machine, term: T) -> Result<T, String> {
    eval::eval(m, term).map_err(|f| fault_message(m, f))
}

fn run_term(m: &mut Machine, term: T) -> Result<(), String> {
    eval_term(m, term).map(|_| ())
}
