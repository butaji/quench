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
//! token trees from the shared reader's Blocks; no Rust text is printed or parsed.

mod block;
mod leaf;
pub mod native;

use std::collections::{BTreeSet, HashMap};

use proc_macro::{Literal, TokenStream};

use crate::block::{Atom, Blocks, Ref};
use crate::emit::R;
use crate::reader::read_all;
use crate::tokens::{T, t};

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

/// The program read: primitives by name, named Blocks, and each op's instantiated Block, all in
/// the program's store.
pub struct Program {
    pub b: Blocks,
    pub prims: HashMap<String, Prim>,
    costs: Vec<(String, i64)>,
    blocks: HashMap<String, (Vec<String>, Ref)>,
    ops: Vec<(String, Ref)>,
}

impl Program {
    pub fn text(&self, r: Ref) -> String {
        let mut out = String::new();
        self.b.write(r, 0, &mut out);
        out
    }

    pub fn sym(&self, r: Ref) -> R<&str> {
        self.b.sym(r).ok_or_else(|| format!("qc_ops!: expected a symbol, got {}", self.text(r)))
    }

    pub fn list(&self, r: Ref) -> R<&[Ref]> {
        self.b.list(r).filter(|items| !items.is_empty()).ok_or_else(|| format!("qc_ops!: expected a form, got {}", self.text(r)))
    }

    pub fn int(&self, r: Ref) -> R<i64> {
        match self.b.atom(r) {
            Atom::Int(n) => Ok(n),
            _ => Err(format!("qc_ops!: expected an integer, got {}", self.text(r))),
        }
    }

    /// `(NAME PARAM...)`.
    fn signature(&self, r: Ref) -> R<(String, Vec<String>)> {
        let items = self.list(r)?;
        Ok((self.sym(items[0])?.to_string(), items[1..].iter().map(|&p| self.sym(p).map(str::to_string)).collect::<R<_>>()?))
    }

    /// The node of `items` each mapped by `f`, built in the store.
    fn map(&mut self, items: Vec<Ref>, mut f: impl FnMut(&mut Self, Ref) -> R<Ref>) -> R<Ref> {
        let base = self.b.base();
        for i in items {
            let r = f(self, i)?;
            self.b.push(r);
        }
        Ok(self.b.close(base))
    }

    /// `body` with each parameter symbol replaced by its argument.
    fn bind(&mut self, body: Ref, params: &[String], args: &[Ref]) -> Ref {
        if let Some(s) = self.b.sym(body) {
            return params.iter().position(|p| p == s).map_or(body, |n| args[n]);
        }
        match self.b.list(body) {
            Some(items) => self.map(items.to_vec(), |p, i| Ok(p.bind(i, params, args))).unwrap_or(body),
            None => body,
        }
    }

    /// The definitions first, then the ops over them (a Block may name one defined later).
    pub fn read(b: Blocks, forms: &[Ref]) -> R<Program> {
        let mut p = Program { b, prims: HashMap::new(), costs: Vec::new(), blocks: HashMap::new(), ops: Vec::new() };
        let mut ops = Vec::new();
        for &form in forms {
            let items = p.list(form)?.to_vec();
            match p.sym(items[0])? {
                "defprim" => p.defprim(&items)?,
                "defblock" => {
                    let (name, params) = p.signature(items[1])?;
                    p.blocks.insert(name, (params, items[2]));
                }
                "defop" => ops.push(items),
                other => return Err(format!("qc_ops!: unknown form {other}")),
            }
        }
        ops.into_iter().try_for_each(|items| p.defop(&items))?;
        Ok(p)
    }

    fn defprim(&mut self, items: &[Ref]) -> R<()> {
        let &[_, name, kind, path, cost] = items else { return Err(format!("qc_ops!: bad defprim {}", self.text(items[0]))) };
        let (cost, kind) = (self.int(cost)?, self.sym(kind)?);
        let kind = KINDS.iter().find(|(k, _)| *k == kind).ok_or(format!("qc_ops!: unknown kind {kind}"))?.1;
        let name = self.sym(name)?.to_string();
        self.costs.push((name.clone(), cost));
        self.prims.insert(name, Prim { path: self.sym(path)?.to_string(), kind });
        Ok(())
    }

    fn defop(&mut self, items: &[Ref]) -> R<()> {
        let (family, params) = self.signature(items[1])?;
        let rows = &items[3..];
        if rows.is_empty() {
            let body = self.inline(items[2])?;
            self.ops.push((family.clone(), body));
        }
        for &row in rows {
            let row = self.list(row)?.to_vec();
            if row.len() != params.len() + 1 {
                return Err(format!("qc_ops!: {family}: a row does not bind {params:?}"));
            }
            let bound = self.bind(items[2], &params, &row[1..]);
            let body = self.inline(bound)?;
            self.ops.push((self.sym(row[0])?.to_string(), body));
        }
        Ok(())
    }

    /// Op `name`'s instantiated Block.
    pub fn op(&self, name: &str) -> Option<Ref> {
        self.ops.iter().find(|(o, _)| o == name).map(|&(_, b)| b)
    }

    /// `b` with every `(call NAME ARG...)` replaced by the named Block, bound.
    fn inline(&mut self, b: Ref) -> R<Ref> {
        let Some(items) = self.b.list(b) else { return Ok(b) };
        let node = self.map(items.to_vec(), Self::inline)?;
        let items = self.b.items(node.payload()).to_vec();
        if items.first().and_then(|&h| self.b.sym(h)) != Some("call") {
            return Ok(node);
        }
        let name = self.sym(items[1])?;
        let (params, body) = self.blocks.get(name).cloned().ok_or(format!("qc_ops!: no block {name}"))?;
        let bound = self.bind(body, &params, &items[2..]);
        self.inline(bound)
    }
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

pub fn expand() -> R<TokenStream> {
    let (program, source) = load("SOURCE")?;
    let mut out = t().id("pub").paren(t().id("crate")).add(source);
    for (op, body) in &program.ops {
        out = out.add(block::Printer::new(&program, op).op(*body)?);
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
        let pat = t().paren(t().path(&["Op", op]).p(",").path(&["Fact", fact]));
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
        leaf::leaves(p, *body, &mut leaves);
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
        let mut l = Vec::new();
        leaf::leaves(p, b, &mut l);
        l.into_iter().filter(|(k, _)| matches!(k.as_str(), "k" | "j" | "s")).collect::<BTreeSet<_>>()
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
