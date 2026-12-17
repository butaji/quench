//! Kernel rows over facts: `join`, `leq`, `fact` and `assert!` run in both worlds. Each is a thin
//! shell over the one body in `fact.rs`; the world supplies its lattice and fact tables.

use crate::domain::{Domain, Outcome};
use crate::fact;
use crate::kernel::Fault;

/// `kind` if it is a symbol (the name of a lattice), else a type fault.
fn kind_of<D: Domain>(d: &D, kind: D::Value) -> Outcome<D::Value> {
    if d.is_sym(kind) { Ok(kind) } else { Err(Fault::Type("sym", kind)) }
}

pub fn join<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[kind, x, y] = a else { return Err(Fault::Arity("join")) };
    let kind = kind_of(d, kind)?;
    Ok(fact::lub(d, kind, x, y))
}

pub fn leq<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[kind, x, y] = a else { return Err(Fault::Arity("leq")) };
    let kind = kind_of(d, kind)?;
    let holds = fact::below(d, kind, x, y);
    Ok(d.truth(holds))
}

pub fn fact<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[subject, kind] = a else { return Err(Fault::Arity("fact")) };
    let kind = kind_of(d, kind)?;
    Ok(d.fact_get(subject, kind).unwrap_or_else(|| d.nil()))
}

pub fn assert_fact<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[subject, kind, value] = a else { return Err(Fault::Arity("assert!")) };
    let kind = kind_of(d, kind)?;
    Ok(fact::learn(d, subject, kind, value))
}
