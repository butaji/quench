//! The emitter's state and its building blocks: constants, bindings and their places, and the
//! Rust function each QuenchCode function becomes.
//!
//! Generated code is in administrative normal form: every operand is bound to a fresh local before
//! the operation that reads it, so no expression borrows `vm` while another holds it.

use std::collections::HashMap;

use crate::dev::codegen::tokens::{T, block, call, ident, let_, let_mut, rt, t, value};
use ql::block::{Atom, Blocks, Ref};
use ql::qc::rust_ops::Analysis;

pub type R<T> = Result<T, String>;

/// Where a binding is read from in the function being emitted.
#[derive(Clone, Copy)]
pub enum Place {
    /// A Rust local of this function.
    Local,
    /// Slot `n` of this closure's environment table.
    Env(usize),
}

struct Scope {
    name: String,
    binding: usize,
    /// The function that declared it: `None` for the top level.
    owner: Option<usize>,
}

/// The function being emitted.
pub struct Ctx {
    pub owner: Option<usize>,
    /// For a fixed top-level function: its global name and parameter bindings, so a call to
    /// itself in tail position becomes a jump.
    pub self_fn: Option<(String, Vec<usize>)>,
    pub looped: bool,
    /// The labels of the enclosing `while` loops, innermost last.
    pub loops: Vec<String>,
    /// Whether the function takes varargs (its Rust parameter `va`).
    pub vararg: bool,
    /// The visible `label`s: (name, its state machine's loop label, state variable, state).
    pub labels: Vec<(String, String, String, usize)>,
}

impl Ctx {
    fn new(owner: Option<usize>, vararg: bool) -> Ctx {
        Ctx { owner, self_fn: None, looped: false, loops: Vec::new(), vararg, labels: Vec::new() }
    }
}

/// The marker of a vararg function's last parameter, and the form of its varargs.
pub const VARARGS: &str = "...";

/// A function's parameters without the vararg marker, and whether it was there.
pub fn params_of<'b>(b: &Blocks, params: &'b [Ref]) -> (&'b [Ref], bool) {
    match params.split_last() {
        Some((&s, rest)) if b.sym(s) == Some(VARARGS) => (rest, true),
        _ => (params, false),
    }
}

/// A function expression `(fn params body...)`: its parameters and body.
pub fn as_fn(b: &Blocks, e: Ref) -> Option<(&[Ref], &[Ref])> {
    match b.form(e)? {
        ("fn", [params, body @ ..]) => Some((b.list(*params)?, body)),
        _ => None,
    }
}

/// A `defnative`: its QuenchCode name, function, fixed parameter count and whether it takes varargs.
pub struct Native {
    pub name: String,
    pub lambda: usize,
    pub params: usize,
    pub vararg: bool,
}

pub struct Emit<'f> {
    /// What the QuenchCode analysis proves about the program (`qc/rust-facts.qc`).
    pub facts: &'f Analysis,
    /// The program's source.
    pub src: &'f Blocks,
    /// The ops' Blocks, which operators inline (`defop::native`).
    pub ops: &'f crate::dev::codegen::defop::Program,
    /// Primitive QuenchCode name → its Rust function in `crate::qc::primitives`.
    pub prims: HashMap<String, String>,
    /// The primitives that return all their values (`try-all`), filling the program's results.
    pub multi_prims: std::collections::HashSet<String>,
    pub strings: Vec<Vec<u8>>,
    string_index: HashMap<Vec<u8>, usize>,
    /// Quoted data and wide integers: made once, at install, from their text.
    pub data: Vec<Ref>,
    pub items: Vec<T>,
    /// The names of the program's `defnative`s, and each one's function once emitted.
    pub native_names: Vec<String>,
    pub natives: Vec<Native>,
    /// The inline-cache sites of constant-key field accesses so far.
    pub sites: usize,
    next_binding: usize,
    next_lambda: usize,
    scopes: Vec<Scope>,
    pub ctx: Vec<Ctx>,
    tmp: usize,
}

/// The largest integer a value holds unboxed (value.rs `PAYLOAD_BITS` = 48, signed).
const INT_BITS: u32 = 47;

pub fn fn_name(l: usize) -> String {
    format!("f_{l}")
}

pub fn entry_name(l: usize) -> String {
    format!("l_{l}")
}

fn var(b: usize) -> String {
    format!("v{b}")
}

fn cell(b: usize) -> String {
    format!("c{b}")
}

/// `k.field[i]`.
fn konst(field: &str, i: usize) -> T {
    t().id("k").p(".").id(field).bracket(t().usize(i))
}

impl<'f> Emit<'f> {
    pub fn new(facts: &'f Analysis, src: &'f Blocks, ops: &'f crate::dev::codegen::defop::Program, prims: HashMap<String, String>) -> Emit<'f> {
        Emit {
            facts,
            src,
            ops,
            prims,
            multi_prims: std::collections::HashSet::new(),
            strings: Vec::new(),
            string_index: HashMap::new(),
            data: Vec::new(),
            items: Vec::new(),
            native_names: Vec::new(),
            natives: Vec::new(),
            sites: 0,
            next_binding: 0,
            next_lambda: 0,
            scopes: Vec::new(),
            ctx: vec![Ctx::new(None, false)],
            tmp: 0,
        }
    }

    pub fn fresh(&mut self, prefix: &str) -> String {
        self.tmp += 1;
        format!("{prefix}{}", self.tmp)
    }

    /// Binds each expression to a fresh local: the statements and the locals' names.
    pub fn anf(&mut self, exprs: Vec<T>) -> (T, Vec<T>) {
        let mut stmts = t();
        let mut names = Vec::new();
        for e in exprs {
            let n = self.fresh("t");
            stmts = stmts.add(let_(&n, e));
            names.push(ident(&n));
        }
        (stmts, names)
    }

    pub fn cur(&mut self) -> &mut Ctx {
        self.ctx.last_mut().expect("a function is being emitted")
    }

    pub fn string(&mut self, s: &[u8]) -> T {
        let n = self.strings.len();
        let i = *self.string_index.entry(s.to_vec()).or_insert(n);
        if i == n {
            self.strings.push(s.to_vec());
        }
        konst("s", i)
    }

    /// A constant or quoted datum.
    pub fn atom(&mut self, d: Ref) -> T {
        match self.src.atom(d) {
            Atom::Int(i) if i.unsigned_abs() < 1 << INT_BITS => call(&["Value", "int"], [t().int(i)]),
            Atom::Float(f) => call(&["Value", "float"], [call(&["f64", "from_bits"], [t().lit(proc_macro2::Literal::u64_suffixed(f.to_bits()))])]),
            Atom::Bool(b) => value(if b { "TRUE" } else { "FALSE" }),
            Atom::Nil => value("NIL"),
            Atom::Str(s) | Atom::Sym(s) => self.string(s),
            Atom::Node(_) | Atom::Int(_) => {
                self.data.push(d);
                konst("d", self.data.len() - 1)
            }
        }
    }

    pub fn bound(&self, name: &str) -> bool {
        self.scopes.iter().any(|s| s.name == name)
    }

    fn place_of(&self, b: usize, owner: Option<usize>) -> R<Place> {
        let cur = self.ctx.last().expect("a function").owner;
        if owner == cur {
            return Ok(Place::Local);
        }
        let l = cur.ok_or("qc native: a top-level form captures")?;
        let slot = self.facts.captured(l).iter().position(|&c| c == b).ok_or("qc native: a capture the analysis missed")?;
        Ok(Place::Env(slot + ENV_FIRST))
    }

    /// The binding `name` names here, and its place.
    pub fn lookup(&self, name: &str) -> R<Option<(usize, Place)>> {
        match self.scopes.iter().rev().find(|s| s.name == name) {
            Some(s) => Ok(Some((s.binding, self.place_of(s.binding, s.owner)?))),
            None => Ok(None),
        }
    }

    /// What a closure captures of binding `b`: its cell, or its value.
    pub fn raw(&mut self, b: usize) -> R<T> {
        let s = self.scopes.iter().rev().find(|s| s.binding == b).ok_or("qc native: capture out of scope")?;
        let is_cell = self.facts.cell(b);
        Ok(match self.place_of(b, s.owner)? {
            Place::Local => ident(&if is_cell { cell(b) } else { var(b) }),
            Place::Env(slot) => rt("env", [ident("env"), t().usize(slot)]),
        })
    }

    pub fn read(&mut self, b: usize) -> R<T> {
        let raw = self.raw(b)?;
        if !self.facts.cell(b) {
            return Ok(raw);
        }
        let (stmts, names) = self.anf(vec![raw]);
        Ok(block(stmts, rt("cell_get", names)))
    }

    /// Statements storing `v` (a local's name) into binding `b`.
    pub fn write(&mut self, b: usize, v: T) -> R<T> {
        if !self.facts.cell(b) {
            return Ok(ident(&var(b)).p("=").add(v).p(";"));
        }
        let raw = self.raw(b)?;
        let (stmts, names) = self.anf(vec![raw]);
        Ok(stmts.add(rt("cell_set", names.into_iter().chain([v]))).p(";"))
    }

    /// Declares the next binding as `name`, initialized from the local `init`: its statement.
    pub fn declare(&mut self, name: Ref, init: T) -> T {
        let b = self.next_binding;
        self.next_binding += 1;
        let owner = self.ctx.last().expect("a function").owner;
        if let Some(n) = self.src.sym(name) {
            self.scopes.push(Scope { name: n.to_string(), binding: b, owner });
        }
        if self.facts.cell(b) { let_mut(&cell(b), rt("cell", [init])) } else { let_mut(&var(b), init) }
    }

    pub fn scope_mark(&self) -> usize {
        self.scopes.len()
    }

    pub fn scope_reset(&mut self, mark: usize) {
        self.scopes.truncate(mark);
    }

    /// How many functions have been emitted.
    pub fn functions(&self) -> usize {
        self.next_lambda
    }

    /// The function index the next `function` gets.
    pub fn next_lambda(&self) -> usize {
        self.next_lambda
    }

    /// The binding the next declaration gets.
    pub fn next_binding(&self) -> usize {
        self.next_binding
    }

    /// Statements rebinding parameter `b` to the local `v` (a self tail call).
    pub fn rebind(&self, b: usize, v: T) -> T {
        if self.facts.cell(b) {
            ident(&cell(b)).p("=").add(rt("cell", [v])).p(";")
        } else {
            ident(&var(b)).p("=").add(v).p(";")
        }
    }

    /// Emits a QuenchCode function as Rust: `f_N(vm, k, env, params...)` and its entry
    /// `l_N(vm, k, env, args)`. Returns its index.
    pub fn function(&mut self, global: Option<&str>, params: &[Ref], body: &[Ref]) -> R<usize> {
        let (params, vararg) = params_of(self.src, params);
        let l = self.next_lambda;
        self.next_lambda += 1;
        let mark = self.scope_mark();
        self.ctx.push(Ctx::new(Some(l), vararg));
        let mut prologue = t();
        let mut bindings = Vec::new();
        for &p in params {
            let b = self.next_binding;
            bindings.push(b);
            prologue = prologue.add(self.declare(p, ident(&format!("p{b}"))));
        }
        self.cur().self_fn = global.map(|g| (g.to_string(), bindings.clone()));
        let body = self.body(body, true)?;
        let ctx = self.ctx.pop().expect("pushed above");
        self.scope_reset(mark);
        self.items.push(function_item(l, &bindings, prologue, body, ctx.looped, vararg));
        Ok(l)
    }
}

/// The size (token trees) under which a function is inlined into its callers: a call costs its
/// prologue and epilogue, which a small function's body does not repay (measured: `bench/lua-compile-ir.sh`).
const INLINE_TOKENS: usize = 800;

/// The first environment slot of a captured binding: slot 1 holds the function index.
pub const ENV_FIRST: usize = 2;

/// Attributes on generated functions: their locals and blocks are the program's, not tidied.
pub fn allow() -> T {
    let lints = ["unused_mut", "unused_variables", "unused_assignments", "unused_labels", "unreachable_code", "unused_braces", "unused_parens", "clippy::all"];
    t().p("#").bracket(t().id("allow").paren(t().commas(lints.iter().map(|l| t().path(&l.split("::").collect::<Vec<_>>())))))
}

fn signature(name: &str, params: T) -> T {
    let vm = t().id("vm").p(":").p("&").id("mut").id("Vm");
    let k = t().id("k").p(":").p("&").id("K");
    let env = t().id("env").p(":").id("Value");
    let ret = t().id("Result").p("<").id("Value").p(",").id("Value").p(">");
    allow().id("pub").paren(t().id("super")).id("fn").id(name).paren(vm.p(",").add(k).p(",").add(env).p(",").add(params)).p("->").add(ret)
}

fn function_item(l: usize, bindings: &[usize], prologue: T, body: T, looped: bool, vararg: bool) -> T {
    let va = vararg.then(|| t().id("va").p(":").p("&").bracket(t().id("Value")));
    let params = t().commas(bindings.iter().map(|b| t().id(&format!("p{b}")).p(":").id("Value")).chain(va));
    let ok = call(&["Ok"], [body]);
    let inner = if looped { t().label("top").p(":").id("loop").brace(t().id("return").add(ok).p(";")) } else { ok };
    let body = prologue.add(inner);
    let hint = (body.size() < INLINE_TOKENS).then(|| t().p("#").bracket(t().id("inline").paren(t().id("always"))));
    let direct = hint.unwrap_or_default().add(signature(&fn_name(l), params)).brace(body);
    let va = vararg.then(|| call(&["rt", "varargs"], [ident("a"), t().usize(bindings.len())]));
    let args = (0..bindings.len()).map(rt_arg).chain(va);
    let fwd = call(&[&fn_name(l)], [ident("vm"), ident("k"), ident("env")].into_iter().chain(args));
    let entry = signature(&entry_name(l), t().id("a").p(":").p("&").bracket(t().id("Value"))).brace(fwd);
    direct.add(entry)
}

/// `rt::arg(a, i)`: argument `i` of an entry call, nil past the end.
fn rt_arg(i: usize) -> T {
    call(&["rt", "arg"], [ident("a"), t().usize(i)])
}
