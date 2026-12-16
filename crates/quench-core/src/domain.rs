//! Domain: a world of values. Kernel rows are written once, as functions over `D: Domain`, and
//! run in two worlds: terms (`Machine`, the reference evaluator) and words (`Heap`, residual
//! data). A row builds and takes apart values only through this trait, so it never names a
//! representation.
//!
//! Values are canonical in every world: two values are equal exactly when they are the same
//! `Value`. Terms are hash-consed; a heap interns byte strings, symbols, tuples and big
//! integers. So `eq` is `==` on values and `hash` is a function of the value.

use std::fmt::Debug;
use std::hash::Hash;

use crate::kernel::{Fault, Machine};
use crate::term::T;

/// What a row returns: its value, or the fault it raised, both in the world's values.
pub type Outcome<V> = Result<V, Fault<V>>;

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
        self.items(v).is_some()
    }

    // Cells: mutable arrays of values. A cell value is its address (an integer).
    /// A new cell of `n` nils.
    fn cell_new(&mut self, n: usize) -> Self::Value;
    /// The address of a cell value, if it is one.
    fn cell_addr(&self, v: Self::Value) -> Option<usize>;
    fn cell_items(&self, addr: usize) -> Option<&[Self::Value]>;
    /// Stores into element `i` of the cell at `addr`; `None` when there is no such element.
    fn cell_store(&mut self, addr: usize, i: usize, v: Self::Value) -> Option<()>;

    // Equality, hashing, output.
    fn eq(&self, a: Self::Value, b: Self::Value) -> bool {
        a == b
    }
    /// A function of the value: equal values hash equal.
    fn hash(&self, v: Self::Value) -> u64;
    /// Appends a byte string to the program's output; `None` when `v` is not one.
    fn write(&mut self, v: Self::Value) -> Option<()>;
}

/// The term world: `Value` is the hash-consed term.
impl Domain for Machine {
    type Value = T;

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

    fn cell_new(&mut self, n: usize) -> T {
        let nil = self.store.nil;
        self.heap.push(vec![nil; n]);
        self.store.int((self.heap.len() - 1) as i64)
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
        u64::from(v.0)
    }

    fn write(&mut self, v: T) -> Option<()> {
        let b = self.store.as_bytes(v)?;
        self.out.extend_from_slice(b);
        Some(())
    }
}
