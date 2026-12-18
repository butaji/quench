//! The kernel: the only code outside the DSL (decision 18).
//!
//! Each primitive is a row of data: its name, arity, effects and result type, and the Rust
//! that performs it. The partial evaluator reads the effects to decide what folds (a `pure`
//! primitive with known arguments runs at specialization time); nothing else about a
//! primitive is special. Groups: words, memory, terms, facts, rules, and the printer hook.
//! Continuation capture and resume are the `reset`/`shift` forms of `eval`.
//!
//! A row body is written once. Rows that compute values are generic over `Domain` and run in
//! both worlds (`Prim::run` on terms, `Prim::word` on words); the fact rows (`fact_rows.rs`) are
//! among them. Rules, globals, printers and the retirement of dependents stay term-only
//! (`kernel/term_rows.rs`) and have no word row.

// The machine half of the kernel: what printed (residual) code runs on. One frame and one
// calling convention for every printer, the entry cells blocks are entered through, the
// delimited continuations `reset`/`shift` print to, and the per-block cost rule.
pub mod abi;
pub mod cells;
pub mod cont;
pub mod cost;
pub mod frame;
pub mod prim_costs;
pub mod print;
pub mod run;
mod term_rows;

pub use abi::{BlockId, Code, Exit, Next, Word};
pub use cells::{Cells, Dep, EntryCell};
pub use cont::{Cont, Stacks, capture, delimit, resume, undelimit};
pub use cost::{Decision, Ledger};
pub use frame::Frame;
pub use print::{Base, Built, Cost, Depth, Ladder};
pub use run::{Executor, Run};

use crate::cost::{price_slot, row_shape, RowShape};
use crate::fact::Facts;
use crate::fact_rows;
use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::rule::Rules;
use crate::rows;
use crate::term::{Store, Sym, T};
use crate::words;
use term_rows as tr;

/// What a primitive may do besides computing its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Pure,
    Alloc,
    Read,
    Write,
    Fact,
    Emit,
}

/// A fault, carrying the offending value of its world (terms by default).
#[derive(Debug, PartialEq, Eq)]
pub enum Fault<V = T> {
    Type(&'static str, V),
    Arity(&'static str),
    Unbound(V),
    NotCallable(V),
    Bounds(V),
    Syntax(V),
    NoReset,
    /// Raised by the DSL with `fail!`.
    User(V),
}

impl<V> Fault<V> {
    /// The same fault over another world's values.
    pub fn map<W>(self, mut f: impl FnMut(V) -> W) -> Fault<W> {
        match self {
            Self::Type(kind, v) => Fault::Type(kind, f(v)),
            Self::Arity(name) => Fault::Arity(name),
            Self::Unbound(v) => Fault::Unbound(f(v)),
            Self::NotCallable(v) => Fault::NotCallable(f(v)),
            Self::Bounds(v) => Fault::Bounds(f(v)),
            Self::Syntax(v) => Fault::Syntax(f(v)),
            Self::NoReset => Fault::NoReset,
            Self::User(v) => Fault::User(f(v)),
        }
    }
}

/// The kernel state every primitive and `eval` work on.
#[derive(Default)]
pub struct Machine {
    pub store: Store,
    pub facts: Facts,
    pub rules: Rules,
    /// Allocated cells: an address is an index; a cell holds words (terms here, words in the
    /// residual: representation is a fact of the residual, decision 6).
    pub heap: Vec<Vec<T>>,
    /// Which cells of `heap` are allocated, and the free slots (`term::CellLiveness`).
    pub cells: crate::term::CellLiveness,
    pub globals: rustc_hash::FxHashMap<Sym, T>,
    /// The run's input: a list of byte strings the host gives the program. Set per run (never
    /// stored in an image), read by the `run-input` row.
    pub input: Option<T>,
    /// What printer rules emitted, in order: `(printer term)`.
    pub emitted: Vec<(T, T)>,
    /// The program's standard output.
    pub out: Vec<u8>,
    /// Terms the caller holds across an evaluation: roots of its collections (`eval::eval`).
    pub pinned: Vec<T>,
    /// The library artifact (`pipeline::library`) this machine was booted with, if any.
    pub library: Option<T>,
    /// Where the library's compiled forms (register code, partial evaluator, words) start in the
    /// image the machine was booted from, when it holds them. They are decoded by a run that uses
    /// them (`pipeline::library::plan`), not at boot.
    pub library_forms: Option<usize>,
    /// What the runs of this machine leave to the process (`pipeline::Teardown`).
    pub teardown: crate::pipeline::Teardown,
    /// What each symbol resolves to when read as a name, indexed by `Sym` (see `eval::slot`).
    pub slots: Vec<SymSlot>,
    /// The head symbols of the terms `eval` builds, interned at the first entry to `eval`.
    pub heads: Option<Heads>,
}

/// The head symbols of the terms the evaluator builds, interned once per entry to `eval`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heads {
    pub closure: Sym,
    pub do_form: Sym,
    pub let_form: Sym,
    pub cont: Sym,
    pub prim: Sym,
    pub k_if: Sym,
    pub k_seq: Sym,
    pub k_let: Sym,
    pub k_define: Sym,
    pub k_reset: Sym,
    pub k_args: Sym,
}

impl Heads {
    pub fn intern(store: &mut Store) -> Self {
        Self {
            closure: store.sym("closure"),
            do_form: store.sym("do"),
            let_form: store.sym("let"),
            cont: store.sym("cont"),
            prim: store.sym("prim"),
            k_if: store.sym("k-if"),
            k_seq: store.sym("k-seq"),
            k_let: store.sym("k-let"),
            k_define: store.sym("k-define"),
            k_reset: store.sym("k-reset"),
            k_args: store.sym("k-args"),
        }
    }
}

/// The special forms of the evaluator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Quote,
    If,
    Fn,
    Let,
    Do,
    Define,
    Reset,
    Shift,
}

impl Form {
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "quote" => Self::Quote,
            "if" => Self::If,
            "fn" => Self::Fn,
            "let" => Self::Let,
            "do" => Self::Do,
            "define" => Self::Define,
            "reset" => Self::Reset,
            "shift" => Self::Shift,
            _ => return None,
        })
    }
}

/// The heads of callable values: `(prim name)`, `(closure ...)`, `(cont ...)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callee {
    Prim,
    Closure,
    Cont,
}

impl Callee {
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "prim" => Self::Prim,
            "closure" => Self::Closure,
            "cont" => Self::Cont,
            _ => return None,
        })
    }
}

/// What a symbol read as a name resolves to, decided once per symbol.
#[derive(Clone, Copy)]
pub enum SymSlot {
    Unknown,
    Unbound,
    /// `true` and `false` evaluate to themselves.
    Literal,
    /// A special form, named as the head of an application.
    Form(Form),
    /// A callable head.
    Callee(Callee),
    /// `eval`, the primitive whose call evaluates its argument; its `(prim eval)` term, once read.
    Eval(Option<T>),
    /// A kernel row, with its `(prim name)` term, once read.
    Prim { row: &'static Prim, term: Option<T> },
}

impl Machine {
    /// Every term the machine keeps outside the store (see `eval::gc_roots`).
    pub fn roots(&self, out: &mut Vec<T>) {
        out.extend(self.globals.values().copied());
        for &(printer, term) in &self.emitted {
            out.extend([printer, term]);
        }
        out.extend_from_slice(&self.pinned);
        out.extend(self.input);
        out.extend(self.library);
        self.facts.roots(out);
        self.rules.roots(out);
        out.extend(self.slots.iter().filter_map(|slot| match *slot {
            SymSlot::Eval(term) | SymSlot::Prim { term, .. } => term,
            SymSlot::Unknown | SymSlot::Unbound | SymSlot::Literal | SymSlot::Form(_) | SymSlot::Callee(_) => None,
        }));
    }
}

/// A row on terms.
pub type PrimFn = fn(&mut Machine, &[T]) -> Result<T, Fault>;

/// A row on words.
pub type WordFn = fn(&mut Heap, &[Boxed]) -> Result<Boxed, Fault<Boxed>>;

pub struct Prim {
    pub name: &'static str,
    /// `None` for variadic.
    pub arity: Option<usize>,
    pub effect: Effect,
    /// The result's type fact, in the `type` lattice.
    pub result: &'static str,
    /// The row on terms (used by `eval`).
    pub run: PrimFn,
    /// The row on words; `None` when the row only makes sense on terms.
    pub word: Option<WordFn>,
    /// The row's slot in the price table (`kernel::prim_costs`), resolved at compile time.
    pub slot: u16,
    /// The row's structure, derived from its effect and result (`cost::row_shape`).
    pub shape: RowShape,
}

/// A row both worlds run: `$m::$f` is generic over `Domain`, instantiated for terms and words.
macro_rules! shared {
    ($name:literal, $arity:expr, $effect:expr, $result:literal, $m:ident::$f:ident) => {
        Prim {
            name: $name,
            arity: $arity,
            effect: $effect,
            result: $result,
            run: $m::$f::<Machine>,
            word: Some($m::$f::<Heap>),
            slot: price_slot($name),
            shape: row_shape($effect, $result),
        }
    };
}

/// A row on terms only.
macro_rules! term_only {
    ($name:literal, $arity:expr, $effect:expr, $result:literal, $run:expr) => {
        Prim {
            name: $name,
            arity: $arity,
            effect: $effect,
            result: $result,
            run: $run,
            word: None,
            slot: price_slot($name),
            shape: row_shape($effect, $result),
        }
    };
}

use Effect::{Alloc, Emit, Fact as Facty, Pure, Read, Write};

/// The kernel table.
pub static PRIMS: &[Prim] = &[
    shared!("+", Some(2), Pure, "num", rows::add),
    shared!("-", Some(2), Pure, "num", rows::sub),
    shared!("*", Some(2), Pure, "num", rows::mul),
    shared!("/", Some(2), Pure, "num", rows::div),
    shared!("rem", Some(2), Pure, "int", rows::rem),
    shared!("band", Some(2), Pure, "int", rows::band),
    shared!("bor", Some(2), Pure, "int", rows::bor),
    shared!("bxor", Some(2), Pure, "int", rows::bxor),
    shared!("shl", Some(2), Pure, "int", rows::shl),
    shared!("shr", Some(2), Pure, "int", rows::shr),
    shared!("<", Some(2), Pure, "bool", rows::lt),
    shared!("<=", Some(2), Pure, "bool", rows::le),
    shared!("eq", Some(2), Pure, "bool", rows::equal),
    shared!("int?", Some(1), Pure, "bool", rows::is_int),
    shared!("f64?", Some(1), Pure, "bool", rows::is_f64),
    shared!("sym?", Some(1), Pure, "bool", rows::is_sym),
    shared!("list?", Some(1), Pure, "bool", rows::is_list),
    shared!("fn?", Some(1), Pure, "bool", rows::is_fn),
    shared!("fn-arity", Some(1), Pure, "int", rows::fn_arity),
    shared!("list", None, Pure, "list", rows::list),
    shared!("len", Some(1), Pure, "int", rows::len),
    shared!("item", Some(2), Pure, "any", rows::item),
    shared!("slice", Some(3), Pure, "list", rows::slice),
    shared!("concat", Some(2), Pure, "list", rows::concat),
    shared!("alloc", Some(1), Alloc, "int", rows::alloc),
    shared!("load", Some(2), Read, "any", rows::load),
    shared!("store!", Some(3), Write, "any", rows::store_cell),
    shared!("cell-len", Some(1), Read, "int", rows::cell_len),
    shared!("cell->list", Some(3), Read, "list", rows::cell_list),
    shared!("term-id", Some(1), Pure, "int", rows::term_id),
    shared!("hash-find", Some(2), Read, "int", rows::hash_find),
    shared!("table-get", Some(2), Read, "any", rows::table_get),
    shared!("table-set", Some(3), Write, "any", rows::table_set),
    shared!("site-get", Some(4), Read, "any", rows::site_get),
    shared!("global", Some(1), Read, "list", rows::global),
    shared!("run-input", Some(0), Read, "list", rows::run_input),
    shared!("try-prim", Some(2), Pure, "list", rows::try_prim),
    shared!("join", Some(3), Pure, "any", fact_rows::join),
    shared!("leq", Some(3), Pure, "bool", fact_rows::leq),
    shared!("fact", Some(2), Read, "any", fact_rows::fact),
    shared!("assert!", Some(3), Facty, "any", fact_rows::assert_fact),
    term_only!("depend!", Some(3), Facty, "any", tr::depend),
    term_only!("retire!", Some(1), Facty, "any", tr::retire),
    term_only!("retired?", Some(1), Read, "bool", tr::retired),
    term_only!("lattice!", Some(3), Facty, "any", tr::lattice),
    term_only!("rule!", Some(1), Facty, "any", tr::rule),
    term_only!("rewrite", Some(2), Pure, "any", tr::rewrite),
    term_only!("emit!", Some(2), Emit, "any", tr::emit),
    shared!("out!", Some(1), Emit, "bytes", words::out),
    shared!("fail!", Some(1), Emit, "any", rows::fail),
    shared!("prim-info", Some(1), Pure, "list", rows::prim_info),
    shared!("prim-cost", Some(1), Pure, "list", rows::prim_cost),
    shared!("row-units", Some(1), Pure, "int", rows::row_units),
    shared!("call-units", Some(0), Pure, "int", rows::call_units),
    shared!("bytes?", Some(1), Pure, "bool", words::is_bytes),
    shared!("bytes-len", Some(1), Pure, "int", words::byte_len),
    shared!("byte-at", Some(2), Pure, "int", words::byte_at),
    shared!("byte->bytes", Some(1), Pure, "bytes", words::from_byte),
    shared!("bytes-concat", Some(2), Pure, "bytes", words::bytes_concat),
    shared!("bytes-slice", Some(3), Pure, "bytes", words::bytes_slice),
    shared!("bytes<", Some(2), Pure, "bool", words::less),
    shared!("num->bytes", Some(1), Pure, "bytes", words::num_to_bytes),
    shared!("bytes->num", Some(1), Pure, "num", words::bytes_to_num),
    shared!("sym->bytes", Some(1), Pure, "bytes", words::sym_to_bytes),
    shared!("bytes->sym", Some(1), Pure, "sym", words::bytes_to_sym),
    shared!("f64", Some(1), Pure, "f64", words::to_f64),
    shared!("int", Some(1), Pure, "int", words::to_int),
    shared!("floor", Some(1), Pure, "f64", words::floor),
    shared!("sqrt", Some(1), Pure, "f64", words::sqrt),
    shared!("pow", Some(2), Pure, "f64", words::pow),
    shared!("sin", Some(1), Pure, "f64", words::sin),
    shared!("cos", Some(1), Pure, "f64", words::cos),
    shared!("f64-fixed", Some(2), Pure, "bytes", words::fixed),
    shared!("f64-exp", Some(2), Pure, "bytes", words::exp_form),
];

/// The DSL reference body of the row `name`, when it has one: a global of the same meaning
/// (`dsl/prelude.qc`), which the partial evaluator unfolds over a fresh cell so that its loads fold.
#[must_use]
pub fn reference_of(name: &str) -> Option<&'static str> {
    REFERENCES.iter().find(|(row, _)| *row == name).map(|&(_, reference)| reference)
}

const REFERENCES: &[(&str, &str)] = &[
    ("hash-find", "hash-find-ref"),
    ("table-get", "table-get-ref"),
    ("table-set", "table-set-ref"),

    ("site-get", "site-get-ref"),
];

/// The primitive named `s`.
#[must_use]
pub fn lookup(store: &Store, s: Sym) -> Option<&'static Prim> {
    lookup_name(store.name(s))
}

/// The primitive named `name`: the world-independent half of a lookup by name.
#[must_use]
pub fn lookup_name(name: &str) -> Option<&'static Prim> {
    static INDEX: std::sync::OnceLock<rustc_hash::FxHashMap<&'static str, &'static Prim>> = std::sync::OnceLock::new();
    let index = INDEX.get_or_init(|| {
        let mut index = rustc_hash::FxHashMap::default();
        for p in PRIMS {
            index.entry(p.name).or_insert(p);
        }
        index
    });
    index.get(name).copied()
}

/// Calls `p` on terms after checking its arity.
pub fn call(m: &mut Machine, p: &Prim, args: &[T]) -> Result<T, Fault> {
    if p.arity.is_some_and(|n| n != args.len()) {
        return Err(Fault::Arity(p.name));
    }
    (p.run)(m, args)
}

/// Calls `p` on words after checking its arity; `None` when `p` has no word row.
pub fn call_word(h: &mut Heap, p: &Prim, args: &[Boxed]) -> Option<Result<Boxed, Fault<Boxed>>> {
    let run = p.word?;
    if p.arity.is_some_and(|n| n != args.len()) {
        return Some(Err(Fault::Arity(p.name)));
    }
    Some(run(h, args))
}
