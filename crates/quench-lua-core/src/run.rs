//! Running a lowered chunk on a booted machine.

use quench_core::eval;
use quench_core::kernel::Machine;
use quench_core::pipeline::{self, fault_message};
use quench_core::read;
use quench_core::term::T;
use quench_core::trace::Phases;
use quench_lua_syntax::ast::Block;
use quench_lua_syntax::parse_chunk;

use crate::lower::lower_program;
use crate::peer;
use crate::qc_lower::lower_qc;

/// Lowers `chunk` and evaluates it on `m`. `Ok` when the chunk completes; `Err` with the
/// Lua-style message of an uncaught error. Output is left in `m.out`.
pub fn run_chunk(m: &mut Machine, chunk: &Block, script: &str, args: &[String], clock: &Phases) -> Result<(), String> {
    if crate::mix::requested() {
        return crate::mix::run_mix(m, chunk, script, args, clock);
    }
    let term = lower_term(m, chunk, script, args)?;
    if std::env::var_os("QUENCH_CORE_WORDS").is_some() {
        clock.mark("lower", m.store.live());
        return run_words(m, term, clock);
    }
    let term = if std::env::var_os("QUENCH_CORE_PE").is_some() { pipeline::specialize(m, term, m.store.nil, m.store.nil, &Phases::start())? } else { term };
    let result = eval::eval(m, term).map_err(|f| fault_message(m, f))?;
    match escaped_error(m, result) {
        None => Ok(()),
        Some(value) => Err(error_text(m, value)),
    }
}

/// Lowers `chunk` and specializes it without running it (`--profile-check`): the report is
/// printed on stdout.
pub fn check_chunk(m: &mut Machine, chunk: &Block, script: &str, args: &[String], clock: &Phases) -> Result<(), String> {
    let term = lower_term(m, chunk, script, args)?;
    clock.mark("lower", m.store.live());
    pipeline::check(m, term, clock, Some(&warm_term))?;
    peer::print_bars(script, args);
    Ok(())
}

/// The term of the program: lowered in QuenchCode under `QUENCH_DEV=qc-lower`, else by the Rust
/// lowering (which is also what the QuenchCode lowering falls back to).
fn lower_term(m: &mut Machine, chunk: &Block, script: &str, args: &[String]) -> Result<T, String> {
    m.input = Some(run_input(m, script, args));
    if quench_core::trace::dev("qc-lower")
        && let Some(term) = lower_qc(m, chunk)?
    {
        return Ok(term);
    }
    lower_program(&mut m.store, chunk).map_err(|e| e.to_string())
}

/// The run's input the host gives the program: the script, then its arguments.
fn run_input(m: &mut Machine, script: &str, args: &[String]) -> T {
    let items: Vec<T> = std::iter::once(script).chain(args.iter().map(String::as_str)).map(|s| m.store.bytes(s.as_bytes())).collect();
    m.store.list(&items)
}

/// Runs `term` on the shared path (`pipeline::run_words`): specialized, printed, run on words.
fn run_words(m: &mut Machine, term: T, clock: &Phases) -> Result<(), String> {
    let result = pipeline::run_words(m, term, clock, Some(&warm_term))?;
    escaped_error(m, result).map_or(Ok(()), |v| Err(error_text(m, v)))
}

/// The term of the empty program: specializing it stores the whole runtime library (the library cache).
fn warm_term(m: &mut Machine) -> Result<T, String> {
    let empty = parse_chunk(b"").map_err(|e| e.to_string())?;
    lower_program(&mut m.store, &empty).map_err(|e| e.to_string())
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
    m.pinned.push(value);
    let result = eval::eval(m, call);
    m.pinned.pop();
    match result {
        Ok(text) => m.store.as_bytes(text).map_or_else(|| read::print(&m.store, value), |b| String::from_utf8_lossy(b).into_owned()),
        Err(_) => read::print(&m.store, value),
    }
}
