//! Domain: a world of values. Kernel rows are written once, as functions over `D: Domain`, and
//! run in two worlds: terms (`Machine`, the reference evaluator) and words (`Heap`, residual
//! data). A row builds and takes apart values only through this trait, so it never names a
//! representation.
//!
//! Equality is `eq`, and `hash` is a function of the content, equal in every world. Terms are
//! hash-consed, so `eq` is `==` there; a heap interns byte strings, symbols and big integers,
//! and compares tuples structurally.

use std::fmt::Debug;
use std::hash::Hash;

use crate::kernel::{self, Fault, Machine, Prim};
use crate::term::NodeRef;
use crate::term::T;

/// What a row returns: its value, or the fault it raised, both in the world's values.
pub type Outcome<V> = Result<V, Fault<V>>;

/// The arity of a function that takes its arguments as one list (`fn-arity` answers it).
pub const VARIADIC: i64 = -1;

pub trait Domain {
    /// A value: cheap to copy, and equal exactly when structurally equal.
    type Value: Copy + Eq + Hash + Debug;

    // Numbers. An integer is exact over `i64`; a double is its bits (a world may canonicalize NaN).
    fn int(&mut self, i: i64) -> Self::Value;
    fn as_int(&self, v: Self::Value) -> Option<i64>;
    fn f64(&mut self, x: f64) -> Self::Value;
    /// Doubles only: integers are read by `as_int`.
    fn as_f64(&self, v: Self::Value) -> Option<f64>;

    /// An integer or a double, as a double.
    fn num(&self, v: Self::Value) -> Option<f64> {
        self.as_int(v).map(|i| i as f64).or_else(|| self.as_f64(v))
    }

    // Symbols. The DSL's booleans are the symbols `true` and `false`.
    fn sym(&mut self, name: &str) -> Self::Value;
    fn truth(&mut self, b: bool) -> Self::Value {
        self.sym(if b { "true" } else { "false" })
    }
    fn is_sym(&self, v: Self::Value) -> bool;
    /// The name of a symbol, as a byte string.
    fn sym_text(&mut self, v: Self::Value) -> Option<Self::Value>;

    // Byte strings.
    fn bytes(&mut self, b: &[u8]) -> Self::Value;
    fn as_bytes(&self, v: Self::Value) -> Option<&[u8]>;

    // Lists: immutable tuples. The empty list is `nil`.
    fn nil(&self) -> Self::Value;
    fn list(&mut self, items: &[Self::Value]) -> Self::Value;
    /// The elements of a list (`nil` has none).
    fn items(&self, v: Self::Value) -> Option<&[Self::Value]>;
    fn is_list(&self, v: Self::Value) -> bool {
        self.items(v).is_some() && !self.is_fn(v)
    }
    /// A function value: a closure or a kernel row.
    fn is_fn(&self, v: Self::Value) -> bool;
    /// The number of fixed parameters of a function value, or `VARIADIC` for one that takes its
    /// arguments as a list; `None` when `v` is not a function.
    fn arity(&self, v: Self::Value) -> Option<i64>;

    // Cells: mutable arrays of values. A cell value is its address (an integer).
    /// A new cell of `n` nils.
    fn cell_new(&mut self, n: usize) -> Self::Value;
    /// The address of a cell value, if it is one.
    fn cell_addr(&self, v: Self::Value) -> Option<usize>;
    fn cell_items(&self, addr: usize) -> Option<&[Self::Value]>;
    /// Stores into element `i` of the cell at `addr`; `None` when there is no such element.
    fn cell_store(&mut self, addr: usize, i: usize, v: Self::Value) -> Option<()>;

    // Primitives and globals. A row reaches a primitive by its name, and runs it on its own
    // values; a DSL global is looked up by its symbol.
    /// The primitive a symbol names, if any (a row of this world or not).
    fn prim_named(&self, name: Self::Value) -> Option<&'static Prim>;
    /// Runs `p` on `args` in this world; `None` when `p` has no row here.
    fn call_prim(&mut self, p: &Prim, args: &[Self::Value]) -> Option<Outcome<Self::Value>>;
    /// The value of the DSL global a symbol names, if one is defined.
    fn global_value(&self, name: Self::Value) -> Option<Self::Value>;
    /// The run's input: a list of byte strings the host gives the program (`rows::run_input`).
    fn run_input(&self) -> Self::Value;

    // Equality, hashing, output.
    fn eq(&self, a: Self::Value, b: Self::Value) -> bool {
        a == b
    }
    /// A function of the value: equal values hash equal.
    fn hash(&self, v: Self::Value) -> u64;
    /// Appends a byte string to the program's output; `None` when `v` is not one.
    fn write(&mut self, v: Self::Value) -> Option<()>;

    // Facts (`fact.rs` holds the one body of join, leq and assert!). `kind` is a symbol.
    /// The node declared directly above `v` in the lattice `kind`.
    fn lattice_parent(&self, kind: Self::Value, v: Self::Value) -> Option<Self::Value>;
    /// Whether `v` is a node of the lattice `kind`, as a child or as a parent.
    fn lattice_declares(&self, kind: Self::Value, v: Self::Value) -> bool;
    /// What is held about `subject` in `kind`, or `None` (bottom).
    fn fact_get(&self, subject: Self::Value, kind: Self::Value) -> Option<Self::Value>;
    /// Stores the fact about `subject` in `kind`, without a join.
    fn fact_set(&mut self, subject: Self::Value, kind: Self::Value, value: Self::Value);
    /// The fact about `subject` in `kind` rose. Only terms have dependents to retire.
    fn fact_rose(&mut self, _subject: Self::Value, _kind: Self::Value) {}
}

/// The term world: `Value` is the hash-consed term.
impl Domain for Machine {
    type Value = T;

    fn is_fn(&self, v: T) -> bool {
        self.store.head(v).is_some_and(|s| matches!(self.store.name(s), "closure" | "prim"))
    }

    fn arity(&self, v: T) -> Option<i64> {
        let parts = self.store.items(v)?;
        match (self.store.head(v).map(|s| self.store.name(s)), parts) {
            (Some("closure"), [_, params, ..]) => Some(match self.store.items(*params) {
                Some(names) => names.len() as i64,
                None => VARIADIC,
            }),
            (Some("prim"), [_, name]) => {
                let s = self.store.as_sym(*name)?;
                Some(kernel::lookup(&self.store, s)?.arity.map_or(VARIADIC, |n| n as i64))
            }
            _ => None,
        }
    }

    fn int(&mut self, i: i64) -> T {
        self.store.int(i)
    }

    fn as_int(&self, v: T) -> Option<i64> {
        self.store.as_int(v)
    }

    fn f64(&mut self, x: f64) -> T {
        self.store.f64(x)
    }

    fn as_f64(&self, v: T) -> Option<f64> {
        self.store.as_f64(v)
    }

    fn sym(&mut self, name: &str) -> T {
        self.store.atom(name)
    }

    fn is_sym(&self, v: T) -> bool {
        self.store.as_sym(v).is_some()
    }

    fn sym_text(&mut self, v: T) -> Option<T> {
        let s = self.store.as_sym(v)?;
        let name = self.store.name(s).as_bytes().to_vec();
        Some(self.store.bytes(&name))
    }

    fn bytes(&mut self, b: &[u8]) -> T {
        self.store.bytes(b)
    }

    fn as_bytes(&self, v: T) -> Option<&[u8]> {
        self.store.as_bytes(v)
    }

    fn nil(&self) -> T {
        self.store.nil
    }

    fn list(&mut self, items: &[T]) -> T {
        self.store.list(items)
    }

    fn items(&self, v: T) -> Option<&[T]> {
        self.store.items(v)
    }

    fn prim_named(&self, name: T) -> Option<&'static Prim> {
        kernel::lookup(&self.store, self.store.as_sym(name)?)
    }

    fn call_prim(&mut self, p: &Prim, args: &[T]) -> Option<Outcome<T>> {
        Some(kernel::call(self, p, args))
    }

    fn global_value(&self, name: T) -> Option<T> {
        self.globals.get(&self.store.as_sym(name)?).copied()
    }

    fn run_input(&self) -> T {
        self.input.unwrap_or(self.store.nil)
    }

    fn cell_new(&mut self, n: usize) -> T {
        let nil = self.store.nil;
        let addr = self.cells.alloc(&mut self.store, &mut self.heap, vec![nil; n]);
        self.store.int(addr as i64)
    }

    fn cell_addr(&self, v: T) -> Option<usize> {
        usize::try_from(self.store.as_int(v)?).ok()
    }

    fn cell_items(&self, addr: usize) -> Option<&[T]> {
        self.heap.get(addr).map(Vec::as_slice)
    }

    fn cell_store(&mut self, addr: usize, i: usize, v: T) -> Option<()> {
        *self.heap.get_mut(addr)?.get_mut(i)? = v;
        Some(())
    }

    fn hash(&self, v: T) -> u64 {
        content::finish(self.content_hash(v))
    }

    fn write(&mut self, v: T) -> Option<()> {
        let b = self.store.as_bytes(v)?;
        self.out.extend_from_slice(b);
        Some(())
    }

    fn lattice_parent(&self, kind: T, v: T) -> Option<T> {
        self.facts.parent_of(self.store.as_sym(kind)?, v)
    }

    fn lattice_declares(&self, kind: T, v: T) -> bool {
        self.store.as_sym(kind).is_some_and(|k| self.facts.declared(k, v))
    }

    fn fact_get(&self, subject: T, kind: T) -> Option<T> {
        self.facts.get(subject, self.store.as_sym(kind)?)
    }

    fn fact_set(&mut self, subject: T, kind: T, value: T) {
        if let Some(k) = self.store.as_sym(kind) {
            self.facts.set(subject, k, value);
        }
    }

    fn fact_rose(&mut self, subject: T, kind: T) {
        if let Some(k) = self.store.as_sym(kind) {
            self.facts.retire_dependents((subject, k));
        }
    }
}

/// The content hash `term-id` answers: a function of the value's content, the same in both
/// worlds, so a hash table built at term level (boot) is still valid after its cells move to
/// the word heap. The result fits a small integer word.
pub mod content {
    const MULTIPLIER: u64 = 0x517c_c1b7_2722_0a95;
    const ROTATE: u32 = 5;
    const FINISH_SHIFT: u32 = 17;
    pub const LIST_SEED: u64 = 0x2d35_8dcc_aa6c_78a5;
    const INT_SALT: u64 = 0x9e37_79b9_7f4a_7c15;
    const F64_SALT: u64 = 0xc2b2_ae3d_27d4_eb4f;
    pub const SYM_SALT: u64 = 0x1656_67b1_9e37_79f9;

    #[must_use]
    pub const fn mix(h: u64, x: u64) -> u64 {
        (h.rotate_left(ROTATE) ^ x).wrapping_mul(MULTIPLIER)
    }

    #[must_use]
    pub fn bytes(b: &[u8]) -> u64 {
        b.iter().fold(mix(0, b.len() as u64), |h, &c| mix(h, u64::from(c)))
    }

    #[must_use]
    pub const fn int(i: i64) -> u64 {
        mix(INT_SALT, i as u64)
    }

    #[must_use]
    pub const fn f64(bits: u64) -> u64 {
        mix(F64_SALT, bits)
    }

    #[must_use]
    pub fn sym(name: &[u8]) -> u64 {
        bytes(name) ^ SYM_SALT
    }

    #[must_use]
    pub const fn finish(h: u64) -> u64 {
        h >> FINISH_SHIFT
    }
}

impl Machine {
    fn content_hash(&self, v: T) -> u64 {
        match self.store.node(v) {
            NodeRef::Int(i) => content::int(i),
            NodeRef::F64(bits) => content::f64(bits),
            NodeRef::Sym(s) => content::sym(self.store.name(s).as_bytes()),
            NodeRef::Bytes(b) => content::bytes(b),
            NodeRef::List(items) => items.iter().fold(content::LIST_SEED, |h, &x| content::mix(h, self.content_hash(x))),
        }
    }
}
