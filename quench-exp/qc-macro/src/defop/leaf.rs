//! Block leaves: the operand forms of a Block and their readings in a handler. Leaves: `(r X
//! [OFF])` register, `(p X [OFF])` register address, `(k X)` the cell's constant, `(i X)` signed
//! immediate, `(n X)` unsigned field, `(s d)` site, `(j d)` jump target, `(t N)` temporary, `vm`,
//! `base`, `next` (the next cell), `cell` (this cell, which a fill may specialize), integers and
//! Rust paths (`Arith::Add`).

use proc_macro::Literal;

use super::Program;
use crate::block::{Atom, Ref};
use crate::emit::R;
use crate::tokens::{T, t};

/// Collects the operand leaves `(KIND FIELD ...)` of `b` (kind k, j, s ...).
pub fn leaves(p: &Program, b: Ref, out: &mut Vec<(String, String)>) {
    let Some(items) = p.b.list(b) else { return };
    if let [kind, field, ..] = *items
        && let (Some(kind), Some(field)) = (p.b.sym(kind), p.b.sym(field))
        && kind.len() == 1
    {
        out.push((kind.to_string(), field.to_string()));
    }
    items.iter().for_each(|&i| leaves(p, i, out));
}

/// The temporaries `(t N)` a handler's own body binds (not its `rt` handlers').
pub fn temps(p: &Program, b: Ref, out: &mut std::collections::BTreeSet<i64>) {
    let Some(items) = p.b.list(b) else { return };
    match p.b.form(b) {
        Some(("t", &[n])) => _ = p.int(n).map(|n| out.insert(n)),
        Some(("rt", _)) => {}
        _ => items.iter().for_each(|&i| temps(p, i, out)),
    }
}

/// `h_<Op>`, or `h_<Op>_<Fact>` for a variant.
pub fn handler_name(name: &str) -> String {
    format!("h_{}", name.replace(':', "_"))
}

pub fn temp(n: i64) -> String {
    format!("t_{n}")
}

pub(super) fn next_cell() -> T {
    t().id("unsafe").brace(t().id("pc").p(".").id("add").paren(t().id("NEXT")))
}

pub fn path(p: &str) -> T {
    t().path(&p.split("::").collect::<Vec<_>>())
}

/// `i.F()` + OFF for a field leaf `(_ F [OFF])`.
pub(super) fn field(p: &Program, items: &[Ref], signed: bool) -> R<T> {
    let f = p.sym(items[1])?;
    let f = if signed { format!("s{f}") } else { f.to_string() };
    let read = t().id("i").p(".").id(&f).paren(t());
    Ok(match items.get(2).map(|&o| p.b.atom(o)) {
        Some(Atom::Int(off)) => read.p("+").lit(Literal::usize_unsuffixed(off as usize)),
        _ => read,
    })
}

pub(super) fn atom(p: &Program, a: Ref) -> R<T> {
    Ok(match p.b.atom(a) {
        Atom::Sym(b"next") => next_cell(),
        Atom::Sym(b"cell") => t().id("pc").p(".").id("cast_mut").paren(t()),
        Atom::Sym(_) => path(p.sym(a)?),
        Atom::Int(n) => t().lit(Literal::i64_unsuffixed(n)),
        _ => return Err(format!("qc_ops!: unknown operand {}", p.text(a))),
    })
}

pub(super) fn leaf(p: &Program, items: &[Ref]) -> R<T> {
    let base = || t().id("base").p(",");
    Ok(match p.sym(items[0])? {
        "r" => t().id("reg").paren(base().add(field(p, items, false)?)),
        "p" => t().id("at").paren(base().add(field(p, items, false)?)),
        "k" => t().id("i").p(".").id("konst").paren(t().id("OP")),
        "i" => t().path(&["Value", "int"]).paren(field(p, items, true)?),
        "n" => field(p, items, false)?,
        "s" => t().id("i").p(".").id("site").paren(t()),
        "j" => t().id("i").p(".").id("target").paren(t()),
        "t" => t().id(&temp(p.int(items[1])?)),
        other => return Err(format!("qc_ops!: unknown leaf {other}")),
    })
}
