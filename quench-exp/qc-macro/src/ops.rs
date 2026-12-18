//! Operators, tests and calls as Rust: arithmetic and comparisons through the core's number
//! semantics (integer fast paths inline), tests as Rust booleans, calls to fixed functions as
//! direct Rust calls (a self call in tail position as a jump), primitives as direct calls into the
//! core, and every other call through the program's closure dispatch or the VM.

use crate::block::{Atom, Ref};
use crate::emit::{Emit, R, fn_name};
use crate::op::NAMES;
use crate::tokens::{T, block, call, ident, rt, t, tried, value};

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
const UNARY_ARITH: &[(&str, &str)] = &[("-", "Unm"), ("~", "BNot")];
/// Comparisons: the runtime test and whether it reads its operands swapped.
const COMPARE: &[(&str, &str, bool)] = &[("<", "lt", false), ("<=", "le", false), (">", "lt", true), (">=", "le", true), ("=", "eq", false)];
/// The primitive whose op-name argument is resolved to its opcode at compile time.
const EMIT: &str = "emit";

fn lookup<'a>(table: &[(&'a str, &'a str)], s: &str) -> Option<&'a str> {
    table.iter().find(|(n, _)| *n == s).map(|&(_, v)| v)
}

fn arith(op: &str, a: T, b: T) -> T {
    tried(rt("arith", [t().path(&["Arith", op]), a, b]))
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
    fn field(&mut self, key: &[u8]) -> (T, T) {
        let site = call(&["rt", "site"], [t().id("k").p(".").id("sites"), t().usize(self.sites)]);
        self.sites += 1;
        (self.string(key), site)
    }

    /// `(get o "key")` or `(put! o "key" v)`: a field access with an inline-cache site.
    fn field_access(&mut self, h: &str, args: &[Ref]) -> R<Option<T>> {
        let (o, k, v) = match (h, args) {
            ("get", &[o, k]) => (o, k, None),
            ("put!", &[o, k, v]) => (o, k, Some(v)),
            _ => return Ok(None),
        };
        let Some(key) = self.string_literal(k) else { return Ok(None) };
        let (key, site) = self.field(key);
        Ok(Some(match v {
            None => self.with_operands(&[o], |n| tried(rt("get_field", [n[0].clone(), key, site])))?,
            Some(v) => self.with_operands(&[o, v], |n| block(tried(rt("put_field", [n[0].clone(), key, n[1].clone(), site])).p(";"), value("NIL")))?,
        }))
    }

    pub fn operator(&mut self, h: &str, args: &[Ref]) -> R<Option<T>> {
        if let Some(code) = self.field_access(h, args)? {
            return Ok(Some(code));
        }
        let code = match (h, args) {
            (_, [_]) if lookup(UNARY_ARITH, h).is_some() => {
                let op = lookup(UNARY_ARITH, h).unwrap_or_default();
                self.with_operands(args, |n| arith(op, n[0].clone(), n[0].clone()))?
            }
            ("not", [_]) => self.with_operands(args, |n| call(&["Value", "bool"], [t().p("!").add(n[0].clone()).p(".").id("truthy").paren(t())]))?,
            ("len", [_]) => self.with_operands(args, |n| tried(rt("len", n)))?,
            (_, [_, _]) if lookup(BINARY, h).is_some() => {
                let op = lookup(BINARY, h).unwrap_or_default();
                self.with_operands(args, |n| arith(op, n[0].clone(), n[1].clone()))?
            }
            (_, &[l, r]) if COMPARE.iter().any(|c| c.0 == h) => call(&["Value", "bool"], [self.compare(h, l, r)?]),
            ("get", [_, _]) => self.with_operands(args, |n| tried(rt("get", n)))?,
            ("put!", [_, _, _]) => self.with_operands(args, |n| block(tried(rt("put", n)).p(";"), value("NIL")))?,
            ("..", [_, _, ..]) => self.with_operands(args, |n| tried(rt("concat", [slice(n)])))?,
            ("table", []) => rt("table", []),
            ("list", _) => self.with_operands(args, |n| rt("list", [slice(n)]))?,
            _ => return Ok(None),
        };
        Ok(Some(code))
    }

    fn compare(&mut self, h: &str, l: Ref, r: Ref) -> R<T> {
        let &(_, test, swap) = COMPARE.iter().find(|c| c.0 == h).ok_or("qc native: not a comparison")?;
        self.with_operands(&[l, r], |n| {
            let (a, b) = if swap { (n[1].clone(), n[0].clone()) } else { (n[0].clone(), n[1].clone()) };
            tried(rt(test, [a, b]))
        })
    }

    /// `e` as a Rust boolean: comparisons and `not`/`and`/`or` directly, anything else by truthiness.
    pub fn test(&mut self, e: Ref) -> R<T> {
        if let Some((h, args)) = self.src.form(e)
            && !self.bound(h)
        {
            match (h, args) {
                ("not", &[x]) => return Ok(t().p("!").paren(self.test(x)?)),
                ("and" | "or", _) => return self.test_logic(h == "and", args),
                (_, &[l, r]) if COMPARE.iter().any(|c| c.0 == h) => return self.compare(h, l, r),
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

    pub fn primitive(&mut self, h: &str, f: &str, args: &[Ref]) -> R<T> {
        let mut exprs = Vec::new();
        for (i, &a) in args.iter().enumerate() {
            let op = self.string_literal(a).filter(|_| h == EMIT && i == 1).and_then(|n| NAMES.iter().position(|x| x.as_bytes() == n));
            exprs.push(match op {
                Some(code) => call(&["Value", "int"], [t().int(code as i64)]),
                None => self.expr(a, false)?,
            });
        }
        let (stmts, names) = self.anf(exprs);
        Ok(block(stmts, tried(call(&["crate", "qc", "primitives", f], [ident("vm"), slice(names)]))))
    }

    /// `(send obj "name" args...)`: `obj.name(obj, args...)`.
    pub fn send(&mut self, obj: Ref, name: Ref, args: &[Ref], all: bool) -> R<T> {
        let o = self.expr(obj, false)?;
        let key = match self.string_literal(name) {
            Some(s) => self.string(s),
            None => self.expr(name, false)?,
        };
        let (s1, n1) = self.anf(vec![o, key]);
        let method = tried(rt("get", [n1[0].clone(), n1[1].clone()]));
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
        block(crate::tokens::let_("r_", call_code).add(call(&["rt", "one"], [res()])).p(";"), ident("r_"))
    }
}

/// `&k.res`: the program's multiple values.
pub fn res() -> T {
    t().p("&").id("k").p(".").id("res")
}
