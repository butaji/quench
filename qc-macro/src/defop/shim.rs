//! The primitives as a dev-time table: each prim a shim over its Rust function, in the handlers'
//! convention (`rust-preserve-none`), so a printer that does not run in rustc (`dev-clif`) calls
//! them by address. Printed under `cfg(feature = "clif")` and derived from `prims.qc` and the uses in
//! the Blocks: the function and its argument count come from the program, the argument and result
//! types from the Rust function itself (the `FromWord` and `Wire` conversions are inferred,
//! `vm/wire.rs`). Also printed: the Rust paths the Blocks name as operands (`Arith::Add`).

use proc_macro::Literal;

use super::model::{self, Kind, Program};
use crate::tokens::{T, t};

/// The prims the Cranelift printer calls through a shim: those without a body. A prim with a body is
/// unfolded into its uses (`qc/unfold-prims.qc`), so no printed Block calls it.
fn callable(p: &Program) -> Vec<(&String, &model::Prim, usize)> {
    let mut v: Vec<_> = p.prims.iter().filter(|(_, pr)| !matches!(pr.kind, Kind::End | Kind::Refine) && pr.body.is_none()).filter_map(|(n, pr)| Some((n, pr, pr.arity?))).collect();
    v.sort_by_key(|(n, _, _)| n.as_str());
    v
}

fn word_params(n: usize) -> T {
    (0..n).fold(t(), |acc, i| acc.id(&format!("a{i}")).p(":").id("u64").p(","))
}

/// `PATH(FromWord::from_word(a0), ...)`.
fn rust_call(path: &str, n: usize) -> T {
    let args = (0..n).map(|i| t().path(&["FromWord", "from_word"]).paren(t().id(&format!("a{i}"))));
    t().path(&path.split("::").collect::<Vec<_>>()).paren(t().commas(args))
}

/// A prim whose Rust function takes and returns machine words (a value, a unit): the Cranelift
/// printer calls it directly, at its address.
fn direct(kind: Kind) -> bool {
    matches!(kind, Kind::Val | Kind::Act | Kind::Sync)
}

/// The table row of a direct prim: its address and its argument count, no result slot.
fn direct_row(name: &str, path: &str, n: usize) -> T {
    t().id("Shim").brace(
        t().id("name").p(":").lit(Literal::string(name)).p(",")
            .id("addr").p(":").path(&path.split("::").collect::<Vec<_>>()).id("as").p("*").id("const").paren(t()).id("as").id("usize").p(",")
            .id("nargs").p(":").usize(n).p(",")
            .id("shape").p(":").id("Shape").p("::").id("Direct"),
    )
}

/// The shim, its typed call and its table row, for the prim numbered `i`.
fn one(i: usize, name: &str, path: &str, n: usize) -> (T, T) {
    let call_fn = format!("c_{i}");
    let typed = t().id("fn").id(&call_fn).paren(word_params(n)).p("->").id("impl").id("Wire").brace(rust_call(path, n));
    let params = t().id("out").p(":").p("*").id("mut").id("Out").p(",").add(word_params(n));
    let forward = t().id("Wire").p("::").id("put").paren(t().id(&call_fn).paren(t().commas((0..n).map(|k| t().id(&format!("a{k}"))))).p(",").id("out"));
    let extern_fn = t().id("pub").id("extern").lit(Literal::string("rust-preserve-none")).id("fn").id(&model::shim_symbol(name)).paren(params).p("->").id("u64").brace(forward);
    let row = t().id("Shim").brace(
        t().id("name").p(":").lit(Literal::string(name)).p(",")
            .id("addr").p(":").id(&model::shim_symbol(name)).id("as").p("*").id("const").paren(t()).id("as").id("usize").p(",")
            .id("nargs").p(":").usize(n).p(",")
            .id("shape").p(":").id(&format!("shape{n}")).paren(t().id(&call_fn)),
    );
    (typed.add(extern_fn), row)
}

/// `pub mod shims { ... }`.
pub fn expand(p: &Program) -> T {
    let prims = callable(p);
    let (mut defs, mut rows) = (t(), Vec::new());
    for (i, (name, pr, n)) in prims.iter().enumerate() {
        if direct(pr.kind) {
            rows.push(direct_row(name, &pr.path, *n));
            continue;
        }
        let (d, r) = one(i, name, &pr.path, *n);
        defs = defs.add(d);
        rows.push(r);
    }
    let table = fn_returning("table", vec_of(t().id("Shim")), t().id("vec").p("!").bracket(t().commas(rows)));
    let mut names = Vec::new();
    p.ops.iter().map(|&(_, b)| b).chain(p.bodies.iter().copied()).for_each(|b| p.consts(b, &mut names));
    names.sort();
    names.dedup();
    let consts = names.iter().map(|c| t().paren(t().lit(Literal::string(&c.key())).p(",").add(const_value(c)).id("as").id("u64")));
    let consts = fn_returning("consts", vec_of(t().paren(static_str().p(",").id("u64"))), t().id("vec").p("!").bracket(t().commas(consts)));
    let body = t().id("use").id("super").p("::").p("*").p(";").id("use").path(&["crate", "vm", "wire"]).p("::").p("*").p(";").add(defs).add(table).add(consts);
    t().p("#").bracket(t().id("cfg").paren(t().id("feature").p("=").lit(Literal::string("clif"))))
        .p("#").bracket(t().id("allow").paren(t().id("dead_code")))
        .id("pub").id("mod").id("shims").brace(body)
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
