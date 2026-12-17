//! Printing a residual term onto words: every expression becomes a [`Node`] over frame slots.
//!
//! The residual is `(do (define f (fn params body)) ... main)`. Variables resolve to slots at
//! print time; quoted constants become words once; kernel rows are called through their word
//! body; residual functions are called by index; a lifted `fn` captures the slots its body
//! names. A call in tail position becomes a [`Exit::Tail`] for the caller's trampoline.

use rustc_hash::FxHashMap;

use crate::heap::Heap;
use crate::kernel;
use crate::residual::exec::{Args, Callee, Exit, Func, Node, Operand, Program, State, Step, invoke, push_args};
use crate::residual::row::row_node;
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

/// How a program's small definitions are called: `Inline` copies a leaf's body into each call (a
/// program run many times over), `Call` calls every definition (a program run once).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Leaves {
    Inline,
    Call,
}

struct Printer<'a> {
    store: &'a Store,
    heap: &'a mut Heap,
    defs: FxHashMap<Sym, u32>,
    /// Definitions small enough to print inline at each call: `(params body)`.
    leaves: FxHashMap<Sym, (T, T)>,
    /// The leaves being printed inline, innermost last: a leaf already here is called instead.
    inlining: Vec<Sym>,
    funcs: Vec<Option<Func>>,
    /// Every constant word made so far: `Program::constants`, the roots of the heap.
    constants: Vec<Boxed>,
    /// The lifted closures printed so far, for the native printer.
    lifted: Vec<Lifted>,
}

/// A lifted `fn`: its function index, its parameter names, the names it captures (its frame's
/// slots after the parameters), and its body.
pub struct Lifted {
    pub index: u32,
    pub params: Vec<Sym>,
    pub captured: Vec<Sym>,
    pub body: T,
}

/// The most term nodes a leaf definition's body may have to be printed inline.
const LEAF_SIZE: usize = 160;
/// The deepest nest of leaves printed inline into one another.
const INLINE_DEPTH: usize = 6;

type Printed = Result<Node, String>;

/// Prints the residual program `t` (constants go into `heap`).
/// With `jit`, the admitted definitions also run as machine code (`residual::native`).
pub fn compile_program(store: &Store, heap: &mut Heap, t: T, jit: bool, leaves: Leaves) -> Result<Program, String> {
    let forms = match store.items(t) {
        Some([head, rest @ ..]) if store.is(*head, "do") => rest.to_vec(),
        _ => vec![t],
    };
    let (main, defs) = forms.split_last().ok_or("empty residual")?;
    let mut p = Printer { store, heap, defs: FxHashMap::default(), leaves: FxHashMap::default(), inlining: Vec::new(), funcs: Vec::new(), constants: Vec::new(), lifted: Vec::new() };
    p.definitions(defs, leaves)?;
    let main_index = p.reserve();
    let mut scope = Scope::default();
    let body = p.expr(&mut scope, *main, true)?;
    p.funcs[main_index as usize] = Some(Func { params: 0, variadic: false, captures: 0, slots: scope.slots, body, label: "main".into() });
    let native = crate::residual::attach_native(jit, store, defs, &p.defs, &mut p.funcs, &mut *p.heap, &mut p.constants, &p.lifted)?;
    let funcs = p.funcs.into_iter().map(|f| f.ok_or("unprinted function")).collect::<Result<_, _>>()?;
    Ok(Program { funcs, main: main_index, constants: p.constants, native })
}

fn slot(i: usize) -> Node {
    Box::new(move |_, st, base| Ok(st.stack[base + i]))
}

impl Printer<'_> {
    /// The node of quoted `t`: its word is made once, and kept as a root of the program.
    fn quoted(&mut self, t: T) -> Node {
        let v = self.constant(t);
        Box::new(move |_, _, _| Ok(v))
    }

    /// The word of quoted `t`, made once and kept as a root of the program.
    fn constant(&mut self, t: T) -> Boxed {
        let v = self.heap.from_term(self.store, t);
        self.constants.push(v);
        v
    }

    /// The operand of an argument: a slot or a quoted constant is read in place.
    fn operand(&mut self, sc: &mut Scope, e: T) -> Result<Operand, String> {
        let store = self.store;
        match store.node(e) {
            TermNode::Sym(s) => match sc.slot(*s) {
                Some(i) => Ok(Operand::Slot(i)),
                None => self.expr(sc, e, false).map(Operand::Node),
            },
            TermNode::List(items) => match &items[..] {
                [head, x] if self.name(*head) == Some("quote") => Ok(Operand::Const(self.constant(*x))),
                _ => self.expr(sc, e, false).map(Operand::Node),
            },
            _ => Ok(Operand::Const(self.constant(e))),
        }
    }


    /// Prints the residual's top-level `(define name (fn ...))` forms; names are reserved first
    /// so the definitions can call each other.
    fn definitions(&mut self, defs: &[T], leaves: Leaves) -> Result<(), String> {
        let store = self.store;
        let mut bodies = Vec::new();
        for &d in defs {
            let Some(&[_, name, f]) = store.items(d).filter(|_| store.head(d).is_some_and(|h| store.name(h) == "define")) else {
                return Err(format!("not a definition: {}", crate::read::print(store, d)));
            };
            let name = store.as_sym(name).ok_or("definition name")?;
            let index = self.reserve();
            self.defs.insert(name, index);
            bodies.push((name, f));
        }
        if leaves == Leaves::Inline {
            for &(name, f) in &bodies {
                self.note_leaf(name, f);
            }
        }
        for (name, f) in bodies {
            let index = self.defs[&name];
            let func = self.definition(f)?;
            self.funcs[index as usize] = Some(func);
        }
        Ok(())
    }

    /// Records `(define name (fn params body))` as a leaf when its body is small and makes no
    /// closure or continuation: such a call is printed inline.
    fn note_leaf(&mut self, name: Sym, f: T) {
        let Some(&[_, params, body]) = self.store.items(f) else { return };
        // A variadic leaf takes its arguments as a list: it is called, not inlined.
        if self.store.as_sym(params).is_some() {
            return;
        }
        let mut size = 0;
        if self.is_leaf_body(body, &mut size) {
            self.leaves.insert(name, (params, body));
        }
    }

    fn is_leaf_body(&self, t: T, size: &mut usize) -> bool {
        *size += 1;
        if *size > LEAF_SIZE {
            return false;
        }
        match self.store.node(t) {
            TermNode::List(items) => match items.first().and_then(|&h| self.name(h)) {
                Some("quote") => true,
                Some("fn" | "reset" | "shift" | "define") => false,
                _ => items.iter().all(|&i| self.is_leaf_body(i, size)),
            },
            _ => true,
        }
    }

    /// A leaf call printed inline: the arguments go to fresh slots of this frame.
    fn inline(&mut self, sc: &mut Scope, params: T, body: T, args: Vec<Operand>, tail: bool) -> Printed {
        let params = self.store.items(params).ok_or("fn params")?.to_vec();
        if params.len() != args.len() {
            return Err("leaf arity".into());
        }
        let depth = sc.vars.len();
        let slots: Vec<usize> = params.iter().map(|&p| self.store.as_sym(p).map(|s| sc.bind(s))).collect::<Option<_>>().ok_or("fn param")?;
        let body = self.expr(sc, body, tail)?;
        sc.vars.truncate(depth);
        let steps: Vec<(usize, Operand)> = slots.into_iter().zip(args).collect();
        Ok(Box::new(move |prog, st, base| {
            for (i, arg) in &steps {
                let v = arg.get(prog, st, base)?;
                st.stack[base + i] = v;
            }
            body(prog, st, base)
        }))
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
            _ => Ok(self.quoted(e)),
        }
    }

    fn var(&mut self, sc: &Scope, s: Sym, e: T) -> Printed {
        if let Some(i) = sc.slot(s) {
            return Ok(slot(i));
        }
        // A definition used as a value: a closure of it, made when the node runs.
        if let Some(&f) = self.defs.get(&s) {
            return Ok(Box::new(move |prog, st, _| {
                let arity = prog.funcs[f as usize].arity();
                Ok(st.closure(f, arity, Box::new([])))
            }));
        }
        match self.store.name(s) {
            "true" | "false" => Ok(self.quoted(e)),
            // A DSL global that is a value (not a definition the program prints): its word is a root.
            other => match self.heap.global_named(other) {
                Some(v) => Ok(Box::new(move |_, _, _| Ok(v))),
                None => Err(format!("unbound variable {other}")),
            },
        }
    }

    fn form(&mut self, sc: &mut Scope, items: &[T], tail: bool) -> Printed {
        match (self.name(items[0]), items) {
            (Some("quote"), &[_, x]) => Ok(self.quoted(x)),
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
        let mut steps: Vec<(usize, Operand)> = Vec::with_capacity(pairs.len());
        for pair in pairs {
            let Some(&[name, init]) = self.store.items(pair) else { return Err("let binding".into()) };
            let operand = self.operand(sc, init)?;
            let s = self.store.as_sym(name).ok_or("let name")?;
            steps.push((sc.bind(s), operand));
        }
        let body = self.expr(sc, returned.unwrap_or(body), tail)?;
        sc.vars.truncate(depth);
        Ok(Box::new(move |prog, st, base| {
            for (i, init) in &steps {
                let v = init.get(prog, st, base)?;
                st.stack[base + i] = v;
            }
            body(prog, st, base)
        }))
    }

    fn if_form(&mut self, sc: &mut Scope, c: T, then: T, els: Option<T>, tail: bool) -> Printed {
        let c = self.operand(sc, c)?;
        let then = self.expr(sc, then, tail)?;
        let els = match els {
            Some(e) => self.expr(sc, e, tail)?,
            None => self.quoted(self.store.nil),
        };
        Ok(Box::new(move |prog, st, base| {
            let v = c.get(prog, st, base)?;
            if st.truthy(v) { then(prog, st, base) } else { els(prog, st, base) }
        }))
    }

    fn do_form(&mut self, sc: &mut Scope, forms: &[T], tail: bool) -> Printed {
        let Some((&last, init)) = forms.split_last() else {
            return Ok(self.quoted(self.store.nil));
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
            Err(flow) => match *flow {
                Exit::Abort(v) => Ok(v),
                exit => Err(Box::new(exit)),
            },
            ok => ok,
        }))
    }

    fn shift(&mut self, sc: &mut Scope, k: T, body: T) -> Printed {
        if mentions(self.store, body, k) {
            return Err("a shift that resumes its continuation is not printed yet".into());
        }
        let body = self.expr(sc, body, false)?;
        Ok(Box::new(move |prog, st, base| Err(Box::new(Exit::Abort(body(prog, st, base)?)))))
    }
}

/// The source of a function body, for profiles (empty unless `QUENCH_TRACE=profile`).
fn label(store: &Store, body: T) -> String {
    if !crate::trace::on("profile") {
        return String::new();
    }
    crate::read::print(store, body)
}

/// Whether `t` contains the term `x`.
fn mentions(store: &Store, t: T, x: T) -> bool {
    t == x || store.items(t).is_some_and(|items| items.iter().any(|&i| mentions(store, i, x)))
}

impl Printer<'_> {
    /// The parameter names of `params`, and whether they are variadic: a single symbol names the
    /// list of all the arguments.
    fn params(&self, params: T) -> Result<(Vec<Sym>, bool), String> {
        if let Some(s) = self.store.as_sym(params) {
            return Ok((vec![s], true));
        }
        let names = self.store.items(params).ok_or("fn params")?.iter().map(|&p| self.store.as_sym(p).ok_or_else(|| "fn param".to_string())).collect::<Result<_, _>>()?;
        Ok((names, false))
    }

    /// A function of `params` and `body` over `captured` (slots of the enclosing scope, copied
    /// into the frame after the arguments when the closure is made).
    fn function(&mut self, params: T, body: T, captured: &[Sym]) -> Result<Func, String> {
        let (names, variadic) = self.params(params)?;
        let count = names.len();
        let mut sc = Scope::default();
        for s in names {
            sc.bind(s);
        }
        for &s in captured {
            sc.bind(s);
        }
        let label = label(self.store, body);
        let body = self.expr(&mut sc, body, true)?;
        Ok(Func { params: count, variadic, captures: captured.len(), slots: sc.slots, body, label })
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
        if !func.variadic {
            let (names, _) = self.params(params)?;
            self.lifted.push(Lifted { index, params: names, captured: captured.clone(), body });
        }
        let arity = func.arity();
        self.funcs[index as usize] = Some(func);
        let slots: Vec<usize> = captured.iter().filter_map(|&s| sc.slot(s)).collect();
        Ok(Box::new(move |_, st, base| {
            let values: Box<[Boxed]> = slots.iter().map(|&i| st.stack[base + i]).collect();
            Ok(st.closure(index, arity, values))
        }))
    }

    /// `(head args...)`: a call of a residual function, a kernel row, or a computed value.
    fn app(&mut self, sc: &mut Scope, items: &[T], tail: bool) -> Printed {
        let head = items[0];
        let args = items[1..].iter().map(|&a| self.operand(sc, a)).collect::<Result<Vec<_>, _>>()?;
        let named = self.store.as_sym(head).filter(|&s| sc.slot(s).is_none());
        if let Some(s) = named {
            if let Some(&(params, body)) = self.leaves.get(&s).filter(|_| self.inlining.len() < INLINE_DEPTH && !self.inlining.contains(&s)) {
                self.inlining.push(s);
                let inlined = self.inline(sc, params, body, args, tail);
                self.inlining.pop();
                return inlined;
            }
            if let Some(&f) = self.defs.get(&s) {
                return Ok(call(Target::Func(f), args, tail));
            }
            return self.row(sc, s, items, args);
        }
        let callee = self.expr(sc, head, false)?;
        Ok(call(Target::Computed(callee), args, tail))
    }

    fn row(&mut self, sc: &Scope, s: Sym, items: &[T], args: Vec<Operand>) -> Printed {
        let name = self.store.name(s);
        let word = kernel::lookup(self.store, s).and_then(|p| p.word).ok_or_else(|| format!("no word row for {name}"))?;
        // An argument's value is held while the later arguments are computed: it needs a root
        // on the stack only when a later argument may call a residual function.
        let rooted = items[2..].iter().any(|&a| self.may_call(sc, a));
        Ok(row_node(name, word, args, rooted))
    }

    /// Whether printing `t` may make a residual call, which may collect the heap. A row, a quote,
    /// a variable or a closure is call-free when its parts are; anything else may call.
    fn may_call(&self, sc: &Scope, t: T) -> bool {
        let Some(items) = self.store.items(t) else { return false };
        let Some(&head) = items.first() else { return false };
        match self.store.as_sym(head) {
            Some(s) if self.store.name(s) == "quote" || self.store.name(s) == "fn" => false,
            Some(s) if sc.slot(s).is_none() && !self.defs.contains_key(&s) && !self.leaves.contains_key(&s) && kernel::lookup(self.store, s).and_then(|p| p.word).is_some() => {
                items[1..].iter().any(|&a| self.may_call(sc, a))
            }
            _ => true,
        }
    }
}

/// What a call calls: a residual function, or the value an expression evaluates to.
enum Target {
    Func(u32),
    Computed(Node),
}

/// A call: the callee (a computed one is pushed, so it is a root while the arguments are
/// computed) and the arguments, then the call itself. The stack is back at its height on entry.
fn call(target: Target, args: Vec<Operand>, tail: bool) -> Node {
    Box::new(move |prog, st, base| {
        let mark = st.stack.len();
        let result = call_once(&target, &args, tail, prog, st, base);
        st.stack.truncate(mark);
        result
    })
}

fn call_once(target: &Target, args: &[Operand], tail: bool, prog: &Program, st: &mut State, base: usize) -> Step {
    let callee = match target {
        Target::Computed(node) => {
            let v = node(prog, st, base)?;
            st.stack.push(v);
            Callee::Value(v)
        }
        Target::Func(f) => Callee::Func(*f),
    };
    let start = push_args(prog, st, base, args)?;
    if tail {
        let values: Args = st.stack.drain(start..).collect();
        Err(Box::new(Exit::Tail(callee, values)))
    } else {
        invoke(prog, st, callee, start)
    }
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
