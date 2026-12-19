//! The primitives the Cranelift printer calls, as a dev-time table (`pub mod callees`): each prim
//! without a body its Rust function's address, argument count and whether it returns a code
//! (`vm/wire.rs`), and the Rust paths the Blocks name as operands (`Arith::Add`). A prim with a body
//! is unfolded into its uses (`qc/unfold-prims.qc`), so no printed Block calls its function.

use std::collections::BTreeSet;

use proc_macro::Literal;

use super::model::{self, Kind, Program};
use super::prim::{rust_ty, slot_payload};
use crate::emit::R;
use crate::tokens::{T, t};

/// The prims the Cranelift printer calls, by name.
fn callable(p: &Program) -> Vec<(&String, &model::Prim, usize)> {
    let mut v: Vec<_> = p.prims.iter().filter(|(_, pr)| !matches!(pr.kind, Kind::End | Kind::Refine) && pr.body.is_none()).filter_map(|(n, pr)| Some((n, pr, pr.arity?))).collect();
    v.sort_by_key(|(n, _, _)| n.as_str());
    v
}

/// The kinds whose prim returns a code and its payload (an `Option` or a `Result`).
fn coded(kind: Kind) -> bool {
    matches!(kind, Kind::Try | Kind::TryAct | Kind::Opt | Kind::Frame)
}

/// The address of a prim. A coded prim's is typed as its row declares it: its receiver, its
/// parameters, its slot (the payload its callers decode) and the code it returns. A mismatch with
/// its Rust function does not compile.
fn address(pr: &model::Prim) -> R<T> {
    let path = t().path(&pr.path.split("::").collect::<Vec<_>>());
    if !coded(pr.kind) {
        return Ok(path.id("as").p("*").id("const").paren(t()).id("as").id("usize"));
    }
    let sig = pr.sig.as_ref().ok_or_else(|| format!("{}: a coded prim has no signature", pr.path))?;
    let mut params = vec![rust_ty("vm")?];
    for s in &sig.params {
        params.push(rust_ty(s)?);
    }
    params.push(t().p("*").id("mut").path(&["crate", "vm", "wire", "Out"]).p("<").add(slot_payload(pr.kind, &sig.ret)?).p(">"));
    let fn_ty = t().id("extern").lit(Literal::string("rust-preserve-none")).id("fn").paren(t().commas(params)).p("->").id("u64");
    Ok(t().paren(path.id("as").add(fn_ty)).id("as").id("usize"))
}

/// The table's row for a prim: `Callee { name, addr, nargs, coded }`.
fn row(name: &str, pr: &model::Prim, n: usize) -> R<T> {
    Ok(t().id("Callee").brace(
        t().id("name").p(":").lit(Literal::string(name)).p(",")
            .id("addr").p(":").add(address(pr)?).p(",")
            .id("nargs").p(":").usize(n).p(",")
            .id("coded").p(":").id(if coded(pr.kind) { "true" } else { "false" }),
    ))
}

/// `const fn word<T: Word>() {}` and a `const` that calls it on each parameter type a typed address
/// names (the receiver included): a parameter that is not one machine word does not compile.
fn words(p: &Program) -> R<T> {
    let mut tys = BTreeSet::from(["vm".to_string()]);
    for (_, pr, _) in callable(p).into_iter().filter(|(_, pr, _)| coded(pr.kind)) {
        let sig = pr.sig.as_ref().ok_or_else(|| format!("{}: a coded prim has no signature", pr.path))?;
        tys.extend(sig.params.iter().cloned());
    }
    let calls = tys.iter().map(|s| Ok(t().id("word").p("::").p("<").add(rust_ty(s)?).p(">").paren(t()).p(";"))).collect::<R<Vec<T>>>()?;
    let calls = calls.into_iter().fold(t(), T::add);
    let def = t().id("const").id("fn").id("word").p("<").id("T").p(":").path(&["crate", "vm", "wire", "Word"]).p(">").paren(t()).brace(t());
    let check = t().id("const").id("_").p(":").paren(t()).p("=").brace(calls).p(";");
    Ok(def.add(check))
}

/// `pub mod callees { ... }`.
pub fn expand(p: &Program) -> R<T> {
    let rows = callable(p).into_iter().map(|(name, pr, n)| row(name, pr, n)).collect::<R<Vec<T>>>()?;
    let table = fn_returning("table", vec_of(t().id("Callee")), t().id("vec").p("!").bracket(t().commas(rows)));
    let mut names = Vec::new();
    p.ops.iter().map(|&(_, b)| b).chain(p.bodies.iter().copied()).for_each(|b| p.consts(b, &mut names));
    names.sort();
    names.dedup();
    let consts = names.iter().map(|c| t().paren(t().lit(Literal::string(&c.key())).p(",").add(const_value(c)).id("as").id("u64")));
    let consts = fn_returning("consts", vec_of(t().paren(static_str().p(",").id("u64"))), t().id("vec").p("!").bracket(t().commas(consts)));
    let body = t().id("use").id("super").p("::").p("*").p(";").id("use").path(&["crate", "vm", "wire"]).p("::").id("Callee").p(";").add(words(p)?).add(table).add(consts);
    Ok(t().p("#").bracket(t().id("cfg").paren(t().id("feature").p("=").lit(Literal::string("clif"))))
        .id("pub").id("mod").id("callees").brace(body))
}

/// A constant's Rust expression: the path, `offset_of!(TYPE, FIELD)` or `size_of::<TYPE>()`.
fn const_value(c: &model::Const) -> T {
    let path = |p: &str| t().path(&p.split("::").collect::<Vec<_>>());
    match c {
        model::Const::Path(p) => t().paren(path(p)),
        model::Const::Offset(ty, f) => path("std::mem::offset_of").p("!").paren(path(ty).p(",").id(f)),
        model::Const::Size(ty) => path("std::mem::size_of").p("::").p("<").add(path(ty)).p(">").paren(t()),
    }
}

/// `pub fn NAME() -> RET { BODY }`.
fn fn_returning(name: &str, ret: T, body: T) -> T {
    t().id("pub").id("fn").id(name).paren(t()).p("->").add(ret).brace(body)
}

/// `Vec<INNER>`.
fn vec_of(inner: T) -> T {
    t().id("Vec").p("<").add(inner).p(">")
}

/// `&'static str`.
fn static_str() -> T {
    t().p("&").label("static").id("str")
}
