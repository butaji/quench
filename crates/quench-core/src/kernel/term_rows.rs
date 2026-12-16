//! Kernel rows that only exist on terms: they read or write the term store's facts, rules,
//! globals and emitted printers, or name a term by its identity. They have no word row.

use super::{Fault, Machine, call, lookup};
use crate::domain::Domain;
use crate::rule::Rule;
use crate::term::{Sym, T};

fn sym(m: &Machine, t: T) -> Result<Sym, Fault> {
    m.store.as_sym(t).ok_or(Fault::Type("sym", t))
}

fn items(m: &Machine, t: T) -> Result<&[T], Fault> {
    m.store.items(t).ok_or(Fault::Type("list", t))
}

/// `(value)` when the symbol `a[0]` names a global, else `()`: lets DSL code (the partial
/// evaluator) read a definition without faulting on an unbound name.
pub fn global(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let s = sym(m, a[0])?;
    Ok(match m.globals.get(&s) {
        Some(&v) => m.store.list(&[v]),
        None => m.store.nil,
    })
}

/// `(value)` of the primitive named `a[0]` applied to the list `a[1]`, or `()` when it
/// faults: the partial evaluator folds a pure row this way in code that may never run.
pub fn try_prim(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let s = sym(m, a[0])?;
    let p = lookup(&m.store, s).ok_or(Fault::NotCallable(a[0]))?;
    let args = items(m, a[1])?.to_vec();
    Ok(match call(m, p, &args) {
        Ok(v) => m.store.list(&[v]),
        Err(_) => m.store.nil,
    })
}

/// `(name arity effect result)` for the primitive named by symbol `a[0]`, or `()`; the PE
/// reads effects from here (a `pure` row with known arguments folds).
pub fn prim_info(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let s = sym(m, a[0])?;
    let Some(p) = lookup(&m.store, s) else { return Ok(m.store.nil) };
    let arity = match p.arity {
        Some(n) => m.store.int(n as i64),
        None => m.store.atom("any"),
    };
    let effect = m.store.atom(&format!("{:?}", p.effect).to_lowercase());
    let result = m.store.atom(p.result);
    Ok(m.store.list(&[a[0], arity, effect, result]))
}

pub fn join(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[name, x, y] = a else { return Err(Fault::Arity("join")) };
    let k = sym(m, name)?;
    Ok(m.facts.join(&mut m.store, k, x, y))
}

pub fn leq(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[name, x, y] = a else { return Err(Fault::Arity("leq")) };
    let k = sym(m, name)?;
    let holds = m.facts.leq(&mut m.store, k, x, y);
    Ok(m.truth(holds))
}

pub fn fact(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let k = sym(m, a[1])?;
    Ok(m.facts.get(a[0], k).unwrap_or(m.store.nil))
}

pub fn assert_fact(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[term, name, value] = a else { return Err(Fault::Arity("assert!")) };
    let k = sym(m, name)?;
    Ok(m.facts.assert(&mut m.store, term, k, value))
}

pub fn depend(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[term, name, value] = a else { return Err(Fault::Arity("depend!")) };
    let k = sym(m, name)?;
    m.facts.depend((term, k), value);
    Ok(value)
}

pub fn retire(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    m.facts.retire(a[0]);
    Ok(a[0])
}

pub fn retired(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let holds = m.facts.is_retired(a[0]);
    Ok(m.truth(holds))
}

pub fn lattice(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[name, bottom, top] = a else { return Err(Fault::Arity("lattice!")) };
    let k = sym(m, name)?;
    m.facts.declare(k, bottom, top);
    Ok(bottom)
}

pub fn rule(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let r = Rule::parse(&m.store, a[0]).map_err(|e| Fault::Syntax(e.0))?;
    m.rules.add(r);
    Ok(a[0])
}

pub fn rewrite(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let mut budget = usize::try_from(m.store.as_int(a[1]).ok_or(Fault::Type("int", a[1]))?)
        .map_err(|_| Fault::Bounds(a[1]))?;
    Ok(m.rules.rewrite(&mut m.store, &m.facts, a[0], &mut budget))
}

pub fn emit(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    m.emitted.push((a[0], a[1]));
    Ok(a[1])
}
