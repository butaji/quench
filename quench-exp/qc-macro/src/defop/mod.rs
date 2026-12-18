//! `qc_ops!("qc/ops/prims.qc", "qc/ops/math.qc", ...)`: the interpreter's handlers printed from
//! their QuenchCode Block definitions. The program is data:
//!
//! - `(defprim NAME KIND RUST-FUNCTION COST)`: a primitive block, the leaf every op is composed of;
//! - `(defblock (NAME PARAM...) BLOCK)`: a named Block, inlined by `(call NAME ARG...)`;
//! - `(defop (FAMILY PARAM...) BLOCK (OP ARG...)...)`: one op per row, its PARAMs bound to the
//!   row's ARGs (a family without rows is the op FAMILY itself).
//!
//! It expands to `h_<Op>` per op (and its `#[cold]` slow handlers, `block.rs`), `handler(op)`,
//! `operands(op)` (the cell layout each op's operand leaves imply) and `PRIMS` (name, cost). Built as
//! token trees from the shared reader's `Tree`s; no Rust text is printed or parsed.

mod block;
pub mod model;
mod shim;

use std::collections::BTreeSet;

use proc_macro::{Literal, TokenStream};

use crate::emit::R;
use crate::reader::read_all;
use crate::tokens::{T, t};

pub use model::{Kind, Program, list, sym};

pub fn expand(paths: &[String]) -> R<TokenStream> {
    let root = std::env::var("CARGO_MANIFEST_DIR").map_err(|_| "qc_ops!: CARGO_MANIFEST_DIR is not set")?;
    let (mut forms, mut track) = (Vec::new(), t());
    for path in paths {
        let full = std::path::Path::new(&root).join(path);
        let src = std::fs::read(&full).map_err(|e| format!("qc_ops!: {}: {e}", full.display()))?;
        forms.extend(read_all(&src)?);
        // The sources are inputs of the expansion: rebuild when one changes.
        let bytes = t().id("include_bytes").p("!").paren(t().lit(Literal::string(&full.display().to_string())));
        track = track.id("const").id("_").p(":").p("&").bracket(t().id("u8")).p("=").add(bytes).p(";");
    }
    let program = Program::read(&forms)?;
    let mut out = track;
    for (op, body) in &program.ops {
        out = out.add(block::Printer::new(&program, op).op(body)?);
    }
    Ok(out.add(shim::expand(&program)).add(handler_fn(&program)).add(operands_fn(&program)?).add(costs(&program)).into())
}

/// `pub const fn NAME(op: Op) -> RET { match op { Op::X => arm, ... } }`: exhaustive over `Op`.
fn op_match(name: &str, ret: &str, arms: impl Iterator<Item = (String, T)>) -> T {
    let arms = arms.fold(t(), |acc, (op, arm)| acc.path(&["Op", &op]).p("=>").add(arm).p(","));
    let body = t().id("match").id("op").brace(arms);
    t().id("pub").id("const").id("fn").id(name).paren(t().id("op").p(":").id("Op")).p("->").id(ret).brace(body)
}

fn handler_fn(p: &Program) -> T {
    op_match("handler", "Handler", p.ops.iter().map(|(op, _)| (op.clone(), t().id(&format!("h_{op}")))))
}

/// The cell words an op's operand leaves imply: its constant field (k), jump target (j), site (s).
fn operands_fn(p: &Program) -> R<T> {
    let mut arms = Vec::new();
    for (op, body) in &p.ops {
        let mut leaves = Vec::new();
        model::leaves(body, &mut leaves);
        let konst: BTreeSet<&String> = leaves.iter().filter(|(kind, _)| kind == "k").map(|(_, f)| f).collect();
        let has = |k: &str| t().id(if leaves.iter().any(|(kind, _)| kind == k) { "true" } else { "false" });
        let field = match konst.first() {
            Some(f) if konst.len() == 1 => t().id("Some").paren(t().path(&["Field", &f.to_uppercase()])),
            Some(_) => return Err(format!("qc_ops!: {op} names two constant fields")),
            None => t().id("None"),
        };
        let fields = t().id("konst").p(":").add(field).p(",").id("jumps").p(":").add(has("j")).p(",").id("cached").p(":").add(has("s"));
        arms.push((op.clone(), t().id("Operands").brace(fields)));
    }
    Ok(op_match("operands", "Operands", arms.into_iter()))
}

fn costs(p: &Program) -> T {
    let rows = p.costs.iter().map(|(n, c)| t().paren(t().lit(Literal::string(n)).p(",").lit(Literal::i64_unsuffixed(*c))));
    let ty = t().p("&").bracket(t().paren(t().p("&").id("str").p(",").id("u32")));
    t().id("pub").id("const").id("PRIMS").p(":").add(ty).p("=").p("&").bracket(t().commas(rows)).p(";")
}
