//! The op Block model, shared by Cranelift and the native printer (qc-macro, which includes it by
//! path). It holds the program, instantiated Blocks and primitive signatures.

use std::collections::HashMap;

use crate::block::{Atom, Blocks, Ref};

type R<T> = Result<T, String>;

/// How a primitive's use reads (prims.qc lists the kinds).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Val,
    Act,
    Opt,
    /// An opt over an Option a temporary already holds.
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
    /// The Rust signature a row declares: its parameter and result types (`qc/rust-prims.qc`).
    pub sig: Option<Sig>,
    /// The machine body `(fn (PARAM...) EXPR)`: its parameters and expression.
    pub body: Option<(Vec<String>, Ref)>,
}

/// A primitive's Rust signature as its row names it: the parameter types, then the result.
pub struct Sig {
    pub params: Vec<String>,
    pub ret: String,
}

/// The program read: primitives by name, named Blocks, and each op's instantiated Block, all in
/// the program's store.
pub struct Program {
    pub b: Blocks,
    pub prims: HashMap<String, Prim>,
    pub costs: Vec<(String, i64)>,
    blocks: HashMap<String, (Vec<String>, Ref)>,
    /// The `defword`s: their parameters and expression, unfolded at each use (`qc/rust-prims.qc`).
    pub words: HashMap<String, (Vec<String>, Ref)>,
    pub ops: Vec<(String, Ref)>,
    /// The bodies of the prims that have one and the `defword`s they use: the definitions
    /// `qc/unfold-prims.qc` unfolds into the op Blocks.
    pub bodies: Vec<Ref>,
}

impl Program {
    pub fn text(&self, r: Ref) -> String {
        let mut out = String::new();
        self.b.write(r, 0, &mut out);
        out
    }

    pub fn sym(&self, r: Ref) -> R<&str> {
        self.b.sym(r).ok_or_else(|| format!("blocks: expected a symbol, got {}", self.text(r)))
    }

    pub fn list(&self, r: Ref) -> R<&[Ref]> {
        self.b.list(r).filter(|items| !items.is_empty()).ok_or_else(|| format!("blocks: expected a form, got {}", self.text(r)))
    }

    pub fn int(&self, r: Ref) -> R<i64> {
        match self.b.atom(r) {
            Atom::Int(n) => Ok(n),
            _ => Err(format!("blocks: expected an integer, got {}", self.text(r))),
        }
    }

    /// The head symbol of the form `r`, if it is one.
    pub fn head(&self, r: Ref) -> Option<&str> {
        self.b.form(r).map(|(h, _)| h)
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
        let mut p = Program { b, prims: HashMap::new(), costs: Vec::new(), blocks: HashMap::new(), words: HashMap::new(), ops: Vec::new(), bodies: Vec::new() };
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
                "defword" => {
                    let (name, params) = p.signature(items[1])?;
                    p.words.insert(name, (params, items[2]));
                    p.bodies.push(items[2]);
                }
                "deflaw" => p.bodies.push(items[2]),
                other => return Err(format!("blocks: unknown form {other}")),
            }
        }
        ops.into_iter().try_for_each(|items| p.defop(&items))?;
        p.measure_arities()?;
        Ok(p)
    }

    /// `(defprim NAME KIND RUST-FUNCTION COST [BODY])`, where RUST-FUNCTION is a path, or
    /// `(PATH PARAM-TYPE... RET-TYPE)` for a prim whose Rust function the printer takes its
    /// signature from (`qc/rust-prims.qc`).
    fn defprim(&mut self, items: &[Ref]) -> R<()> {
        let &[_, name, kind, path, cost, ref body @ ..] = items else { return Err(format!("blocks: bad defprim {}", self.text(items[0]))) };
        let (cost, kind) = (self.int(cost)?, self.sym(kind)?);
        let kind = KINDS.iter().find(|(k, _)| *k == kind).ok_or_else(|| format!("blocks: unknown kind {kind}"))?.1;
        let name = self.sym(name)?.to_string();
        let (path, sig) = match self.b.list(path) {
            Some(sig) => {
                let (&path, types) = sig.split_first().ok_or_else(|| format!("blocks: {name}: an empty signature"))?;
                let (&ret, params) = types.split_last().ok_or_else(|| format!("blocks: {name}: a signature without a result"))?;
                let params = params.iter().map(|&t| self.sym(t).map(str::to_string)).collect::<R<_>>()?;
                (self.sym(path)?.to_string(), Some(Sig { params, ret: self.sym(ret)?.to_string() }))
            }
            None => (self.sym(path)?.to_string(), None),
        };
        let body = match body {
            [] => None,
            &[f] => {
                let items = self.list(f)?.to_vec();
                let (params, expr) = match items[..] {
                    [fun, params, expr] if self.sym(fun)? == "fn" => (self.list(params).unwrap_or_default().to_vec(), expr),
                    _ => return Err(format!("blocks: {name}: a body is (fn (PARAM...) EXPR)")),
                };
                let params = params.iter().map(|&p| self.sym(p).map(str::to_string)).collect::<R<Vec<_>>>()?;
                self.bodies.push(f);
                Some((params, expr))
            }
            _ => return Err(format!("blocks: {name}: more than one body")),
        };
        // Validate even unused definitions. A call site cannot establish the
        // contract between the Rust signature and the unfolded machine body.
        let prim = Prim { path, kind, arity: None, sig, body };
        if let (Some(sig), Some((params, _))) = (&prim.sig, &prim.body) {
            if sig.params.len() != params.len() {
                return Err(format!("blocks: prim {name} declares {} arguments but its body binds {}", sig.params.len(), params.len()));
            }
        }
        self.costs.push((name.clone(), cost));
        self.prims.insert(name, prim);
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
                return Err(format!("blocks: {family}: a row does not bind {params:?}"));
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
        let (params, body) = self.blocks.get(name).cloned().ok_or_else(|| format!("blocks: no block {name}"))?;
        let bound = self.bind(body, &params, &items[2..]);
        self.inline(bound)
    }

    /// Records each primitive's number of Rust arguments from its uses; a use that disagrees is an error.
    fn measure_arities(&mut self) -> R<()> {
        let mut seen = Vec::new();
        for &(_, body) in &self.ops {
            self.uses(body, &mut seen)?;
        }
        for &body in &self.bodies {
            self.body_uses(body, &mut seen)?;
        }
        for (name, n) in seen {
            let prim = self.prims.get_mut(&name).ok_or_else(|| format!("blocks: no prim {name}"))?;
            // Inlined calls bind operands directly. For out-of-line calls
            // rust-ops.qc checks the ABI including implicit VM arguments.
            if let Some((params, _)) = &prim.body {
                let expected = params.len();
                if n != expected {
                    return Err(format!("blocks: prim {name} expects {expected} arguments but received {n}"));
                }
            }
            match prim.arity {
                Some(m) if m != n => return Err(format!("blocks: prim {name} used with {m} and {n} arguments")),
                _ => prim.arity = Some(n),
            }
        }
        Ok(())
    }

    /// Every `(prim NAME ARG...)` of a statement Block, with its Rust argument count: a guard or a
    /// value that is bound, or a try, names its destination first.
    fn uses(&self, b: Ref, out: &mut Vec<(String, usize)>) -> R<()> {
        let items = self.list(b)?;
        match self.sym(items[0])? {
            "seq" | "rt" => items[1..].iter().try_for_each(|&i| self.uses(i, out)),
            "if" | "or" => {
                self.use_prim(self.list(items[1])?, true, out)?;
                items[2..].iter().try_for_each(|&i| self.uses(i, out))
            }
            "prim" => self.use_prim(items, true, out),
            other => Err(format!("blocks: unknown Block form {other}")),
        }
    }

    /// The prims a prim body or defword calls out of line, as expressions.
    fn body_uses(&self, b: Ref, out: &mut Vec<(String, usize)>) -> R<()> {
        let Some(items) = self.b.list(b) else { return Ok(()) };
        if self.head(b) == Some("prim") {
            return self.use_prim(items, false, out);
        }
        items.iter().try_for_each(|&i| self.body_uses(i, out))
    }

    /// A `(prim NAME ARG...)` form: `stmt` when it is a statement (the kinds that produce a value
    /// name their destination first there; a nested one is an expression).
    fn use_prim(&self, items: &[Ref], stmt: bool, out: &mut Vec<(String, usize)>) -> R<()> {
        let name = self.sym(items[1])?;
        let prim = self.prims.get(name).ok_or_else(|| format!("blocks: no prim {name}"))?;
        let args = &items[2..];
        let dst = stmt && matches!(prim.kind, Kind::Val | Kind::Opt | Kind::Refine | Kind::Try | Kind::Frame);
        if prim.kind != Kind::End {
            let n = args.len().checked_sub(usize::from(dst)).ok_or_else(|| format!("blocks: prim {name} needs a destination"))?;
            out.push((name.to_string(), n));
        }
        for &a in args {
            if self.head(a) == Some("prim") {
                self.use_prim(self.list(a)?, false, out)?;
            }
        }
        Ok(())
    }
}

