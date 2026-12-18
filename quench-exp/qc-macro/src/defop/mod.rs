//! `qc_ops!("qc/ops/prims.qc", "qc/ops/math.qc", ...)`: the interpreter's handlers printed from
//! their QuenchCode Block definitions. The program is data:
//!
//! - `(defprim NAME KIND RUST-FUNCTION COST)`: a primitive block, the leaf every op is composed of;
//! - `(defblock (NAME PARAM...) BLOCK)`: a named Block, inlined by `(call NAME ARG...)`;
//! - `(defop (FAMILY PARAM...) BLOCK (OP ARG...)...)`: one op per row, its PARAMs bound to the
//!   row's ARGs (a family without rows is the op FAMILY itself). A row `OP:FACT` is a variant: the
//!   op's handler specialized to a proved fact, which a cell swaps to once the fact holds and back
//!   when it is invalidated (the run stage).
//!
//! It expands to `h_<Op>` per op (and its `#[cold]` slow handlers, `block.rs`), `handler(op)`,
//! `specialized(op, fact)` (a variant's handler), `operands(op)` (the cell layout each op's operand leaves imply) and `PRIMS` (name, cost). Built as
//! token trees from the shared reader's `Tree`s; no Rust text is printed or parsed.

mod block;
pub mod native;

use std::collections::{BTreeSet, HashMap};

use proc_macro::{Literal, TokenStream};

use crate::emit::R;
use crate::reader::read_all;
use crate::tokens::{T, t};
use crate::tree::Tree;

/// How a primitive's use reads (prims.qc lists the kinds).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Val,
    Act,
    Opt,
    Test,
    Try,
    TryAct,
    Sync,
    Frame,
    End,
}

const KINDS: &[(&str, Kind)] = &[
    ("val", Kind::Val),
    ("act", Kind::Act),
    ("opt", Kind::Opt),
    // An opt over an Option already held: the same reading in Rust.
    ("refine", Kind::Opt),
    ("test", Kind::Test),
    ("try", Kind::Try),
    ("try-act", Kind::TryAct),
    ("sync", Kind::Sync),
    ("frame", Kind::Frame),
    ("end", Kind::End),
];

pub struct Prim {
    pub path: String,
    pub kind: Kind,
}

/// The program read: primitives by name, named Blocks, and each op's instantiated Block.
pub struct Program {
    pub prims: HashMap<String, Prim>,
    costs: Vec<(String, i64)>,
    blocks: HashMap<String, (Vec<String>, Tree)>,
    ops: Vec<(String, Tree)>,
}

pub fn sym(t: &Tree) -> R<&str> {
    match t {
        Tree::Sym(s) => Ok(s),
        other => Err(format!("qc_ops!: expected a symbol, got {other:?}")),
    }
}

pub fn list(t: &Tree) -> R<&[Tree]> {
    match t {
        Tree::List(items) if !items.is_empty() => Ok(items),
        other => Err(format!("qc_ops!: expected a form, got {other:?}")),
    }
}

/// `(NAME PARAM...)`.
fn signature(t: &Tree) -> R<(String, Vec<String>)> {
    let items = list(t)?;
    Ok((sym(&items[0])?.to_string(), items[1..].iter().map(|p| sym(p).map(str::to_string)).collect::<R<_>>()?))
}

/// `body` with each parameter symbol replaced by its argument.
fn bind(body: &Tree, params: &[String], args: &[Tree]) -> Tree {
    match body {
        Tree::Sym(s) => params.iter().position(|p| p == s).map_or_else(|| body.clone(), |n| args[n].clone()),
        Tree::List(items) => Tree::List(items.iter().map(|b| bind(b, params, args)).collect()),
        other => other.clone(),
    }
}

impl Program {
    /// The definitions first, then the ops over them (a Block may name one defined later).
    pub fn read(forms: &[Tree]) -> R<Program> {
        let mut p = Program { prims: HashMap::new(), costs: Vec::new(), blocks: HashMap::new(), ops: Vec::new() };
        let mut ops = Vec::new();
        for form in forms {
            let items = list(form)?;
            match sym(&items[0])? {
                "defprim" => p.defprim(items)?,
                "defblock" => {
                    let (name, params) = signature(&items[1])?;
                    p.blocks.insert(name, (params, items[2].clone()));
                }
                "defop" => ops.push(items),
                other => return Err(format!("qc_ops!: unknown form {other}")),
            }
        }
        ops.into_iter().try_for_each(|items| p.defop(items))?;
        Ok(p)
    }

    fn defprim(&mut self, items: &[Tree]) -> R<()> {
        let [_, name, kind, path, Tree::Int(cost)] = items else { return Err(format!("qc_ops!: bad defprim {items:?}")) };
        let kind = sym(kind)?;
        let kind = KINDS.iter().find(|(k, _)| *k == kind).ok_or(format!("qc_ops!: unknown kind {kind}"))?.1;
        self.costs.push((sym(name)?.to_string(), *cost));
        self.prims.insert(sym(name)?.to_string(), Prim { path: sym(path)?.to_string(), kind });
        Ok(())
    }

    fn defop(&mut self, items: &[Tree]) -> R<()> {
        let (family, params) = signature(&items[1])?;
        let rows = &items[3..];
        if rows.is_empty() {
            let body = self.inline(&items[2])?;
            self.ops.push((family.clone(), body));
        }
        for row in rows {
            let row = list(row)?;
            if row.len() != params.len() + 1 {
                return Err(format!("qc_ops!: {family}: row {row:?} does not bind {params:?}"));
            }
            let body = self.inline(&bind(&items[2], &params, &row[1..]))?;
            self.ops.push((sym(&row[0])?.to_string(), body));
        }
        Ok(())
    }

    /// Op `name`'s instantiated Block.
    pub fn op(&self, name: &str) -> Option<&Tree> {
        self.ops.iter().find(|(o, _)| o == name).map(|(_, b)| b)
    }

    /// `b` with every `(call NAME ARG...)` replaced by the named Block, bound.
    fn inline(&self, b: &Tree) -> R<Tree> {
        let Tree::List(items) = b else { return Ok(b.clone()) };
        let items: Vec<Tree> = items.iter().map(|i| self.inline(i)).collect::<R<_>>()?;
        if items.first() != Some(&Tree::Sym("call".into())) {
            return Ok(Tree::List(items));
        }
        let name = sym(&items[1])?;
        let (params, body) = self.blocks.get(name).ok_or(format!("qc_ops!: no block {name}"))?;
        self.inline(&bind(body, params, &items[2..]))
    }
}

/// The ops' definitions, read by both stages (the handlers and natively compiled QuenchCode).
pub const SOURCES: &[&str] = &["qc/ops/prims.qc", "qc/ops/data.qc", "qc/ops/math.qc", "qc/ops/cmp.qc", "qc/ops/table.qc", "qc/ops/call.qc", "qc/ops/loops.qc"];

/// The ops program, and `const NAME: &str`, its sources' text (which makes them inputs of the
/// expansion: it is rebuilt when one changes).
pub fn load(name: &str) -> R<(Program, T)> {
    let root = std::env::var("CARGO_MANIFEST_DIR").map_err(|_| "qc_ops!: CARGO_MANIFEST_DIR is not set")?;
    let (mut forms, mut texts) = (Vec::new(), Vec::new());
    for path in SOURCES {
        let full = std::path::Path::new(&root).join(path);
        let src = std::fs::read(&full).map_err(|e| format!("qc_ops!: {}: {e}", full.display()))?;
        forms.extend(read_all(&src)?);
        texts.push(t().id("include_str").p("!").paren(t().lit(Literal::string(&full.display().to_string()))));
    }
    let text = t().id("concat").p("!").paren(t().commas(texts));
    let source = t().id("const").id(name).p(":").p("&").id("str").p("=").add(text).p(";");
    Ok((Program::read(&forms)?, source))
}

pub fn expand() -> R<TokenStream> {
    let (program, source) = load("SOURCE")?;
    let mut out = t().id("pub").paren(t().id("crate")).add(source);
    for (op, body) in &program.ops {
        out = out.add(block::Printer::new(&program, op).op(body)?);
    }
    Ok(out.add(handler_fn(&program)).add(specialized_fn(&program)).add(operands_fn(&program)?).add(costs(&program)).into())
}

/// `pub const fn NAME(op: Op) -> RET { match op { Op::X => arm, ... } }`: exhaustive over `Op`.
fn op_match(name: &str, ret: &str, arms: impl Iterator<Item = (String, T)>) -> T {
    let arms = arms.fold(t(), |acc, (op, arm)| acc.path(&["Op", &op]).p("=>").add(arm).p(","));
    let body = t().id("match").id("op").brace(arms);
    t().id("pub").id("const").id("fn").id(name).paren(t().id("op").p(":").id("Op")).p("->").id(ret).brace(body)
}

/// The ops, without their variants.
fn generic(p: &Program) -> impl Iterator<Item = &(String, Tree)> {
    p.ops.iter().filter(|(name, _)| !name.contains(':'))
}

fn handler_fn(p: &Program) -> T {
    op_match("handler", "Handler", generic(p).map(|(op, _)| (op.clone(), t().id(&block::handler_name(op)))))
}

/// `specialized(op, fact)`: the handler of `op` specialized to `fact`, if the op has that variant.
fn specialized_fn(p: &Program) -> T {
    let mut arms = t();
    for (name, _) in p.ops.iter().filter(|(name, _)| name.contains(':')) {
        let (op, fact) = name.split_once(':').unwrap_or_default();
        let pat = t().paren(t().path(&["Op", op]).p(",").path(&["Fact", fact]));
        arms = arms.add(pat).p("=>").id("Some").paren(t().id(&block::handler_name(name))).p(",");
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
        block::leaves(body, &mut leaves);
        variant_leaves(p, op, body)?;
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
fn variant_leaves(p: &Program, op: &str, body: &Tree) -> R<()> {
    let kinds = |b: &Tree| {
        let mut l = Vec::new();
        block::leaves(b, &mut l);
        l.into_iter().filter(|(k, _)| matches!(k.as_str(), "k" | "j" | "s")).collect::<BTreeSet<_>>()
    };
    let own = kinds(body);
    for (name, v) in p.ops.iter().filter(|(name, _)| name.split(':').next() == Some(op) && name.contains(':')) {
        if kinds(v) != own {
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
