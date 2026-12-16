//! Running a lowered chunk on a booted machine.

use quench_core::eval;
use quench_core::kernel::{Fault, Machine};
use quench_core::read;
use quench_core::term::T;
use quench_lua_syntax::ast::Block;

use crate::lower::lower_program;

/// Lowers `chunk` and evaluates it on `m`. `Ok` when the chunk completes; `Err` with the
/// Lua-style message of an uncaught error. Output is left in `m.out`.
pub fn run_chunk(m: &mut Machine, chunk: &Block, script: &str, args: &[String]) -> Result<(), String> {
    let term = lower_program(&mut m.store, chunk, script, args).map_err(|e| e.to_string())?;
    let term = if std::env::var_os("QUENCH_CORE_PE").is_some() { specialize(m, term)? } else { term };
    let result = eval::eval(m, term).map_err(|f| fault_message(m, f))?;
    match escaped_error(m, result) {
        None => Ok(()),
        Some(value) => Err(error_text(m, value)),
    }
}

/// The residual of `term` (the first projection, `pe-program` in the DSL).
fn specialize(m: &mut Machine, term: T) -> Result<T, String> {
    let quoted = m.store.app("quote", &[term]);
    let call = m.store.app("pe-program", &[quoted]);
    let residual = eval::eval(m, call).map_err(|f| fault_message(m, f))?;
    if std::env::var_os("QUENCH_CORE_PE_DUMP").is_some() {
        eprintln!("{}", read::print(&m.store, residual));
    }
    Ok(residual)
}

/// The error value of an uncaught error payload `(lua-error v)`, if `result` is one.
fn escaped_error(m: &Machine, result: T) -> Option<T> {
    let is_error = m.store.head(result).is_some_and(|s| m.store.name(s) == "lua-error");
    if is_error { m.store.items(result).and_then(|items| items.get(1).copied()) } else { None }
}

/// The text of an error value, as the Lua `tostring` of it (evaluated by the DSL).
fn error_text(m: &mut Machine, value: T) -> String {
    let quoted = m.store.app("quote", &[value]);
    let call = m.store.app("lua-tostr", &[quoted]);
    match eval::eval(m, call) {
        Ok(text) => m.store.as_bytes(text).map_or_else(|| read::print(&m.store, value), |b| String::from_utf8_lossy(b).into_owned()),
        Err(_) => read::print(&m.store, value),
    }
}

fn fault_message(m: &Machine, fault: Fault) -> String {
    match fault {
        Fault::User(t) => format!("uncaught user fault: {}", read::print(&m.store, t)),
        Fault::NotCallable(t) => format!("internal error: not callable: {}", read::print(&m.store, t)),
        other => format!("internal error: {other:?}"),
    }
}
