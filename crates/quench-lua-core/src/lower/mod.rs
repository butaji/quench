//! Lowering: a Lua 5.4 AST becomes one quench-core Term. The Term calls the operations of
//! `dsl/lua.qc` (`lua-index`, `lua-call2`, `lua-add`, ...) and builds nothing else of its own,
//! so the Lua semantics live in the DSL and this module only sequences them.
//!
//! * Locals: a plain DSL `let`, unless it must be a one-slot kernel cell (`alloc 1`, read with
//!   `load`, written with `store!`): see `Lowerer::needs_cell`. A plain local that is assigned
//!   is rebound to a new symbol for the rest of its block (see `rebind`), so the partial
//!   evaluator sees each value under its own binding. Globals go through the globals table.
//! * Functions: `(fn (p1 ... pn) body)` with positional parameters, or `(fn args ...)` for a
//!   vararg function (see `func`). A `return` in tail position of the body is the body's value;
//!   one inside a loop escapes with `shift` to the function's reset, which the function gets as
//!   `(lua-unwind (reset body))` only when some return escapes. An error payload is re-escaped.
//! * Loops are tail-recursive DSL functions whose parameters are the outer locals they assign
//!   (see `loops`). `break` escapes with `shift` to the loop's reset, which a loop gets only when
//!   its body has a `break`; `return` inside a loop escapes with `shift` to the function's reset.

mod analysis;
mod call;
mod expr;
mod func;
mod loops;
mod rebind;
mod stmt;

use std::collections::HashSet;
use std::fmt;

use quench_core::term::{Store, T};
use quench_lua_syntax::ast::{Block, Span};

/// A construct this lowering does not handle, or a compile-time error in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerError {
    pub line: u32,
    pub message: String,
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.line, self.message)
    }
}

pub type Lowered<X> = Result<X, LowerError>;

/// A local in scope: its DSL symbol, and whether it is a one-slot cell.
#[derive(Clone, Debug)]
pub(crate) struct Local {
    sym: T,
    cell: bool,
}

/// A loop around the current statement: its state names, and whether a `break` exits it (which
/// needs the loop's reset; see `loops`).
#[derive(Clone, Debug)]
pub(crate) struct LoopCtx {
    names: Vec<String>,
    breaks: bool,
}

/// Per-function state: the symbol bound to `...`, when the function takes varargs, the function's
/// name frame (which of its locals closures capture or redeclare), and whether a `return` escapes
/// to the function's own reset (one lowered as `shift`, rather than as the body's value).
struct FuncCtx {
    vararg: Option<T>,
    frame: analysis::Frame,
    escapes: bool,
}

/// The slot index of a one-slot cell, and the size of a cell.
const CELL_SLOT: i64 = 0;
const CELL_SIZE: i64 = 1;
/// The DSL symbol of the chunk's method-cache cell (see `dsl/lua.qc`, lua-site-index).
const SITES: &str = "%sites";
/// The loop-exit marker a loop's reset returns on a normal exit or a `break`.
const LOOP_DONE: &str = "done";
/// The symbol `shift` binds its continuation to; the lowering never resumes it.
const ESCAPE_K: &str = "%k";

/// Where the statements of a block end.
#[derive(Clone, Copy)]
pub(crate) enum Tail<'a> {
    /// The block value is nil.
    Nil,
    /// A function body: the block value is the function's results, so `return` is that value
    /// and falling off the end is nil.
    Result,
    /// The block value is the state list of the named locals, as they are at the end.
    Yield(&'a [String]),
    /// A loop body: the step recurs (`lp`) with the state of the named locals.
    Recur(T, &'a [String]),
    /// `repeat ... until cond`: the loop exits when `cond` holds, else recurs as `Recur` does.
    Until(&'a quench_lua_syntax::ast::Expr, T, &'a [String]),
}

pub struct Lowerer<'s> {
    pub(crate) store: &'s mut Store,
    /// Every name assigned anywhere in the chunks lowered so far (a superset is safe).
    assigned: HashSet<String>,
    locals: Vec<(String, Local)>,
    /// The number of `obj:name(...)` expressions lowered so far: each has a method-cache entry
    /// in the chunk's cache cell (see `call_site`).
    sites: i64,
    funcs: Vec<FuncCtx>,
    /// The loops around the current statement, innermost last.
    loops: Vec<LoopCtx>,
    fresh_count: usize,
}

/// Lowers the main chunk: sets `arg`, then runs the chunk as a function of its arguments
/// inside a reset. The result is the results list, or an error payload `(lua-error v)`.
pub fn lower_program(store: &mut Store, chunk: &Block, script: &str, args: &[String]) -> Lowered<T> {
    let mut lw = Lowerer::new(store);
    lw.assigned = analysis::assigned_names(chunk);
    let main = lw.function(&[], true, chunk)?;
    let values: Vec<T> = args.iter().map(|a| lw.bytes(a.as_bytes())).collect();
    let arg_list = lw.runtime_list(&values);
    let called = lw.app("lua-apply", &[main, arg_list]);
    let run = lw.app("reset", &[called]);
    let arg_table = lw.arg_table(script, args);
    let globals = lw.atom("lua-globals");
    let arg_key = lw.bytes(b"arg");
    let set_arg = lw.app("lua-setindex", &[globals, arg_key, arg_table]);
    let body = lw.app("do", &[set_arg, run]);
    Ok(lw.with_sites(body))
}

impl<'s> Lowerer<'s> {
    pub(crate) fn new(store: &'s mut Store) -> Self {
        Self {
            store,
            assigned: HashSet::new(),
            locals: Vec::new(),
            sites: 0,
            funcs: Vec::new(),
            loops: Vec::new(),
            fresh_count: 0,
        }
    }

    /// The value of `arg`: `arg[0]` is the script, `arg[1..]` the arguments.
    fn arg_table(&mut self, script: &str, args: &[String]) -> T {
        let t = self.fresh("arg");
        let mut sets = vec![self.rawset(t, 0, script.as_bytes())];
        for (i, a) in args.iter().enumerate() {
            let index = i64::try_from(i).map_or(0, |i| i + 1);
            sets.push(self.rawset(t, index, a.as_bytes()));
        }
        sets.push(t);
        let body = self.app("do", &sets);
        let new_table = self.app("lua-new-table", &[]);
        self.let1(t, new_table, body)
    }

    fn rawset(&mut self, t: T, key: i64, value: &[u8]) -> T {
        let k = self.store.int(key);
        let v = self.store.bytes(value);
        self.app("lua-rawset", &[t, k, v])
    }

    pub(crate) fn atom(&mut self, name: &str) -> T {
        self.store.atom(name)
    }

    pub(crate) fn bytes(&mut self, b: &[u8]) -> T {
        self.store.bytes(b)
    }

    pub(crate) fn int(&mut self, i: i64) -> T {
        self.store.int(i)
    }

    pub(crate) fn app(&mut self, head: &str, items: &[T]) -> T {
        self.store.app(head, items)
    }

    /// A literal list of terms (a piece of code, or a syntax form such as a binding).
    pub(crate) fn list(&mut self, items: &[T]) -> T {
        self.store.list(items)
    }

    /// `(list items...)`: a list value built when the term is evaluated.
    pub(crate) fn runtime_list(&mut self, items: &[T]) -> T {
        self.store.app("list", items)
    }

    pub(crate) fn nil(&self) -> T {
        self.store.nil
    }

    /// `(quote name)`: the symbol itself as a value.
    pub(crate) fn quoted(&mut self, name: &str) -> T {
        let a = self.atom(name);
        self.app("quote", &[a])
    }

    /// `(let ((sym init)) body)`.
    pub(crate) fn let1(&mut self, sym: T, init: T, body: T) -> T {
        let binding = self.list(&[sym, init]);
        let bindings = self.list(&[binding]);
        self.app("let", &[bindings, body])
    }

    /// The method-cache site of a new `obj:name(...)` expression: its number, and the chunk's cache
    /// cell that holds its entries (see `dsl/lua.qc`, lua-site-index).
    pub(crate) fn call_site(&mut self) -> (T, T) {
        let number = self.int(self.sites);
        self.sites += 1;
        let cells = self.atom(SITES);
        (cells, number)
    }

    /// `body` inside the binding of the chunk's cache cell, sized for every site it serves.
    fn with_sites(&mut self, body: T) -> T {
        if self.sites == 0 {
            return body;
        }
        let count = self.int(self.sites);
        let alloc = self.app("lua-site-alloc", &[count]);
        let cells = self.atom(SITES);
        self.let1(cells, alloc, body)
    }

    /// A DSL symbol no Lua name or DSL definition can equal.
    pub(crate) fn fresh(&mut self, base: &str) -> T {
        self.fresh_count += 1;
        let name = format!("%{base}{}", self.fresh_count);
        self.atom(&name)
    }

    /// Declares a Lua local in the current scope; it is a cell when `cell` is set.
    pub(crate) fn declare(&mut self, name: &str, cell: bool) -> Local {
        self.fresh_count += 1;
        let sym = self.atom(&format!("{name}#{}", self.fresh_count));
        let local = Local { sym, cell };
        self.locals.push((name.to_owned(), local.clone()));
        local
    }

    /// Brings a plain (non-cell) local into scope under a DSL symbol already bound.
    pub(crate) fn push_local(&mut self, name: &str, sym: T) {
        self.locals.push((name.to_owned(), Local { sym, cell: false }));
    }

    /// Whether a new local of this name must be a cell: it is assigned, and a closure captures
    /// it or its function declares the name more than once (so a rebinding could be shadowed).
    pub(crate) fn needs_cell(&self, name: &str) -> bool {
        if !self.assigned.contains(name) {
            return false;
        }
        self.funcs.last().is_none_or(|f| {
            f.frame.captured.contains(name) || f.frame.declared.get(name).is_some_and(|&n| n > 1)
        })
    }

    /// Whether a name is in scope as a plain local, whose assignments rebind it.
    pub(crate) fn is_promoted(&self, name: &str) -> bool {
        self.lookup(name).is_some_and(|l| !l.cell)
    }

    /// The DSL symbol holding the current value of a promoted local.
    pub(crate) fn current(&self, name: &str) -> T {
        self.lookup(name).map_or_else(|| self.nil(), |l| l.sym)
    }

    pub(crate) fn lookup(&self, name: &str) -> Option<Local> {
        self.locals.iter().rev().find(|(n, _)| n == name).map(|(_, l)| l.clone())
    }

    /// The term reading a local.
    pub(crate) fn read_local(&mut self, local: &Local) -> T {
        if local.cell {
            let slot = self.int(CELL_SLOT);
            self.app("load", &[local.sym, slot])
        } else {
            local.sym
        }
    }

    /// The term binding `local` to `init` around `body`: a cell is allocated and written.
    pub(crate) fn bind(&mut self, local: &Local, init: T, body: T) -> T {
        if !local.cell {
            return self.let1(local.sym, init, body);
        }
        let size = self.int(CELL_SIZE);
        let alloc = self.app("alloc", &[size]);
        let slot = self.int(CELL_SLOT);
        let set = self.app("store!", &[local.sym, slot, init]);
        let seq = self.app("do", &[set, body]);
        self.let1(local.sym, alloc, seq)
    }

    /// The term assigning `value` to a local cell.
    pub(crate) fn write_local(&mut self, local: &Local, value: T) -> Lowered<T> {
        if !local.cell {
            return Err(LowerError { line: 0, message: "internal: assignment to a non-cell local".into() });
        }
        let slot = self.int(CELL_SLOT);
        Ok(self.app("store!", &[local.sym, slot, value]))
    }

    pub(crate) fn scope_mark(&self) -> usize {
        self.locals.len()
    }

    pub(crate) fn scope_truncate(&mut self, mark: usize) {
        self.locals.truncate(mark);
    }

    pub(crate) fn err<X>(&self, span: Span, message: impl Into<String>) -> Lowered<X> {
        Err(LowerError { line: span.line, message: message.into() })
    }

    pub(crate) fn escape_k(&mut self) -> T {
        self.atom(ESCAPE_K)
    }

    pub(crate) fn loop_done(&mut self) -> T {
        self.quoted(LOOP_DONE)
    }
}
