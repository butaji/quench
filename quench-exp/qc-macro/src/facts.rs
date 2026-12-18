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

use crate::tree::Tree;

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
    /// Fixed top-level literals: name → the literal.
    pub literals: HashMap<String, Tree>,
    /// The program's own globals: name → slot, in first-definition order.
    pub globals: HashMap<String, usize>,
    /// Whether the program passes multiple values (a form of `MULTI`): only then do its calls
    /// keep the values protocol (`rt::Results`).
    pub multi: bool,
}

/// The forms that make or take multiple values.
const MULTI: &[&str] = &["...", "return", "return*", "call*", "list*", "let-values", "set-values!"];

/// The parameters and body of `(fn params body...)`.
pub fn as_fn(e: &Tree) -> Option<(&[Tree], &[Tree])> {
    match e {
        Tree::List(items) if matches!(items.first(), Some(Tree::Sym(s)) if s == "fn") => match items.get(1) {
            Some(Tree::List(params)) => Some((params, &items[2..])),
            _ => None,
        },
        _ => None,
    }
}

/// A top-level function definition: its name, parameters and body.
pub fn defined_fn(e: &Tree) -> Option<(&str, &[Tree], &[Tree])> {
    let Tree::List(items) = e else { return None };
    match items.as_slice() {
        [Tree::Sym(d), Tree::List(sig), body @ ..] if d == "define" => match sig.split_first() {
            Some((Tree::Sym(name), params)) => Some((name, params, body)),
            _ => None,
        },
        [Tree::Sym(d), Tree::Sym(name), f] if d == "define" => as_fn(f).map(|(p, b)| (name.as_str(), p, b)),
        _ => None,
    }
}

fn is_literal(t: &Tree) -> bool {
    matches!(t, Tree::Int(_) | Tree::Float(_) | Tree::Bool(_) | Tree::Str(_))
}

struct Walk<'f> {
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

pub fn analyze(forms: &[Tree]) -> Facts {
    let mut facts = Facts::default();
    let mut w = Walk { facts: &mut facts, scopes: Vec::new(), lambdas: Vec::new(), depth: 0, defines: HashMap::new(), assigned: Vec::new() };
    let mut top = Vec::new();
    for f in forms {
        top.push(w.facts.lambdas.len());
        w.walk(f);
    }
    let fixed = |name: &str| w.defines.get(name) == Some(&1) && !w.assigned.iter().any(|a| a == name);
    let mut functions = HashMap::new();
    let mut literals = HashMap::new();
    for (f, &lambda) in forms.iter().zip(&top) {
        if let Some((name, params, _)) = defined_fn(f).filter(|(n, p, _)| fixed(n) && !crate::emit::params_of(p).1) {
            functions.insert(name.to_string(), (lambda, params.len()));
        } else if let Tree::List(items) = f
            && let [Tree::Sym(d), Tree::Sym(name), lit] = items.as_slice()
            && d == "define"
            && is_literal(lit)
            && fixed(name)
        {
            literals.insert(name.clone(), lit.clone());
        }
    }
    facts.functions = functions;
    facts.literals = literals;
    facts
}

impl Walk<'_> {
    fn bound(&self, name: &str) -> Option<(usize, usize)> {
        self.scopes.iter().rev().find(|(n, _, _)| n == name).map(|&(_, b, d)| (b, d))
    }

    fn declare(&mut self, name: &Tree) -> usize {
        let b = self.facts.bindings.len();
        self.facts.bindings.push(Binding::default());
        if let Tree::Sym(name) = name {
            self.scopes.push((name.clone(), b, self.depth));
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

    fn walk(&mut self, e: &Tree) {
        match e {
            Tree::Sym(s) => self.reference(s, false),
            Tree::List(items) => match items.split_first() {
                Some((Tree::Sym(s), args)) if self.bound(s).is_none() && MULTI.contains(&s.as_str()) && !(s == "return" && args.len() == 1) => {
                    self.facts.multi = true;
                    if !self.special(s, args) {
                        args.iter().for_each(|i| self.walk(i));
                    }
                }
                Some((Tree::Sym(s), args)) if self.bound(s).is_none() && self.special(s, args) => {}
                _ => items.iter().for_each(|i| self.walk(i)),
            },
            _ => {}
        }
    }

    /// The forms that bind, assign or quote; false for any other head.
    fn special(&mut self, s: &str, args: &[Tree]) -> bool {
        match (s, args) {
            ("quote", _) => {}
            ("define", [Tree::List(sig), body @ ..]) => {
                self.count(sig.first());
                self.lambda(&sig[1..], body);
            }
            ("define", [name, value]) => {
                self.count(Some(name));
                self.walk(value);
            }
            ("fn", [Tree::List(params), body @ ..]) => self.lambda(params, body),
            ("let", [Tree::List(bindings), body @ ..]) => self.let_(bindings, body),
            ("set!", [Tree::Sym(name), value]) => {
                self.walk(value);
                self.reference(name, true);
            }
            ("label" | "goto", _) => {}
            ("let-values", [Tree::List(binding), body @ ..]) if binding.len() == 2 => {
                self.walk(&binding[1]);
                self.scoped(|w| {
                    if let Tree::List(names) = &binding[0] {
                        names.iter().for_each(|n| _ = w.declare(n));
                    }
                    body.iter().for_each(|f| w.walk(f));
                });
            }
            ("set-values!", [Tree::List(names), e]) => {
                self.walk(e);
                for n in names {
                    if let Tree::Sym(n) = n {
                        self.reference(n, true);
                    }
                }
            }
            ("forin", [Tree::List(names), Tree::List(triple), body @ ..]) => {
                triple.iter().for_each(|h| self.walk(h));
                self.scoped(|w| {
                    names.iter().for_each(|n| _ = w.declare(n));
                    body.iter().for_each(|f| w.walk(f));
                });
            }
            ("for", [Tree::List(header), body @ ..]) if !header.is_empty() => {
                header[1..].iter().for_each(|h| self.walk(h));
                self.scoped(|w| {
                    w.declare(&header[0]);
                    body.iter().for_each(|f| w.walk(f));
                });
            }
            _ => return false,
        }
        true
    }

    fn count(&mut self, name: Option<&Tree>) {
        if let Some(Tree::Sym(n)) = name {
            *self.defines.entry(n.clone()).or_default() += 1;
            let slot = self.facts.globals.len();
            self.facts.globals.entry(n.clone()).or_insert(slot);
        }
    }

    fn scoped(&mut self, f: impl FnOnce(&mut Self)) {
        let kept = self.scopes.len();
        f(self);
        self.scopes.truncate(kept);
    }

    fn lambda(&mut self, params: &[Tree], body: &[Tree]) {
        let l = self.facts.lambdas.len();
        self.facts.lambdas.push(Lambda::default());
        self.depth += 1;
        self.lambdas.push((l, self.depth));
        self.scoped(|w| {
            for p in crate::emit::params_of(params).0 {
                w.declare(p);
            }
            body.iter().for_each(|f| w.walk(f));
        });
        self.lambdas.pop();
        self.depth -= 1;
    }

    fn let_(&mut self, bindings: &[Tree], body: &[Tree]) {
        self.scoped(|w| {
            for binding in bindings {
                let Tree::List(pair) = binding else { continue };
                let [name, init] = pair.as_slice() else { continue };
                if as_fn(init).is_some() {
                    let b = w.declare(name);
                    w.facts.bindings[b].assigned = true;
                    w.walk(init);
                } else {
                    w.walk(init);
                    w.declare(name);
                }
            }
            body.iter().for_each(|f| w.walk(f));
        });
    }
}
