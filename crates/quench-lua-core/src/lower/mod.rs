//! Lowering: a Lua 5.4 AST becomes one quench-core Term. The Term calls the operations of
//! `dsl/lua.qc` (`lua-index`, `lua-call`, `lua-add`, ...) and builds nothing else of its own,
//! so the Lua semantics live in the DSL and this module only sequences them.
//!
//! * Locals: a name that is never assigned anywhere in the chunk is a plain DSL `let`. Any
//!   other local is a one-slot kernel cell (`alloc 1`, read with `load`, written with
//!   `store!`), so closures share it. Globals go through the globals table.
//! * Functions: `(fn (args) (lua-unwind (reset body)))`. The argument list is one value; the
//!   body's `return` is `shift` to that reset, and an error payload is re-escaped.
//! * Loops are tail-recursive DSL functions (see `loops`). `break` and `return` escape with
//!   `shift`; each loop's reset passes a non-`done` value on to the enclosing reset.

mod analysis;
mod call;
mod expr;
mod func;
mod loops;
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

/// Per-function state: the symbol bound to `...`, when the function takes varargs.
struct FuncCtx {
    vararg: Option<T>,
}

/// The slot index of a one-slot cell, and the size of a cell.
const CELL_SLOT: i64 = 0;
const CELL_SIZE: i64 = 1;
/// The loop-exit marker a loop's reset returns on a normal exit or a `break`.
const LOOP_DONE: &str = "done";
/// The symbol `shift` binds its continuation to; the lowering never resumes it.
const ESCAPE_K: &str = "%k";

/// Where the statements of a block end.
#[derive(Clone, Copy)]
pub(crate) enum Tail<'a> {
    /// The block value is nil.
    Nil,
    /// `repeat ... until cond`: the loop exits when `cond` holds, else calls the loop (`lp`).
    Until(&'a quench_lua_syntax::ast::Expr, T),
}

pub struct Lowerer<'s> {
    pub(crate) store: &'s mut Store,
    /// Every name assigned anywhere in the chunks lowered so far (a superset is safe).
    assigned: HashSet<String>,
    locals: Vec<(String, Local)>,
    funcs: Vec<FuncCtx>,
    loop_depth: usize,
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
    let called = lw.app("lua-call", &[main, arg_list]);
    let run = lw.app("reset", &[called]);
    let arg_table = lw.arg_table(script, args);
    let globals = lw.atom("lua-globals");
    let arg_key = lw.bytes(b"arg");
    let set_arg = lw.app("lua-setindex", &[globals, arg_key, arg_table]);
    Ok(lw.app("do", &[set_arg, run]))
}

impl<'s> Lowerer<'s> {
    pub(crate) fn new(store: &'s mut Store) -> Self {
        Self {
            store,
            assigned: HashSet::new(),
            locals: Vec::new(),
            funcs: Vec::new(),
            loop_depth: 0,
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

    /// Whether a Lua name is assigned anywhere, so its locals are cells.
    pub(crate) fn is_assigned(&self, name: &str) -> bool {
        self.assigned.contains(name)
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

    pub(crate) fn loop_depth(&self) -> usize {
        self.loop_depth
    }

    pub(crate) fn set_loop_depth(&mut self, depth: usize) {
        self.loop_depth = depth;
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
