//! Printing a residual term onto words: every expression becomes a [`Node`] over frame slots.
//!
//! The residual is `(do (define f (fn params body)) ... main)`. Variables resolve to slots at
//! print time; quoted constants become words once; kernel rows are called through their word
//! body; residual functions are called by index; a lifted `fn` captures the slots its body
//! names. A call in tail position becomes a [`Flow::Tail`] for the caller's trampoline.

use rustc_hash::FxHashMap;

use crate::heap::Heap;
use crate::kernel::{self, WordFn};
use crate::residual::exec::{Args, Callee, Flow, Func, Node, Program, State, Step, invoke};
use crate::repr::word::Boxed;
use crate::term::{Node as TermNode, Store, Sym, T};

/// The slots one function's code names: its variables (innermost last) and how many it uses.
#[derive(Default)]
struct Scope {
    vars: Vec<(Sym, usize)>,
    slots: usize,
}

impl Scope {
    fn slot(&self, s: Sym) -> Option<usize> {
        self.vars.iter().rev().find(|&&(v, _)| v == s).map(|&(_, i)| i)
    }

    fn bind(&mut self, s: Sym) -> usize {
        let i = self.slots;
        self.slots += 1;
        self.vars.push((s, i));
        i
    }
}

struct Printer<'a> {
    store: &'a Store,
    heap: &'a mut Heap,
    defs: FxHashMap<Sym, u32>,
    funcs: Vec<Option<Func>>,
}

type Printed = Result<Node, String>;

/// Prints the residual program `t` (constants go into `heap`).
pub fn compile_program(store: &Store, heap: &mut Heap, t: T) -> Result<Program, String> {
    let forms = match store.items(t) {
        Some([head, rest @ ..]) if store.is(*head, "do") => rest.to_vec(),
        _ => vec![t],
    };
    let (main, defs) = forms.split_last().ok_or("empty residual")?;
    let mut p = Printer { store, heap, defs: FxHashMap::default(), funcs: Vec::new() };
    p.definitions(defs)?;
    let main_index = p.reserve();
    let mut scope = Scope::default();
    let body = p.expr(&mut scope, *main, true)?;
    p.funcs[main_index as usize] = Some(Func { params: 0, captures: 0, slots: scope.slots, body, label: "main".into() });
    let funcs = p.funcs.into_iter().map(|f| f.ok_or("unprinted function")).collect::<Result<_, _>>()?;
    Ok(Program { funcs, main: main_index })
}

fn constant(v: Boxed) -> Node {
    Box::new(move |_, _, _| Ok(v))
}

fn slot(i: usize) -> Node {
    Box::new(move |_, st, base| Ok(st.stack[base + i]))
}

fn run_args(prog: &Program, st: &mut State, base: usize, args: &[Node]) -> Result<Args, Flow> {
    args.iter().map(|a| a(prog, st, base)).collect()
}

impl Printer<'_> {
    /// Prints the residual's top-level `(define name (fn ...))` forms; names are reserved first
    /// so the definitions can call each other.
    fn definitions(&mut self, defs: &[T]) -> Result<(), String> {
        let store = self.store;
        let mut bodies = Vec::new();
        for &d in defs {
            let Some(&[_, name, f]) = store.items(d).filter(|_| store.head(d).is_some_and(|h| store.name(h) == "define")) else {
                return Err(format!("not a definition: {}", crate::read::print(store, d)));
            };
            let name = store.as_sym(name).ok_or("definition name")?;
            let index = self.reserve();
            self.defs.insert(name, index);
            bodies.push((index, f));
        }
        for (index, f) in bodies {
            let func = self.definition(f)?;
            self.funcs[index as usize] = Some(func);
        }
        Ok(())
    }

    fn reserve(&mut self) -> u32 {
        self.funcs.push(None);
        u32::try_from(self.funcs.len() - 1).expect("function overflow")
    }

    fn name(&self, t: T) -> Option<&str> {
        self.store.as_sym(t).map(|s| self.store.name(s))
    }

    fn expr(&mut self, sc: &mut Scope, e: T, tail: bool) -> Printed {
        match self.store.node(e) {
            TermNode::Sym(s) => self.var(sc, *s, e),
            TermNode::List(items) if !items.is_empty() => {
                let items = items.to_vec();
                self.form(sc, &items, tail)
            }
            _ => Ok(constant(self.heap.from_term(self.store, e))),
        }
    }

    fn var(&mut self, sc: &Scope, s: Sym, e: T) -> Printed {
        if let Some(i) = sc.slot(s) {
            return Ok(slot(i));
        }
        match self.store.name(s) {
            "true" | "false" => Ok(constant(self.heap.from_term(self.store, e))),
            other => Err(format!("unbound variable {other}")),
        }
    }

    fn form(&mut self, sc: &mut Scope, items: &[T], tail: bool) -> Printed {
        match (self.name(items[0]), items) {
            (Some("quote"), &[_, x]) => Ok(constant(self.heap.from_term(self.store, x))),
            (Some("let"), &[_, bindings, body]) => self.let_form(sc, bindings, body, tail),
            (Some("if"), &[_, c, then, ref els @ ..]) if els.len() <= 1 => self.if_form(sc, c, then, els.first().copied(), tail),
            (Some("do"), &[_, ref forms @ ..]) => self.do_form(sc, forms, tail),
            (Some("fn"), &[_, params, body]) => self.closure(sc, params, body),
            (Some("reset"), &[_, body]) => self.reset(sc, body),
            (Some("shift"), &[_, k, body]) => self.shift(sc, k, body),
            _ => self.app(sc, items, tail),
        }
    }

    fn let_form(&mut self, sc: &mut Scope, bindings: T, body: T, tail: bool) -> Printed {
        let mut pairs = self.store.items(bindings).ok_or("let bindings")?.to_vec();
        // `(let (... (v e)) v)` returns e: e keeps the let's tail position (a residual loop).
        let last = pairs.last().and_then(|&p| self.store.items(p)).and_then(|p| p.first().copied());
        let returned = if last == Some(body) { pairs.pop().and_then(|p| self.store.items(p)?.get(1).copied()) } else { None };
        let depth = sc.vars.len();
        let mut steps = Vec::with_capacity(pairs.len());
        for pair in pairs {
            let Some(&[name, init]) = self.store.items(pair) else { return Err("let binding".into()) };
            let node = self.expr(sc, init, false)?;
            let s = self.store.as_sym(name).ok_or("let name")?;
            steps.push((sc.bind(s), node));
        }
        let body = self.expr(sc, returned.unwrap_or(body), tail)?;
        sc.vars.truncate(depth);
        Ok(Box::new(move |prog, st, base| {
            for (i, node) in &steps {
                let v = node(prog, st, base)?;
                st.stack[base + i] = v;
            }
            body(prog, st, base)
        }))
    }

    fn if_form(&mut self, sc: &mut Scope, c: T, then: T, els: Option<T>, tail: bool) -> Printed {
        let c = self.expr(sc, c, false)?;
        let then = self.expr(sc, then, tail)?;
        let els = match els {
            Some(e) => self.expr(sc, e, tail)?,
            None => constant(self.heap.from_term(self.store, self.store.nil)),
        };
        Ok(Box::new(move |prog, st, base| {
            let v = c(prog, st, base)?;
            if st.truthy(v) { then(prog, st, base) } else { els(prog, st, base) }
        }))
    }

    fn do_form(&mut self, sc: &mut Scope, forms: &[T], tail: bool) -> Printed {
        let Some((&last, init)) = forms.split_last() else {
            return Ok(constant(self.heap.from_term(self.store, self.store.nil)));
        };
        let init = init.iter().map(|&f| self.expr(sc, f, false)).collect::<Result<Vec<_>, _>>()?;
        let last = self.expr(sc, last, tail)?;
        Ok(Box::new(move |prog, st, base| {
            for node in &init {
                node(prog, st, base)?;
            }
            last(prog, st, base)
        }))
    }

    fn reset(&mut self, sc: &mut Scope, body: T) -> Printed {
        let body = self.expr(sc, body, false)?;
        Ok(Box::new(move |prog, st, base| match body(prog, st, base) {
            Err(Flow::Abort(v)) => Ok(v),
            other => other,
        }))
    }

    fn shift(&mut self, sc: &mut Scope, k: T, body: T) -> Printed {
        if mentions(self.store, body, k) {
            return Err("a shift that resumes its continuation is not printed yet".into());
        }
        let body = self.expr(sc, body, false)?;
        Ok(Box::new(move |prog, st, base| Err(Flow::Abort(body(prog, st, base)?))))
    }
}

/// The source of a function body, for profiles (empty unless `QUENCH_CORE_PROFILE` is set).
fn label(store: &Store, body: T) -> String {
    if std::env::var_os("QUENCH_CORE_PROFILE").is_none() {
        return String::new();
    }
    crate::read::print(store, body)
}

/// Whether `t` contains the term `x`.
fn mentions(store: &Store, t: T, x: T) -> bool {
    t == x || store.items(t).is_some_and(|items| items.iter().any(|&i| mentions(store, i, x)))
}

impl Printer<'_> {
    /// A function of `params` and `body` over `captured` (slots of the enclosing scope, copied
    /// into the frame after the arguments when the closure is made).
    fn function(&mut self, params: T, body: T, captured: &[Sym]) -> Result<Func, String> {
        let params = self.store.items(params).ok_or("fn params")?.to_vec();
        let mut sc = Scope::default();
        for &p in &params {
            sc.bind(self.store.as_sym(p).ok_or("fn param")?);
        }
        for &s in captured {
            sc.bind(s);
        }
        let label = label(self.store, body);
        let body = self.expr(&mut sc, body, true)?;
        Ok(Func { params: params.len(), captures: captured.len(), slots: sc.slots, body, label })
    }

    fn definition(&mut self, f: T) -> Result<Func, String> {
        let Some(&[head, params, body]) = self.store.items(f) else { return Err("definition is not a fn".into()) };
        if !self.store.is(head, "fn") {
            return Err("definition is not a fn".into());
        }
        self.function(params, body, &[])
    }

    /// A lifted closure: captures every enclosing variable its body names.
    fn closure(&mut self, sc: &Scope, params: T, body: T) -> Printed {
        let mut captured = Vec::new();
        free_vars(self.store, body, sc, &mut captured);
        let index = self.reserve();
        let func = self.function(params, body, &captured)?;
        self.funcs[index as usize] = Some(func);
        let slots: Vec<usize> = captured.iter().filter_map(|&s| sc.slot(s)).collect();
        Ok(Box::new(move |_, st, base| {
            let values: Box<[Boxed]> = slots.iter().map(|&i| st.stack[base + i]).collect();
            Ok(st.closure(index, values))
        }))
    }

    /// `(head args...)`: a call of a residual function, a kernel row, or a computed value.
    fn app(&mut self, sc: &mut Scope, items: &[T], tail: bool) -> Printed {
        let (head, args) = (items[0], &items[1..]);
        let args = args.iter().map(|&a| self.expr(sc, a, false)).collect::<Result<Vec<_>, _>>()?;
        let named = self.store.as_sym(head).filter(|&s| sc.slot(s).is_none());
        if let Some(s) = named {
            if let Some(&f) = self.defs.get(&s) {
                return Ok(call(Target::Func(f), args, tail));
            }
            return self.row(s, args);
        }
        let callee = self.expr(sc, head, false)?;
        Ok(call(Target::Computed(callee), args, tail))
    }

    fn row(&mut self, s: Sym, args: Vec<Node>) -> Printed {
        let name = self.store.name(s);
        let word = kernel::lookup(self.store, s).and_then(|p| p.word).ok_or_else(|| format!("no word row for {name}"))?;
        Ok(row_node(word, args))
    }
}

fn row_node(word: WordFn, args: Vec<Node>) -> Node {
    Box::new(move |prog, st, base| {
        let values = run_args(prog, st, base, &args)?;
        word(&mut st.heap, &values).map_err(Flow::Fault)
    })
}

/// What a call calls: a residual function, or the value an expression evaluates to.
enum Target {
    Func(u32),
    Computed(Node),
}

fn call(target: Target, args: Vec<Node>, tail: bool) -> Node {
    Box::new(move |prog, st, base| -> Step {
        let target = match &target {
            Target::Computed(node) => Callee::Value(node(prog, st, base)?),
            Target::Func(f) => Callee::Func(*f),
        };
        let values = run_args(prog, st, base, &args)?;
        if tail { Err(Flow::Tail(target, values)) } else { invoke(prog, st, target, values) }
    })
}

/// The variables of `sc` that `t` names, in first-use order.
fn free_vars(store: &Store, t: T, sc: &Scope, out: &mut Vec<Sym>) {
    match store.node(t) {
        TermNode::Sym(s) if sc.slot(*s).is_some() && !out.contains(s) => out.push(*s),
        TermNode::List(items) if !(items.first().is_some_and(|&h| store.is(h, "quote"))) => {
            for &i in items.iter() {
                free_vars(store, i, sc, out);
            }
        }
        _ => {}
    }
}
