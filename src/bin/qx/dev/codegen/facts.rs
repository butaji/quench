//! What the native compiler proves about a QuenchCode program before emitting it:
//! - each binding (parameter, `let`, `for` variable), in source pre-order: whether a nested
//!   function captures it and whether it is assigned, so only captured-and-assigned bindings
//!   live in cells and every other binding is a plain Rust local;
//! - each function (`fn` or `define`d), in source pre-order: the bindings it captures, which make
//!   its flat closure environment;
//! - the program's own globals, the names it `define`s: slots of the program, not of the VM's
//!   global table, so no other code reaches them and a use costs an index;
//! - the globals that are fixed: defined once at top level and never assigned, so a function is
//!   called directly and a literal is folded.
//!
//! The emitter walks the program in the same order and reads these facts by index.

use std::collections::HashMap;

use ql::block::{Atom, Blocks, Ref};

#[derive(Default)]
pub struct Binding {
    pub captured: bool,
    pub assigned: bool,
}

impl Binding {
    /// Whether the binding lives in a cell: a closure shares it and someone assigns it (a `let`
    /// function's own name is assigned after its closure captures it).
    pub fn cell(&self) -> bool {
        self.captured && self.assigned
    }
}

#[derive(Default)]
pub struct Lambda {
    /// The bindings of enclosing functions it uses, in first-use order: its environment slots.
    pub captures: Vec<usize>,
}

#[derive(Default)]
pub struct Facts {
    pub bindings: Vec<Binding>,
    pub lambdas: Vec<Lambda>,
    /// Fixed top-level functions: name → (function index, arity).
    pub functions: HashMap<String, (usize, usize)>,
    /// Fixed top-level literals: name → the literal (a number, a boolean, a string literal).
    pub literals: HashMap<String, Ref>,
    /// The program's own globals: name → slot, in first-definition order.
    pub globals: HashMap<String, usize>,
    /// Whether the program passes multiple values (a form of `MULTI`): only then do its calls
    /// keep the values protocol (`rt::Results`).
    pub multi: bool,
}

/// The forms that make or take multiple values.
const MULTI: &[&str] = &["...", "return", "return*", "call*", "list*", "let-values", "set-values!"];

/// The parameters and body of `(fn params body...)`.
pub fn as_fn(b: &Blocks, e: Ref) -> Option<(&[Ref], &[Ref])> {
    match b.form(e)? {
        ("fn", [params, body @ ..]) => Some((b.list(*params)?, body)),
        _ => None,
    }
}

/// A top-level function definition: its name, parameters and body.
pub fn defined_fn(b: &Blocks, e: Ref) -> Option<(&str, &[Ref], &[Ref])> {
    match b.form(e)? {
        ("define" | "defnative", [sig, body @ ..]) if b.list(*sig).is_some() => {
            let (&name, params) = b.list(*sig)?.split_first()?;
            Some((b.sym(name)?, params, body))
        }
        ("define" | "defnative", &[name, f]) => as_fn(b, f).and_then(|(p, body)| Some((b.sym(name)?, p, body))),
        _ => None,
    }
}

/// A literal a fixed global folds to: a number, a boolean or a string literal.
fn is_literal(b: &Blocks, t: Ref) -> bool {
    let quoted = b.quoted(t).map(|q| b.atom(q));
    matches!(b.atom(t), Atom::Int(_) | Atom::Float(_) | Atom::Bool(_)) || matches!(quoted, Some(Atom::Str(_) | Atom::Sym(_)))
}

struct Walk<'f> {
    b: &'f Blocks,
    facts: &'f mut Facts,
    /// (name, binding, function depth) of every binding in scope.
    scopes: Vec<(String, usize, usize)>,
    /// The functions being walked, with their depth.
    lambdas: Vec<(usize, usize)>,
    depth: usize,
    /// Global names: how often defined, and whether assigned.
    defines: HashMap<String, usize>,
    assigned: Vec<String>,
}

pub fn analyze(b: &Blocks, forms: &[Ref]) -> Facts {
    let mut facts = Facts::default();
    let mut w = Walk { b, facts: &mut facts, scopes: Vec::new(), lambdas: Vec::new(), depth: 0, defines: HashMap::new(), assigned: Vec::new() };
    let mut top = Vec::new();
    for &f in forms {
        top.push(w.facts.lambdas.len());
        w.walk(f);
    }
    let fixed = |name: &str| w.defines.get(name) == Some(&1) && !w.assigned.iter().any(|a| a == name);
    let mut functions = HashMap::new();
    let mut literals = HashMap::new();
    for (&f, &lambda) in forms.iter().zip(&top) {
        if let Some((name, params, _)) = defined_fn(b, f).filter(|(n, p, _)| fixed(n) && !crate::dev::codegen::emit::params_of(b, p).1) {
            functions.insert(name.to_string(), (lambda, params.len()));
        } else if let Some(("define" | "defnative", &[name, lit])) = b.form(f)
            && let Some(name) = b.sym(name)
            && is_literal(b, lit)
            && fixed(name)
        {
            literals.insert(name.to_string(), lit);
        }
    }
    facts.functions = functions;
    facts.literals = literals;
    facts
}

impl<'f> Walk<'f> {
    fn bound(&self, name: &str) -> Option<(usize, usize)> {
        self.scopes.iter().rev().find(|(n, _, _)| n == name).map(|&(_, b, d)| (b, d))
    }

    fn declare(&mut self, name: Ref) -> usize {
        let b = self.facts.bindings.len();
        self.facts.bindings.push(Binding::default());
        if let Some(name) = self.b.sym(name) {
            self.scopes.push((name.to_string(), b, self.depth));
        }
        b
    }

    fn reference(&mut self, name: &str, assign: bool) {
        let Some((b, depth)) = self.bound(name) else {
            if assign {
                self.assigned.push(name.into());
            }
            return;
        };
        self.facts.bindings[b].assigned |= assign;
        if depth < self.depth {
            self.facts.bindings[b].captured = true;
            for &(l, d) in &self.lambdas {
                let caps = &mut self.facts.lambdas[l].captures;
                if d > depth && !caps.contains(&b) {
                    caps.push(b);
                }
            }
        }
    }

    fn walk(&mut self, e: Ref) {
        let b = self.b;
        if let Some(s) = b.sym(e) {
            return self.reference(s, false);
        }
        let Some(items) = b.list(e) else { return };
        match b.form(e) {
            Some((s, args)) if self.bound(s).is_none() && MULTI.contains(&s) && !(s == "return" && args.len() == 1) => {
                self.facts.multi = true;
                if !self.special(s, args) {
                    args.iter().for_each(|&i| self.walk(i));
                }
            }
            Some((s, args)) if self.bound(s).is_none() && self.special(s, args) => {}
            _ => items.iter().for_each(|&i| self.walk(i)),
        }
    }

    /// The forms that bind, assign or quote; false for any other head.
    fn special(&mut self, s: &str, args: &'f [Ref]) -> bool {
        let b = self.b;
        let first = args.first().and_then(|&r| b.list(r));
        match (s, first, args) {
            ("quote" | "label" | "goto", _, _) => {}
            ("define" | "defnative", Some(sig), [_, body @ ..]) => {
                self.count(sig.first().copied());
                self.lambda(sig.get(1..).unwrap_or_default(), body);
            }
            ("define", None, &[name, value]) => {
                self.count(Some(name));
                self.walk(value);
            }
            ("fn", Some(params), [_, body @ ..]) => self.lambda(params, body),
            ("let", Some(bindings), [_, body @ ..]) => self.let_(bindings, body),
            ("set!", None, &[name, value]) if b.sym(name).is_some() => self.assign(&[name], value),
            ("set-values!", Some(names), &[_, e]) => self.assign(names, e),
            ("let-values", Some([names, e]), [_, body @ ..]) => self.bind(std::slice::from_ref(e), b.list(*names).unwrap_or_default(), body),
            ("forin", Some(names), [_, triple, body @ ..]) => self.bind(b.list(*triple).unwrap_or_else(|| std::slice::from_ref(triple)), names, body),
            ("for", Some([var, bounds @ ..]), [_, body @ ..]) => self.bind(bounds, std::slice::from_ref(var), body),
            _ => return false,
        }
        true
    }

    /// The names (symbols) of `names` assigned `e`.
    fn assign(&mut self, names: &[Ref], e: Ref) {
        self.walk(e);
        names.iter().filter_map(|&n| self.b.sym(n)).for_each(|n| self.reference(n, true));
    }

    /// `inits` walked outside, then `body` in a scope binding `names`.
    fn bind(&mut self, inits: &[Ref], names: &[Ref], body: &[Ref]) {
        inits.iter().for_each(|&e| self.walk(e));
        self.scoped(|w| {
            names.iter().for_each(|&n| _ = w.declare(n));
            body.iter().for_each(|&f| w.walk(f));
        });
    }

    fn count(&mut self, name: Option<Ref>) {
        if let Some(n) = name.and_then(|n| self.b.sym(n)) {
            *self.defines.entry(n.to_string()).or_default() += 1;
            let slot = self.facts.globals.len();
            self.facts.globals.entry(n.to_string()).or_insert(slot);
        }
    }

    fn scoped(&mut self, f: impl FnOnce(&mut Self)) {
        let kept = self.scopes.len();
        f(self);
        self.scopes.truncate(kept);
    }

    fn lambda(&mut self, params: &'f [Ref], body: &'f [Ref]) {
        let l = self.facts.lambdas.len();
        self.facts.lambdas.push(Lambda::default());
        self.depth += 1;
        self.lambdas.push((l, self.depth));
        let b = self.b;
        self.scoped(|w| {
            for &p in crate::dev::codegen::emit::params_of(b, params).0 {
                w.declare(p);
            }
            body.iter().for_each(|&f| w.walk(f));
        });
        self.lambdas.pop();
        self.depth -= 1;
    }

    fn let_(&mut self, bindings: &'f [Ref], body: &'f [Ref]) {
        let src = self.b;
        self.scoped(|w| {
            for &binding in bindings {
                let Some(&[name, init]) = src.list(binding) else { continue };
                if as_fn(src, init).is_some() {
                    let b = w.declare(name);
                    w.facts.bindings[b].assigned = true;
                    w.walk(init);
                } else {
                    w.walk(init);
                    w.declare(name);
                }
            }
            body.iter().for_each(|&f| w.walk(f));
        });
    }
}
