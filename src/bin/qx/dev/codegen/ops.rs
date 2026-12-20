//! Operators, tests and calls as Rust: arithmetic and comparisons through the core's number
//! semantics (integer fast paths inline), tests as Rust booleans, calls to fixed functions as
//! direct Rust calls (a self call in tail position as a jump), primitives as direct calls into the
//! core, and every other call through the program's closure dispatch or the VM.

use std::collections::HashMap;

use ql::block::{Atom, Head, Ref};
use crate::dev::codegen::defop::native::{Inline, Out};
use crate::dev::codegen::emit::{Emit, R, fn_name};
use ql::op::{BINARY, NAMES, Op, UNARY, comparison, lookup};
use crate::dev::codegen::tokens::{T, block, call, ident, rt, t, tried, value};

/// The primitive whose op-name argument is resolved to its opcode at compile time.
const EMIT: &str = "emit";
/// The primitive that spells an opcode by name (`primitives.rs`).
const OP_CODE: &str = "op-code";

/// The kind names `kind` returns, with the `Name` each is (vm/mod.rs).
const KIND_NAMES: &[(&str, &str)] = &[
    ("int", "KindInt"),
    ("float", "KindFloat"),
    ("string", "KindString"),
    ("table", "KindTable"),
    ("function", "KindFunction"),
    ("nil", "KindNil"),
    ("boolean", "KindBoolean"),
    ("other", "KindOther"),
];

/// A primitive's function path: a bare name lives in `crate::qc::primitives`, any other is
/// relative to the crate.
pub fn prim_path(f: &str) -> Vec<&str> {
    if f.contains("::") { std::iter::once("crate").chain(f.split("::")).collect() } else { vec!["crate", "qc", "primitives", f] }
}

/// `&[items...]`.
pub fn slice(items: Vec<T>) -> T {
    t().p("&").bracket(t().commas(items))
}

impl<'f> Emit<'f> {
    /// The string `r` spells as a constant: `"s"`, `'s` or `'"s"`.
    fn string_literal(&self, r: Ref) -> Option<&'f [u8]> {
        let src = self.src;
        match src.atom(src.quoted(r)?) {
            Atom::Str(s) | Atom::Sym(s) => Some(s),
            _ => None,
        }
    }

    /// Operands bound to locals, then `f` of their names.
    fn with_operands(&mut self, operands: &[Ref], f: impl FnOnce(Vec<T>) -> T) -> R<T> {
        let exprs = operands.iter().map(|&o| self.expr(o, false)).collect::<R<Vec<_>>>()?;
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
    fn op_over(&mut self, op: Op, operands: &[Ref], fields: &[&'static str], extra: Vec<(&'static str, T)>) -> R<T> {
        let exprs = operands.iter().map(|&o| self.expr(o, false)).collect::<R<Vec<_>>>()?;
        let (stmts, names) = self.anf(exprs);
        let bound = fields.iter().copied().zip(names).chain(extra).collect();
        Ok(block(stmts, self.inline(op.name(), bound)?))
    }

    pub fn operator(&mut self, h: &str, args: &[Ref]) -> R<Option<T>> {
        let head = Head::named(h);
        let unary = match args {
            [_] => head.and_then(|h| lookup(UNARY, h)),
            _ => None,
        };
        let binary = match args {
            [_, _] => head.and_then(|h| lookup(BINARY, h)),
            _ => None,
        };
        if let Some(op) = unary.or(binary) {
            let fields: &[&str] = if unary.is_some() { &["b"] } else { &["b", "c"] };
            return Ok(Some(self.op_over(op, args, fields, Vec::new())?));
        }
        let code = match (h, args) {
            (_, &[l, r]) if head.and_then(comparison).is_some() => call(&["Value", "bool"], [self.compare(h, l, r)?]),
            ("get", &[o, k]) if self.string_literal(k).is_some() => {
                let (key, site) = self.field(self.string_literal(k).unwrap_or_default());
                self.op_over(Op::GetField, &[o], &["b"], vec![("c", key), ("d", site)])?
            }
            ("put!", &[o, k, v]) if self.string_literal(k).is_some() => {
                let (key, site) = self.field(self.string_literal(k).unwrap_or_default());
                self.op_over(Op::SetField, &[o, v], &["a", "c"], vec![("b", key), ("d", site)])?
            }
            ("get", [_, _]) => self.op_over(Op::GetIndex, args, &["b", "c"], Vec::new())?,
            ("put!", [_, _, _]) => self.op_over(Op::SetIndex, args, &["a", "b", "c"], Vec::new())?,
            ("..", [_, _, ..]) => self.with_operands(args, |n| tried(rt("concat", [slice(n)])))?,
            ("table", []) => rt("table", []),
            ("list", _) => self.with_operands(args, |n| rt("list", [slice(n)]))?,
            _ => return Ok(None),
        };
        Ok(Some(code))
    }

    /// `l op r` as a Rust `bool`: the jump op's Block, its condition the value.
    fn compare(&mut self, h: &str, l: Ref, r: Ref) -> R<T> {
        if let Some(test) = self.kind_test(h, l, r)? {
            return Ok(test);
        }
        // A string literal is an interned string: no other value is equal to it, and an equal one
        // has its word (`prim::eq` decides the same), so the comparison is the words'.
        if Head::named(h) == Some(Head::Same) && (self.string_literal(l).is_some() || self.string_literal(r).is_some()) {
            let exprs = [l, r].into_iter().map(|e| self.expr(e, false)).collect::<R<Vec<_>>>()?;
            let (stmts, n) = self.anf(exprs);
            return Ok(block(stmts, t().paren(n[0].clone().p("==").add(n[1].clone()))));
        }
        let (op, _, _, swap) = Head::named(h).and_then(comparison).ok_or("qc native: not a comparison")?;
        let fields: &[&str] = if swap { &["b", "a"] } else { &["a", "b"] };
        self.op_over(op, &[l, r], fields, Vec::new())
    }

    /// `(= (kind e) "name")` or `(= "name" (kind e))` for a kind name: `kind_is` of `e`, the tag
    /// test that `kind` makes, so no kind name is built or compared.
    fn kind_test(&mut self, h: &str, l: Ref, r: Ref) -> R<Option<T>> {
        if Head::named(h) != Some(Head::Same) || self.bound("kind") {
            return Ok(None);
        }
        for (k, s) in [(l, r), (r, l)] {
            let Some(("kind", &[e])) = self.src.form(k) else { continue };
            let Some(name) = self.string_literal(s).and_then(|s| KIND_NAMES.iter().find(|(lit, _)| lit.as_bytes() == s)) else { continue };
            let v = self.expr(e, false)?;
            let (stmts, n) = self.anf(vec![v]);
            let x = n[0].clone();
            let test = match kind_tags(name.0, &x) {
                Some(test) => test,
                None => call(&["crate", "qc", "vm_heap", "kind_is"], [x, t().path(&["crate", "vm", "Name", name.1])]),
            };
            return Ok(Some(block(stmts, test)));
        }
        Ok(None)
    }

    /// `e` as a Rust boolean: comparisons and `not`/`and`/`or` directly, anything else by truthiness.
    pub fn test(&mut self, e: Ref) -> R<T> {
        if let Some((h, args)) = self.src.form(e)
            && !self.bound(h)
        {
            match (h, args) {
                ("not", &[x]) => return Ok(t().p("!").paren(self.test(x)?)),
                ("and" | "or", _) => return self.test_logic(h == "and", args),
                (_, &[l, r]) if Head::named(h).and_then(comparison).is_some() => return self.compare(h, l, r),
                _ => {}
            }
        }
        Ok(t().paren(self.expr(e, false)?).p(".").id("truthy").paren(t()))
    }

    fn test_logic(&mut self, all: bool, args: &[Ref]) -> R<T> {
        if args.is_empty() {
            return Ok(t().id(if all { "true" } else { "false" }));
        }
        let mut out = t();
        for (i, &a) in args.iter().enumerate() {
            if i > 0 {
                out = out.p(if all { "&&" } else { "||" });
            }
            out = out.paren(self.test(a)?);
        }
        Ok(t().paren(out))
    }

    pub fn call(&mut self, head: Ref, args: &[Ref], tail: bool, all: bool) -> R<T> {
        if let Some(h) = self.src.sym(head)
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
        for &a in args {
            exprs.push(self.expr(a, false)?);
        }
        let (stmts, mut names) = self.anf(exprs);
        let f = names.remove(0);
        let code = self.dynamic_call(f, slice(names), all);
        Ok(block(stmts, code))
    }

    /// A call of fixed top-level function `l`: a Rust call, or a jump when it calls itself in
    /// tail position.
    fn direct(&mut self, h: &str, l: usize, arity: usize, args: &[Ref], tail: bool) -> R<T> {
        let exprs = args.iter().map(|&a| self.expr(a, false)).collect::<R<Vec<_>>>()?;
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

    /// The opcode a literal op name spells (`NAMES`), or None for any other string.
    fn op_literal(&self, r: Ref) -> Option<usize> {
        self.string_literal(r).and_then(|n| NAMES.iter().position(|x| x.as_bytes() == n))
    }

    pub fn primitive(&mut self, h: &str, f: &str, args: &[Ref]) -> R<T> {
        // `(op-code "Move")` is the opcode itself: a constant, not a lookup.
        if h == OP_CODE && let [a] = args && let Some(code) = self.op_literal(*a) {
            return Ok(call(&["Value", "int"], [t().int(code as i64)]));
        }
        let mut exprs = Vec::new();
        for (i, &a) in args.iter().enumerate() {
            let op = if h == EMIT && i == 1 { self.op_literal(a) } else { None };
            exprs.push(match op {
                Some(code) => call(&["Value", "int"], [t().int(code as i64)]),
                None => self.expr(a, false)?,
            });
        }
        let (stmts, names) = self.anf(exprs);
        // A multi-valued primitive also takes the program's results to fill.
        let results = self.multi_prims.contains(h).then(res);
        Ok(block(stmts, tried(call(&prim_path(f), [ident("vm"), slice(names)].into_iter().chain(results)))))
    }

    /// `(send obj "name" args...)`: `obj.name(obj, args...)`.
    pub fn send(&mut self, obj: Ref, name: Ref, args: &[Ref], all: bool) -> R<T> {
        let o = self.expr(obj, false)?;
        let (s1, n1) = self.anf(vec![o]);
        // The method lookup: `SelfOp`'s, the cached field read of a constant name.
        let method = match self.string_literal(name) {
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
        for &a in args {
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
        block(crate::dev::codegen::tokens::let_("r_", call_code).add(call(&["rt", "one"], [res()])).p(";"), ident("r_"))
    }
}

/// The test that value `x` is of kind `kind` as its tags say (`vm_heap::kind`), with no call: a
/// table is a Block too. `None` for a kind with no tags of its own.
fn kind_tags(kind: &str, x: &T) -> Option<T> {
    let tag = |name: &str| x.clone().p(".").id("is").paren(t().path(&["crate", "value", name]));
    let int = x.clone().p(".").id("is_int").paren(t());
    Some(match kind {
        "int" => t().paren(int.p("||").add(tag("TAG_BIGINT"))),
        "float" => x.clone().p(".").id("is_float").paren(t()),
        "string" => tag("TAG_STR"),
        "table" => t().paren(tag("TAG_TABLE").p("||").add(tag("TAG_BLOCK"))),
        "function" => tag("TAG_FUNC"),
        "nil" => x.clone().p(".").id("is_nil").paren(t()),
        "boolean" => t().paren(x.clone().p("==").add(value("TRUE")).p("||").add(x.clone().p("==").add(value("FALSE")))),
        _ => return None,
    })
}

/// `&k.res`: the program's multiple values.
pub fn res() -> T {
    t().p("&").id("k").p(".").id("res")
}
