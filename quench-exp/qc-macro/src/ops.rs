//! Operators, tests and calls as Rust: arithmetic and comparisons through the core's number
//! semantics (integer fast paths inline), tests as Rust booleans, calls to fixed functions as
//! direct Rust calls (a self call in tail position as a jump), primitives as direct calls into the
//! core, and every other call through the program's closure dispatch or the VM.

use std::collections::HashMap;

use crate::defop::native::{Inline, Out};
use crate::emit::{Emit, R, fn_name};
use crate::op::NAMES;
use crate::tokens::{T, block, call, ident, rt, t, tried, value};
use crate::tree::Tree;

const BINARY: &[(&str, &str)] = &[
    ("+", "Add"),
    ("-", "Sub"),
    ("*", "Mul"),
    ("/", "Div"),
    ("//", "IDiv"),
    ("%", "Mod"),
    ("^", "Pow"),
    ("&", "BAnd"),
    ("|", "BOr"),
    ("~", "BXor"),
    ("<<", "Shl"),
    (">>", "Shr"),
];
const UNARY: &[(&str, &str)] = &[("-", "Unm"), ("~", "BNot"), ("not", "Not"), ("len", "Len")];
/// Comparisons: the jump op deciding them and whether it reads its operands swapped.
const COMPARE: &[(&str, &str, bool)] = &[("<", "Jlt", false), ("<=", "Jle", false), (">", "Jlt", true), (">=", "Jle", true), ("=", "Jeq", false)];
/// The primitive whose op-name argument is resolved to its opcode at compile time.
const EMIT: &str = "emit";

fn lookup<'a>(table: &[(&'a str, &'a str)], s: &str) -> Option<&'a str> {
    table.iter().find(|(n, _)| *n == s).map(|&(_, v)| v)
}

/// The string `t` spells as a constant: `"s"`, `'s` or `'"s"`.
fn string_literal(t: &Tree) -> Option<&[u8]> {
    match t {
        Tree::Str(s) => Some(s),
        Tree::List(q) => match q.as_slice() {
            [Tree::Sym(quote), Tree::Sym(s)] if quote == "quote" => Some(s.as_bytes()),
            [Tree::Sym(quote), Tree::Str(s)] if quote == "quote" => Some(s),
            _ => None,
        },
        _ => None,
    }
}

/// `&[items...]`.
pub fn slice(items: Vec<T>) -> T {
    t().p("&").bracket(t().commas(items))
}

impl Emit<'_> {
    /// Operands bound to locals, then `f` of their names.
    fn with_operands(&mut self, operands: &[Tree], f: impl FnOnce(Vec<T>) -> T) -> R<T> {
        let exprs = operands.iter().map(|o| self.expr(o, false)).collect::<R<Vec<_>>>()?;
        let (stmts, names) = self.anf(exprs);
        Ok(block(stmts, f(names)))
    }

    /// A constant field key and a fresh inline-cache site for its access.
    pub fn field(&mut self, key: &[u8]) -> (T, T) {
        let site = call(&["rt", "site"], [t().id("k").p(".").id("sites"), t().usize(self.sites)]);
        self.sites += 1;
        (self.string(key), site)
    }

    /// Op `op`'s Block inline (`defop::native`), its operand fields bound to `fields`.
    pub fn inline(&mut self, op: &str, fields: Vec<(&'static str, T)>) -> R<T> {
        let env: HashMap<&str, T> = fields.into_iter().collect();
        let (code, out) = Inline::new(self.ops, op, &env).print()?;
        Ok(if out == Out::Unit { block(code, value("NIL")) } else { code })
    }

    /// The operands bound to locals, then op `op`'s Block over them as `fields` (one name each).
    fn op_over(&mut self, op: &str, operands: &[Tree], fields: &[&'static str], extra: Vec<(&'static str, T)>) -> R<T> {
        let exprs = operands.iter().map(|o| self.expr(o, false)).collect::<R<Vec<_>>>()?;
        let (stmts, names) = self.anf(exprs);
        let bound = fields.iter().copied().zip(names).chain(extra).collect();
        Ok(block(stmts, self.inline(op, bound)?))
    }

    pub fn operator(&mut self, h: &str, args: &[Tree]) -> R<Option<T>> {
        let code = match (h, args) {
            (_, [_]) if lookup(UNARY, h).is_some() => self.op_over(lookup(UNARY, h).unwrap_or_default(), args, &["b"], Vec::new())?,
            (_, [_, _]) if lookup(BINARY, h).is_some() => self.op_over(lookup(BINARY, h).unwrap_or_default(), args, &["b", "c"], Vec::new())?,
            (_, [l, r]) if COMPARE.iter().any(|c| c.0 == h) => call(&["Value", "bool"], [self.compare(h, l, r)?]),
            ("get", [o, Tree::Str(key)]) => {
                let (key, site) = self.field(key);
                self.op_over("GetField", std::slice::from_ref(o), &["b"], vec![("c", key), ("d", site)])?
            }
            ("put!", [o, Tree::Str(key), v]) => {
                let (key, site) = self.field(key);
                self.op_over("SetField", &[o.clone(), v.clone()], &["a", "c"], vec![("b", key), ("d", site)])?
            }
            ("get", [_, _]) => self.op_over("GetIndex", args, &["b", "c"], Vec::new())?,
            ("put!", [_, _, _]) => self.op_over("SetIndex", args, &["a", "b", "c"], Vec::new())?,
            ("..", [_, _, ..]) => self.with_operands(args, |n| tried(rt("concat", [slice(n)])))?,
            ("table", []) => rt("table", []),
            ("list", _) => self.with_operands(args, |n| rt("list", [slice(n)]))?,
            _ => return Ok(None),
        };
        Ok(Some(code))
    }

    /// `l op r` as a Rust `bool`: the jump op's Block, its condition the value.
    fn compare(&mut self, h: &str, l: &Tree, r: &Tree) -> R<T> {
        let &(_, op, swap) = COMPARE.iter().find(|c| c.0 == h).ok_or("qc native: not a comparison")?;
        let fields: &[&str] = if swap { &["b", "a"] } else { &["a", "b"] };
        self.op_over(op, &[l.clone(), r.clone()], fields, Vec::new())
    }

    /// `e` as a Rust boolean: comparisons and `not`/`and`/`or` directly, anything else by truthiness.
    pub fn test(&mut self, e: &Tree) -> R<T> {
        if let Tree::List(items) = e
            && let Some((Tree::Sym(h), args)) = items.split_first()
            && !self.bound(h)
        {
            match (h.as_str(), args) {
                ("not", [x]) => return Ok(t().p("!").paren(self.test(x)?)),
                ("and" | "or", _) => return self.test_logic(h == "and", args),
                (_, [l, r]) if COMPARE.iter().any(|c| c.0 == h) => return self.compare(h, l, r),
                _ => {}
            }
        }
        Ok(t().paren(self.expr(e, false)?).p(".").id("truthy").paren(t()))
    }

    fn test_logic(&mut self, all: bool, args: &[Tree]) -> R<T> {
        if args.is_empty() {
            return Ok(t().id(if all { "true" } else { "false" }));
        }
        let mut out = t();
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                out = out.p(if all { "&&" } else { "||" });
            }
            out = out.paren(self.test(a)?);
        }
        Ok(t().paren(out))
    }

    pub fn call(&mut self, head: &Tree, args: &[Tree], tail: bool, all: bool) -> R<T> {
        if let Tree::Sym(h) = head
            && !self.bound(h)
        {
            if let Some(&(l, arity)) = self.facts.functions.get(h) {
                let code = self.direct(h, l, arity, args, tail)?;
                return Ok(self.single(all, code));
            }
            if let Some(f) = self.prims.get(h).cloned() {
                return self.primitive(h, &f, args);
            }
        }
        let callee = self.expr(head, false)?;
        let mut exprs = vec![callee];
        for a in args {
            exprs.push(self.expr(a, false)?);
        }
        let (stmts, mut names) = self.anf(exprs);
        let f = names.remove(0);
        let code = self.dynamic_call(f, slice(names), all);
        Ok(block(stmts, code))
    }

    /// A call of fixed top-level function `l`: a Rust call, or a jump when it calls itself in
    /// tail position.
    fn direct(&mut self, h: &str, l: usize, arity: usize, args: &[Tree], tail: bool) -> R<T> {
        let exprs = args.iter().map(|a| self.expr(a, false)).collect::<R<Vec<_>>>()?;
        let (stmts, names) = self.anf(exprs);
        let self_params = self.cur().self_fn.as_ref().filter(|(n, p)| tail && n == h && p.len() == args.len()).map(|(_, p)| p.clone());
        if let Some(params) = self_params {
            self.cur().looped = true;
            let rebinds = params.iter().zip(&names).fold(t(), |acc, (&b, n)| acc.add(self.rebind(b, n.clone())));
            return Ok(t().brace(stmts.add(rebinds).id("continue").label("top").p(";")));
        }
        let mut passed: Vec<T> = names.into_iter().take(arity).collect();
        passed.resize(arity, value("NIL"));
        let fixed = [ident("vm"), ident("k"), value("NIL")].into_iter().chain(passed);
        Ok(block(stmts, tried(call(&[&fn_name(l)], fixed))))
    }

    pub fn primitive(&mut self, h: &str, f: &str, args: &[Tree]) -> R<T> {
        let mut exprs = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let op = string_literal(a).filter(|_| h == EMIT && i == 1).and_then(|n| NAMES.iter().position(|x| x.as_bytes() == n));
            exprs.push(match op {
                Some(code) => call(&["Value", "int"], [t().int(code as i64)]),
                None => self.expr(a, false)?,
            });
        }
        let (stmts, names) = self.anf(exprs);
        Ok(block(stmts, tried(call(&["crate", "qc", "primitives", f], [ident("vm"), slice(names)]))))
    }

    /// `(send obj "name" args...)`: `obj.name(obj, args...)`.
    pub fn send(&mut self, obj: &Tree, name: &Tree, args: &[Tree], all: bool) -> R<T> {
        let o = self.expr(obj, false)?;
        let (s1, n1) = self.anf(vec![o]);
        // The method lookup: `SelfOp`'s, the cached field read of a constant name.
        let method = match string_literal(name) {
            Some(s) => {
                let (key, site) = self.field(s);
                self.inline("GetField", vec![("b", n1[0].clone()), ("c", key), ("d", site)])?
            }
            None => {
                let k = self.expr(name, false)?;
                let (sk, nk) = self.anf(vec![k]);
                block(sk, self.inline("GetIndex", vec![("b", n1[0].clone()), ("c", nk[0].clone())])?)
            }
        };
        let mut exprs = vec![method, n1[0].clone()];
        for a in args {
            exprs.push(self.expr(a, false)?);
        }
        let (s2, mut names) = self.anf(exprs);
        let f = names.remove(0);
        let code = self.dynamic_call(f, slice(names), all);
        Ok(block(s1.add(s2), code))
    }

    /// A call of the value `f` with the argument slice `args`: the program's own closures
    /// dispatch directly, others go to the VM (for all their values when `all`).
    pub fn dynamic_call(&self, f: T, args: T, all: bool) -> T {
        let meta = t().id("k").p(".").id("meta");
        let id = rt("closure_id", [meta, f.clone()]);
        let mine = tried(call(&["dispatch"], [ident("vm"), ident("k"), ident("id"), f.clone(), args.clone()]));
        let other = match all && self.facts.multi {
            true => tried(rt("call_out_all", [res(), f, args])),
            false => tried(rt("call_out", [f, args])),
        };
        let arms = t().id("Some").paren(ident("id")).p("=>").add(mine).p(",").id("None").p("=>").add(other).p(",");
        self.single(all, t().id("match").add(id).brace(arms))
    }

    /// A call whose single value is taken: later readers of `k.res` see one value. Programs
    /// without multiple values keep no protocol.
    pub fn single(&self, all: bool, call_code: T) -> T {
        if all || !self.facts.multi {
            return call_code;
        }
        block(crate::tokens::let_("r_", call_code).add(call(&["rt", "one"], [res()])).p(";"), ident("r_"))
    }
}

/// `&k.res`: the program's multiple values.
pub fn res() -> T {
    t().p("&").id("k").p(".").id("res")
}
