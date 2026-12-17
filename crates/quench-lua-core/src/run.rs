//! Running a lowered chunk on a booted machine.

use quench_core::eval;
use quench_core::heap::Heap;
use quench_core::residual::{self, Flow, State};
use quench_core::kernel::{Fault, Machine};
use quench_core::read;
use quench_core::term::T;
use quench_lua_syntax::ast::Block;

use crate::lower::lower_program;

/// Lowers `chunk` and evaluates it on `m`. `Ok` when the chunk completes; `Err` with the
/// Lua-style message of an uncaught error. Output is left in `m.out`.
pub fn run_chunk(m: &mut Machine, chunk: &Block, script: &str, args: &[String]) -> Result<(), String> {
    let term = lower_program(&mut m.store, chunk, script, args).map_err(|e| e.to_string())?;
    if std::env::var_os("QUENCH_CORE_WORDS").is_some() {
        return run_words(m, term);
    }
    let term = if std::env::var_os("QUENCH_CORE_PE").is_some() { specialize(m, term, m.store.nil)? } else { term };
    let result = eval::eval(m, term).map_err(|f| fault_message(m, f))?;
    match escaped_error(m, result) {
        None => Ok(()),
        Some(value) => Err(error_text(m, value)),
    }
}

/// Runs `term` as words (spec rule W1): memory moves to the word heap, the partial evaluator
/// specializes the program, the residual is printed to closures and run. Output goes to `m.out`.
fn run_words(m: &mut Machine, term: T) -> Result<(), String> {
    let clock = Phases::start();
    let mut heap = Heap::new();
    let installs = residual::transfer(m, &mut heap);
    let code = specialize(m, term, installs)?;
    clock.mark("specialize");
    let native = std::env::var_os("QUENCH_CORE_NATIVE").is_some_and(|v| v == "1");
    let program = residual::compile_program(&m.store, &mut heap, code, native)?;
    clock.mark("print");
    clock.note(&format!("native: {} of {} functions", program.native.count, program.funcs.len()));
    let mut state = State::new(heap);
    let profiling = std::env::var_os("QUENCH_CORE_PROFILE").is_some();
    if profiling {
        state.profile = Some(vec![0; program.funcs.len()]);
    }
    let outcome = residual::run_main(&program, &mut state);
    clock.mark("run");
    if let Some(counts) = &state.profile {
        report_profile(&program, counts);
    }
    m.out.extend_from_slice(&state.heap.out);
    let value = match outcome {
        Ok(v) | Err(Flow::Abort(v)) => v,
        Err(Flow::Fault(f)) => return Err(format!("internal error: {:?}", f.map(|v| v.shape()))),
        Err(Flow::Tail(..)) => return Err("internal error: tail call escaped".into()),
    };
    let result = state.heap.to_term(value, &mut m.store);
    escaped_error(m, result).map_or(Ok(()), |v| Err(error_text(m, v)))
}

/// The residual of `term` (the first projection, `pe-program-with` in the DSL), after storing
/// the closures `installs` names.
fn specialize(m: &mut Machine, term: T, installs: T) -> Result<T, String> {
    let quoted = m.store.app("quote", &[term]);
    let quoted_installs = m.store.app("quote", &[installs]);
    let call = m.store.app("pe-program-with", &[quoted, quoted_installs]);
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
    m.pinned.push(value);
    let result = eval::eval(m, call);
    m.pinned.pop();
    match result {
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

/// Phase times on stderr when `QUENCH_CORE_TIMES` is set.
struct Phases(Option<std::cell::Cell<std::time::Instant>>);

impl Phases {
    fn start() -> Self {
        Self(std::env::var_os("QUENCH_CORE_TIMES").map(|_| std::cell::Cell::new(std::time::Instant::now())))
    }

    fn note(&self, text: &str) {
        if self.0.is_some() {
            eprintln!("{text}");
        }
    }

    fn mark(&self, phase: &str) {
        if let Some(t) = &self.0 {
            eprintln!("{phase}: {:?}", t.get().elapsed());
            t.set(std::time::Instant::now());
        }
    }
}

/// The most called residual functions, on stderr.
fn report_profile(program: &residual::Program, counts: &[u64]) {
    const SHOWN: usize = 12;
    const SOURCE: usize = 600;
    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(counts[i]));
    for &i in order.iter().take(SHOWN) {
        let label = &program.funcs[i].label;
        eprintln!("{:>10} f#{i}: {}", counts[i], &label[..label.len().min(SOURCE)]);
    }
}
