//! `QUENCH_DEV=direct`: a program runs without the partial evaluator. Its term gets the rule
//! expansion the partial evaluator's input needs (macros such as `and` and `when` are rules), and
//! every DSL closure it reaches by name, and every closure of a boot cell, is printed as an
//! unspecialized residual definition. The program is printed with the residual printer and run
//! on words, as `run_words` runs a specialized one.

use rustc_hash::FxHashSet;

use super::{Printed, execute, pe_words};
use crate::eval::EXPAND_BUDGET;
use crate::heap::Heap;
use crate::kernel::Machine;
use crate::residual::{self, Leaves};
use crate::rule;
use crate::term::{Sym, T};
use crate::trace::Phases;

/// Runs `term` without specializing it. Output is appended to `m.out`.
pub(super) fn run(m: &mut Machine, term: T, clock: &Phases) -> Result<T, String> {
    let mut heap = Heap::new();
    let installs = residual::transfer(m, &mut heap);
    pe_words::fill_globals(m, &mut heap);
    let code = program(m, term, installs)?;
    clock.mark("direct.program", m.store.live());
    let register = residual::register_default(false);
    let program = residual::compile_program_seeded(&m.store, &mut heap, code, false, Leaves::Inline, register, None)?;
    clock.mark("print", m.store.live());
    execute(m, Printed { heap, program, code }, clock)
}

/// The residual program of `term`: the DSL closures it reaches are definitions, and `term` runs
/// after the boot closures `installs` (`(addr index closure)`) are stored.
fn program(m: &mut Machine, term: T, installs: T) -> Result<T, String> {
    let term = expand(m, term);
    let mut todo = Vec::new();
    pe_words::mentioned(&m.store, term, &mut todo);
    let mut stores = Vec::new();
    for ins in m.store.items(installs).unwrap_or_default().to_vec() {
        let &[addr, index, closure] = m.store.items(ins).ok_or("install")? else { return Err("install".into()) };
        let closure = closure_parts(m, closure).ok_or("install is not a closure")?;
        let f = expand_fn(m, closure.0, closure.1);
        pe_words::mentioned(&m.store, f, &mut todo);
        stores.push(m.store.app("store!", &[addr, index, f]));
    }
    let mut forms = definitions(m, todo)?;
    stores.push(term);
    forms.push(m.store.app("do", &stores));
    Ok(m.store.app("do", &forms))
}

/// `(define name (fn params body))` for every DSL closure the names reach, expanded.
fn definitions(m: &mut Machine, mut todo: Vec<Sym>) -> Result<Vec<T>, String> {
    let mut seen = FxHashSet::default();
    let mut forms = Vec::new();
    while let Some(s) = todo.pop() {
        if !seen.insert(s) {
            continue;
        }
        let Some(&v) = m.globals.get(&s) else { continue };
        let Some(closure) = closure_parts(m, v) else { continue };
        let f = expand_fn(m, closure.0, closure.1);
        pe_words::mentioned(&m.store, f, &mut todo);
        let name = m.store.sym_term(s);
        forms.push(m.store.app("define", &[name, f]));
    }
    Ok(forms)
}

/// The `(params, body)` of a closure value without an environment.
fn closure_parts(m: &Machine, v: T) -> Option<(T, T)> {
    let &[head, params, body, env] = m.store.items(v)? else { return None };
    let closed = m.store.items(env).is_some_and(<[T]>::is_empty);
    (m.store.is(head, "closure") && closed).then_some((params, body))
}

/// `(fn params body)` with `body` expanded by the rules.
fn expand_fn(m: &mut Machine, params: T, body: T) -> T {
    let body = expand(m, body);
    m.store.app("fn", &[params, body])
}

/// `t` rewritten by the rules of `m` to a normal form (the expansion the partial evaluator sees).
fn expand(m: &mut Machine, t: T) -> T {
    let mut budget = EXPAND_BUDGET;
    rule::rewrite(m, t, &mut budget)
}
