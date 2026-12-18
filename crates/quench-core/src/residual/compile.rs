//! Printing a residual term onto words: every expression becomes a [`Node`] over frame slots.
//!
//! The residual is `(do (define f (fn params body)) ... main)`. Variables resolve to slots at
//! print time; quoted constants become words once; kernel rows are called through their word
//! body; residual functions are called by index; a lifted `fn` captures the slots its body
//! names. A call in tail position becomes a [`Exit::Tail`] for the caller's trampoline.

use rustc_hash::FxHashMap;

use crate::cost::residual::entry_cost;
use crate::heap::Heap;
use crate::kernel;
use crate::residual::call::{Target, bind_args, call};
use crate::residual::exec::{Exit, Func, Native, Node, Operand, Program};
use crate::residual::regs;
use crate::residual::seed::{self, Library};
use crate::residual::row::row_node;
use crate::trace;
use crate::repr::word::Boxed;
use crate::term::{NodeRef, Store, Sym, T};

/// The slots one function's code names: its variables (innermost last) and the frame's size.
/// A variable's slot is the one above the innermost live variable's, so a slot whose binding has
/// left scope is reused by a later binding: the frame holds the most variables live at once, and
/// every read of a slot follows the write that bound it.
#[derive(Default)]
struct Scope {
    vars: Vec<(Sym, usize)>,
    /// The frame's size: one more than the highest slot bound.
    slots: usize,
}

impl Scope {
    fn slot(&self, s: Sym) -> Option<usize> {
        self.vars.iter().rev().find(|&&(v, _)| v == s).map(|&(_, i)| i)
    }

    fn bind(&mut self, s: Sym) -> usize {
        let i = self.vars.last().map_or(0, |&(_, top)| top + 1);
        self.slots = self.slots.max(i + 1);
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
    /// Whether functions are also printed as register code (the default; `QUENCH_DEV=closures`
    /// turns it off).
    regs: bool,
    /// The index of every lifted `fn` printed, for the register code that makes its closure.
    lifts: regs::Lifts,
}

/// A lifted `fn`: its function index, its parameter names, the names it captures (its frame's
/// slots after the parameters), and its body.
pub struct Lifted {
    pub index: u32,
    pub params: Vec<Sym>,
    pub captured: Vec<Sym>,
    pub body: T,
}

/// The deepest nest of leaves printed inline into one another.
const INLINE_DEPTH: usize = 6;

type Printed = Result<Node, String>;

/// Prints the residual program `t` (constants go into `heap`).
/// With `jit`, the admitted definitions also run as machine code (`residual::native`).
pub fn compile_program(store: &Store, heap: &mut Heap, t: T, jit: bool, leaves: Leaves) -> Result<Program, String> {
    compile_program_with(store, heap, t, jit, leaves, register_default(jit))
}

/// Whether functions print as register code by default: never with `jit` (native code replaces a
/// function's printed body, which register code would bypass), and not under `QUENCH_DEV=closures`.
#[must_use]
pub fn register_default(jit: bool) -> bool {
    !jit && !trace::dev("closures")
}

/// As [`compile_program`], with the register code of functions switched by `regs` (off under `QUENCH_DEV=closures`).
pub fn compile_program_with(store: &Store, heap: &mut Heap, t: T, jit: bool, leaves: Leaves, regs: bool) -> Result<Program, String> {
    compile_program_seeded(store, heap, t, jit, leaves, regs, None)
}

/// As [`compile_program_with`], with the library's compiled form `seed` (`seed::Library`) restored
/// first: its functions keep their library indices, and a definition of the program with a library
/// name takes that index.
pub fn compile_program_seeded(store: &Store, heap: &mut Heap, t: T, jit: bool, leaves: Leaves, regs: bool, seed: Option<&Library>) -> Result<Program, String> {
    let forms = match store.items(t) {
        Some([head, rest @ ..]) if store.is(*head, "do") => rest.to_vec(),
        _ => vec![t],
    };
    let (main, defs) = forms.split_last().ok_or("empty residual")?;
    let mut p = Printer { store, heap, defs: FxHashMap::default(), leaves: FxHashMap::default(), inlining: Vec::new(), funcs: Vec::new(), constants: Vec::new(), lifted: Vec::new(), regs, lifts: regs::Lifts::default() };
    if let Some(lib) = seed {
        p.seed(lib, leaves)?;
    }
    p.definitions(defs, leaves)?;
    let main_index = p.main(*main)?;
    let native = crate::residual::attach_native(jit, store, defs, &p.defs, &mut p.funcs, &mut *p.heap, &mut p.constants, &p.lifted)?;
    p.program(main_index, native)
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
            NodeRef::Sym(s) => match sc.slot(s) {
                Some(i) => Ok(Operand::Slot(i)),
                None => self.expr(sc, e, false).map(Operand::Node),
            },
            NodeRef::List(items) => match items {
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
            let index = match self.defs.get(&name) {
                Some(&index) => index,
                None => self.reserve(),
            };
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
            let func = self.definition(f, index)?;
            self.funcs[index as usize] = Some(func);
        }
        Ok(())
    }

    /// Records `(define name (fn params body))` as a leaf when its body is small and makes no
    /// closure or continuation: such a call is printed inline.
    fn note_leaf(&mut self, name: Sym, f: T) {
        if let Some(leaf) = seed::leaf_of(self.store, f) {
            self.leaves.insert(name, leaf);
        }
    }

    /// The library's functions, restored: their indices, their names and (when inlining) leaves.
    fn seed(&mut self, lib: &Library, leaves: Leaves) -> Result<(), String> {
        self.funcs = seed::restore(self.store, &mut *self.heap, &mut self.constants, lib)?;
        for (i, &name) in lib.names.iter().enumerate() {
            self.defs.insert(name, u32::try_from(i).map_err(|_| "library size")?);
        }
        if leaves == Leaves::Inline {
            self.leaves.extend(lib.leaves.iter().map(|&(name, params, body)| (name, (params, body))));
        }
        Ok(())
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
        // An argument that runs as a node was printed before the parameters were bound, so its
        // own lets may use the parameters' slots: such arguments are all computed before any is stored.
        let staged = args.iter().any(|a| matches!(a, Operand::Node(_)));
        Ok(Box::new(move |prog, st, base| {
            bind_args(prog, st, base, &slots, &args, staged)?;
            body(prog, st, base)
        }))
    }

    /// The residual's main expression, printed as the last function.
    fn main(&mut self, main: T) -> Result<u32, String> {
        let index = self.reserve();
        let mut scope = Scope::default();
        let body = self.expr(&mut scope, main, true)?;
        let regs = self.register_code(None, &[], main);
        let slots = regs.as_ref().map_or(scope.slots, |c| c.slots);
        let entry = entry_cost(self.store, main);
        self.funcs[index as usize] = Some(Func { params: 0, variadic: false, captures: 0, slots, body, label: "main".into(), regs, entry });
        Ok(index)
    }

    /// The printed functions as a program, with its constants and its native pass.
    fn program(self, main: u32, native: Native) -> Result<Program, String> {
        let funcs: Vec<Func> = self.funcs.into_iter().map(|f| f.ok_or("unprinted function")).collect::<Result<_, _>>()?;
        if trace::on("residual") {
            let coded = funcs.iter().filter(|f| f.regs.is_some()).count();
            eprintln!("register code: {coded} functions, {} closures", funcs.len() - coded);
        }
        Ok(Program { funcs, main, constants: self.constants, native })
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
            NodeRef::Sym(s) => self.var(sc, s, e),
            NodeRef::List(items) if !items.is_empty() => {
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

/// Whether `t` uses the continuation `x`: not inside a quote, nor under a `shift` that binds `x`
/// again (the partial evaluator's `pe-resumes?` reads it the same way).
pub(crate) fn mentions(store: &Store, t: T, x: T) -> bool {
    if t == x {
        return true;
    }
    let Some(items) = store.items(t) else { return false };
    match items.first() {
        Some(&h) if store.is(h, "quote") => false,
        Some(&h) if store.is(h, "shift") && items.get(1) == Some(&x) => false,
        _ => items.iter().any(|&i| mentions(store, i, x)),
    }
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
    fn function(&mut self, params: T, body: T, captured: &[Sym], me: Option<u32>) -> Result<Func, String> {
        let (names, variadic) = self.params(params)?;
        let count = names.len();
        let bound: Vec<Sym> = names.into_iter().chain(captured.iter().copied()).collect();
        let mut sc = Scope::default();
        for &s in &bound {
            sc.bind(s);
        }
        let label = label(self.store, body);
        let entry = entry_cost(self.store, body);
        let printed = self.expr(&mut sc, body, true)?;
        let me = me.filter(|_| !variadic).map(|i| (i, count));
        let regs = self.register_code(me, &bound, body);
        let slots = regs.as_ref().map_or(sc.slots, |c| c.slots);
        Ok(Func { params: count, variadic, captures: captured.len(), slots, body: printed, label, regs, entry })
    }

    /// The register code of a function over `bound` (its parameters, then its captures), when
    /// the printer runs register code and every form of `body` is covered.
    fn register_code(&mut self, me: Option<(u32, usize)>, bound: &[Sym], body: T) -> Option<regs::Code> {
        if !self.regs {
            return None;
        }
        let links = regs::Links { store: self.store, defs: &self.defs, lifts: &self.lifts };
        regs::compile(&mut *self.heap, &mut self.constants, links, me, bound, body).ok()
    }

    fn definition(&mut self, f: T, index: u32) -> Result<Func, String> {
        let Some(&[head, params, body]) = self.store.items(f) else { return Err("definition is not a fn".into()) };
        if !self.store.is(head, "fn") {
            return Err("definition is not a fn".into());
        }
        self.function(params, body, &[], Some(index))
    }

    /// A lifted closure: captures every enclosing variable its body names.
    fn closure(&mut self, sc: &Scope, params: T, body: T) -> Printed {
        let mut captured = Vec::new();
        free_vars(self.store, body, &|s| sc.slot(s).is_some(), &mut captured);
        let index = self.reserve();
        let func = self.function(params, body, &captured, None)?;
        self.lifts.insert((params, body, captured.clone()), index);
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
        let mut args = Vec::with_capacity(items.len() - 1);
        for &a in &items[1..] {
            args.push(self.operand(sc, a)?);
        }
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
        let rooted = items.get(2..).unwrap_or_default().iter().any(|&a| self.may_call(sc, a));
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

/// The variables that `t` names and `in_scope` accepts, in first-use order.
pub(super) fn free_vars(store: &Store, t: T, in_scope: &dyn Fn(Sym) -> bool, out: &mut Vec<Sym>) {
    match store.node(t) {
        NodeRef::Sym(s) if in_scope(s) && !out.contains(&s) => out.push(s),
        NodeRef::List(items) if !(items.first().is_some_and(|&h| store.is(h, "quote"))) => {
            for &i in items.iter() {
                free_vars(store, i, in_scope, out);
            }
        }
        _ => {}
    }
}
