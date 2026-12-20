//! `qc_ops!("qc/ops/prims.qc", "qc/ops/math.qc", ...)`: the interpreter's handlers printed from
//! their QuenchCode Block definitions. The program is data:
//!
//! - `(defprim NAME KIND RUST-FUNCTION COST [BODY])`: a primitive block, the leaf every op is
//!   composed of, with the machine body `qc/unfold-prims.qc` unfolds (the Cranelift printer);
//! - `(defword (NAME PARAM...) EXPR)`: a machine word a prim body uses;
//! - `(defblock (NAME PARAM...) BLOCK)`: a named Block, inlined by `(call NAME ARG...)`;
//! - `(defop (FAMILY PARAM...) BLOCK (OP ARG...)...)`: one op per row, its PARAMs bound to the
//!   row's ARGs (a family without rows is the op FAMILY itself). A row `OP:FACT` is a variant: the
//!   op's handler specialized to a proved fact, which a cell swaps to once the fact holds and back
//!   when it is invalidated (the run stage).
//!
//! It expands to `h_<Op>` per op (and its `#[cold]` slow handlers, `block.rs`), `handler(op)`,
//! `specialized(op, fact)` (a variant's handler), `operands(op)` (the cell layout each op's operand leaves imply) and `PRIMS` (name, cost). Built as
//! token trees from the shared reader's Blocks; no Rust text is printed or parsed.

mod block;
mod callee;
mod leaf;
pub mod model;
pub mod native;
pub mod prim;

use std::collections::BTreeSet;

use proc_macro::{Literal, TokenStream};

use crate::block::{Blocks, Ref};
use crate::emit::R;
use crate::reader::read_all;
use crate::tokens::{T, t};

pub use model::{Kind, Program};

/// Prints the typed payload decode shared by the handler and native Block printers.
fn decode(o: &T, ty: T) -> T {
    t().p("<").add(ty).id("as").path(&["crate", "vm", "wire", "Decode"]).p(">").p("::").id("decode").paren(t().id("c").p(",").p("&").add(o.clone()))
}

/// The ops' definitions, read by both stages (the handlers and natively compiled QuenchCode).
pub const SOURCES: &[&str] = &["qc/ops/prims.qc", "qc/ops/data.qc", "qc/ops/math.qc", "qc/ops/cmp.qc", "qc/ops/table.qc", "qc/ops/call.qc", "qc/ops/loops.qc"];

/// The ops program, and `const NAME: &str`, its sources' text (which makes them inputs of the
/// expansion: it is rebuilt when one changes).
pub fn load(name: &str) -> R<(Program, T)> {
    let root = std::env::var("CARGO_MANIFEST_DIR").map_err(|_| "qc_ops!: CARGO_MANIFEST_DIR is not set")?;
    let (mut b, mut forms, mut texts) = (Blocks::default(), Vec::new(), Vec::new());
    for path in SOURCES {
        let full = std::path::Path::new(&root).join(path);
        let src = std::fs::read(&full).map_err(|e| format!("qc_ops!: {}: {e}", full.display()))?;
        let file = read_all(&mut b, &src)?;
        forms.extend_from_slice(b.items(file.payload()));
        texts.push(t().id("include_str").p("!").paren(t().lit(Literal::string(&full.display().to_string()))));
    }
    let text = t().id("concat").p("!").paren(t().commas(texts));
    let source = t().id("const").id(name).p(":").p("&").id("str").p("=").add(text).p(";");
    Ok((Program::read(b, &forms)?, source))
}

/// The prims' Rust functions (`qc_prims!`): the bodies `qc/ops/prims.qc` gives, printed by `prim`.
pub fn expand_prims() -> R<TokenStream> {
    Ok(prim::expand()?.into())
}

pub fn expand() -> R<TokenStream> {
    let (program, source) = load("SOURCE")?;
    let mut out = t().id("pub").paren(t().id("crate")).add(source);
    for (op, body) in &program.ops {
        out = out.add(block::Printer::new(&program, op).op(*body)?);
    }
    Ok(out.add(callee::expand(&program)?).add(handler_fn(&program)).add(specialized_fn(&program)).add(operands_fn(&program)?).add(costs(&program)).into())
}

/// The `Op` variant of the op named `name` in the sources: the name itself, unless `src/op.rs`
/// names the variant differently (its table's `= "..."` entries, which keep the op's printed name).
pub fn variant(name: &str) -> &str {
    match name {
        "SelfOp" => "SelfMethod",
        other => other,
    }
}

/// `pub const fn NAME(op: Op) -> RET { match op { Op::X => arm, ... } }`: exhaustive over `Op`.
fn op_match(name: &str, ret: &str, arms: impl Iterator<Item = (String, T)>) -> T {
    let arms = arms.fold(t(), |acc, (op, arm)| acc.path(&["Op", variant(&op)]).p("=>").add(arm).p(","));
    let body = t().id("match").id("op").brace(arms);
    t().id("pub").id("const").id("fn").id(name).paren(t().id("op").p(":").id("Op")).p("->").id(ret).brace(body)
}

/// The ops, without their variants.
fn generic(p: &Program) -> impl Iterator<Item = &(String, Ref)> {
    p.ops.iter().filter(|(name, _)| !name.contains(':'))
}

fn handler_fn(p: &Program) -> T {
    op_match("handler", "Handler", generic(p).map(|(op, _)| (op.clone(), t().id(&leaf::handler_name(op)))))
}

/// `specialized(op, fact)`: the handler of `op` specialized to `fact`, if the op has that variant.
fn specialized_fn(p: &Program) -> T {
    let mut arms = t();
    for (name, _) in p.ops.iter().filter(|(name, _)| name.contains(':')) {
        let (op, fact) = name.split_once(':').unwrap_or_default();
        let pat = t().paren(t().path(&["Op", variant(op)]).p(",").path(&["Fact", fact]));
        arms = arms.add(pat).p("=>").id("Some").paren(t().id(&leaf::handler_name(name))).p(",");
    }
    arms = arms.id("_").p("=>").id("None").p(",");
    let params = t().id("op").p(":").id("Op").p(",").id("fact").p(":").id("Fact");
    let ret = t().id("Option").p("<").id("Handler").p(">");
    let body = t().id("match").paren(t().id("op").p(",").id("fact")).brace(arms);
    t().id("pub").id("const").id("fn").id("specialized").paren(params).p("->").add(ret).brace(body)
}

/// The cell words an op's operand leaves imply: its constant field (k), jump target (j), site (s).
fn operands_fn(p: &Program) -> R<T> {
    let mut arms = Vec::new();
    for (op, body) in generic(p) {
        let mut leaves = Vec::new();
        p.leaves(*body, &mut |kind, field| leaves.push((kind.to_string(), field.to_string())));
        variant_leaves(p, op, *body)?;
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

/// A variant runs in its op's cells: its operand leaves must be the op's.
fn variant_leaves(p: &Program, op: &str, body: Ref) -> R<()> {
    let kinds = |b: Ref| {
        let mut l = BTreeSet::new();
        p.leaves(b, &mut |k, f| {
            if matches!(k, "k" | "j" | "s") {
                l.insert((k.to_string(), f.to_string()));
            }
        });
        l
    };
    let own = kinds(body);
    for (name, v) in p.ops.iter().filter(|(name, _)| name.split(':').next() == Some(op) && name.contains(':')) {
        if kinds(*v) != own {
            return Err(format!("qc_ops!: {name}: its cell layout differs from {op}'s"));
        }
    }
    Ok(())
}

fn costs(p: &Program) -> T {
    let rows = p.costs.iter().map(|(n, c)| t().paren(t().lit(Literal::string(n)).p(",").lit(Literal::i64_unsuffixed(*c))));
    let ty = t().p("&").bracket(t().paren(t().p("&").id("str").p(",").id("u32")));
    t().id("pub").id("const").id("PRIMS").p(":").add(ty).p("=").p("&").bracket(t().commas(rows)).p(";")
}
