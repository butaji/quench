//! The primitives the Cranelift printer calls, as a dev-time table (`pub mod callees`): each prim
//! without a body its Rust function's address, argument count and whether it returns a code
//! (`vm/wire.rs`), and the Rust paths the Blocks name as operands (`Arith::Add`). A prim with a body
//! is unfolded into its uses (`qc/unfold-prims.qc`), so no printed Block calls its function.

use proc_macro::Literal;

use super::model::{self, Kind, Program};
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

/// The table's row for a prim: `Callee { name, addr, nargs, coded }`.
fn row(name: &str, path: &str, n: usize, coded: bool) -> T {
    t().id("Callee").brace(
        t().id("name").p(":").lit(Literal::string(name)).p(",")
            .id("addr").p(":").path(&path.split("::").collect::<Vec<_>>()).id("as").p("*").id("const").paren(t()).id("as").id("usize").p(",")
            .id("nargs").p(":").usize(n).p(",")
            .id("coded").p(":").id(if coded { "true" } else { "false" }),
    )
}

/// `pub mod callees { ... }`.
pub fn expand(p: &Program) -> T {
    let rows = callable(p).into_iter().map(|(name, pr, n)| row(name, &pr.path, n, coded(pr.kind)));
    let table = fn_returning("table", vec_of(t().id("Callee")), t().id("vec").p("!").bracket(t().commas(rows)));
    let mut names = Vec::new();
    p.ops.iter().map(|&(_, b)| b).chain(p.bodies.iter().copied()).for_each(|b| p.consts(b, &mut names));
    names.sort();
    names.dedup();
    let consts = names.iter().map(|c| t().paren(t().lit(Literal::string(&c.key())).p(",").add(const_value(c)).id("as").id("u64")));
    let consts = fn_returning("consts", vec_of(t().paren(static_str().p(",").id("u64"))), t().id("vec").p("!").bracket(t().commas(consts)));
    let body = t().id("use").id("super").p("::").p("*").p(";").id("use").path(&["crate", "vm", "wire"]).p("::").id("Callee").p(";").add(table).add(consts);
    t().p("#").bracket(t().id("cfg").paren(t().id("feature").p("=").lit(Literal::string("clif"))))
        .id("pub").id("mod").id("callees").brace(body)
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
