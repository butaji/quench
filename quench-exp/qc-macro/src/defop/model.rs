//! The Block model shared by every printer of `qc/ops/*.qc`: the Rust one (`qc_ops!`, this crate)
//! and the Cranelift one (`dev-clif`). Pure data and no output syntax: the program read from its
//! trees, Blocks inlined and bound, and the facts every printer derives from them.

use std::collections::HashMap;

use crate::tree::Tree;

type R<T> = Result<T, String>;

/// How a primitive's use reads (prims.qc lists the kinds).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Val,
    Act,
    Opt,
    Refine,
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
    ("refine", Kind::Refine),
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
    /// Rust arguments of a use (after the destination), the same at every use.
    pub arity: Option<usize>,
}

/// The program read: primitives by name, named Blocks, and each op's instantiated Block.
pub struct Program {
    pub prims: HashMap<String, Prim>,
    pub costs: Vec<(String, i64)>,
    blocks: HashMap<String, (Vec<String>, Tree)>,
    pub ops: Vec<(String, Tree)>,
}

pub fn sym(t: &Tree) -> R<&str> {
    match t {
        Tree::Sym(s) => Ok(s),
        other => Err(format!("blocks: expected a symbol, got {other:?}")),
    }
}

pub fn list(t: &Tree) -> R<&[Tree]> {
    match t {
        Tree::List(items) if !items.is_empty() => Ok(items),
        other => Err(format!("blocks: expected a form, got {other:?}")),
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
    /// Op `name`'s instantiated Block.
    pub fn op(&self, name: &str) -> Option<&Tree> {
        self.ops.iter().find(|(o, _)| o == name).map(|(_, b)| b)
    }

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
                other => return Err(format!("blocks: unknown form {other}")),
            }
        }
        ops.into_iter().try_for_each(|items| p.defop(items))?;
        p.measure_arities()?;
        Ok(p)
    }

    fn defprim(&mut self, items: &[Tree]) -> R<()> {
        let [_, name, kind, path, Tree::Int(cost)] = items else { return Err(format!("blocks: bad defprim {items:?}")) };
        let kind = sym(kind)?;
        let kind = KINDS.iter().find(|(k, _)| *k == kind).ok_or(format!("blocks: unknown kind {kind}"))?.1;
        self.costs.push((sym(name)?.to_string(), *cost));
        self.prims.insert(sym(name)?.to_string(), Prim { path: sym(path)?.to_string(), kind, arity: None });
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
                return Err(format!("blocks: {family}: row {row:?} does not bind {params:?}"));
            }
            let body = self.inline(&bind(&items[2], &params, &row[1..]))?;
            self.ops.push((sym(&row[0])?.to_string(), body));
        }
        Ok(())
    }

    /// `b` with every `(call NAME ARG...)` replaced by the named Block, bound.
    fn inline(&self, b: &Tree) -> R<Tree> {
        let Tree::List(items) = b else { return Ok(b.clone()) };
        let items: Vec<Tree> = items.iter().map(|i| self.inline(i)).collect::<R<_>>()?;
        if items.first() != Some(&Tree::Sym("call".into())) {
            return Ok(Tree::List(items));
        }
        let name = sym(&items[1])?;
        let (params, body) = self.blocks.get(name).ok_or(format!("blocks: no block {name}"))?;
        self.inline(&bind(body, params, &items[2..]))
    }
}


/// The operand leaves `(KIND FIELD ...)` of `b` (kind k, j, s, r ...), in order.
pub fn leaves(b: &Tree, out: &mut Vec<(String, String)>) {
    let Tree::List(items) = b else { return };
    if let [Tree::Sym(kind), Tree::Sym(field), ..] = items.as_slice()
        && kind.len() == 1
    {
        out.push((kind.clone(), field.clone()));
    }
    items.iter().for_each(|i| leaves(i, out));
}

/// The Rust paths (`Arith::Add`) the Block names as operands.
pub fn paths(b: &Tree, out: &mut Vec<String>) {
    match b {
        Tree::Sym(s) if s.contains("::") => out.push(s.clone()),
        Tree::List(items) => items.iter().for_each(|i| paths(i, out)),
        _ => {}
    }
}

impl Program {
    /// Records each primitive's number of Rust arguments from its uses; a use that disagrees is an error.
    fn measure_arities(&mut self) -> R<()> {
        let mut seen = Vec::new();
        for (_, body) in &self.ops {
            self.uses(body, &mut seen)?;
        }
        for (name, n) in seen {
            let prim = self.prims.get_mut(&name).ok_or(format!("blocks: no prim {name}"))?;
            match prim.arity {
                Some(m) if m != n => return Err(format!("blocks: prim {name} used with {m} and {n} arguments")),
                _ => prim.arity = Some(n),
            }
        }
        Ok(())
    }

    /// Every `(prim NAME ARG...)` of a statement Block, with its Rust argument count: a guard or a
    /// value that is bound, or a try, names its destination first.
    fn uses(&self, b: &Tree, out: &mut Vec<(String, usize)>) -> R<()> {
        let items = list(b)?;
        match sym(&items[0])? {
            "seq" | "rt" => items[1..].iter().try_for_each(|i| self.uses(i, out)),
            "if" | "or" => {
                self.use_prim(list(&items[1])?, true, out)?;
                items[2..].iter().try_for_each(|i| self.uses(i, out))
            }
            "prim" => self.use_prim(items, true, out),
            other => Err(format!("blocks: unknown Block form {other}")),
        }
    }

    /// A `(prim NAME ARG...)` form: `stmt` when it is a statement (the kinds that produce a value
    /// name their destination first there; a nested one is an expression).
    fn use_prim(&self, items: &[Tree], stmt: bool, out: &mut Vec<(String, usize)>) -> R<()> {
        let name = sym(&items[1])?;
        let prim = self.prims.get(name).ok_or(format!("blocks: no prim {name}"))?;
        let args = &items[2..];
        let dst = stmt && matches!(prim.kind, Kind::Val | Kind::Opt | Kind::Refine | Kind::Try | Kind::Frame);
        if prim.kind != Kind::End {
            out.push((name.to_string(), args.len() - usize::from(dst)));
        }
        for a in args {
            if let Tree::List(inner) = a
                && inner.first() == Some(&Tree::Sym("prim".into()))
            {
                self.use_prim(inner, false, out)?;
            }
        }
        Ok(())
    }
}

/// The symbol a prim's shim is exported as: `ql_shim_` and the prim's name with each character
/// that is not valid in an identifier spelled out.
pub fn shim_symbol(prim: &str) -> String {
    let spelled: String = prim
        .chars()
        .map(|c| match c {
            '-' => "_".to_string(),
            '?' => "_p".to_string(),
            c => c.to_string(),
        })
        .collect();
    format!("ql_shim_{spelled}")
}
