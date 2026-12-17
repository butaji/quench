//! The word world: values as `Boxed` words over flat tables (spec rule W1: terms are code,
//! words are data).
//!
//! Interning makes byte strings, symbols (which are their names) and big integers canonical: each
//! has one index. Tuples are not interned: each `list` allocates a fresh tuple, and `eq` compares
//! tuples structurally. `hash` is a function of the content, so equal values hash equal in both
//! worlds. Cells are mutable and not interned; a cell is its address.

use rustc_hash::FxHashMap;

use crate::domain::{Domain, Outcome, VARIADIC, content};
use crate::kernel::{self, Prim, lookup_name};
use crate::repr::word::{Boxed, Shape};
use facts::{Registry, Table};
use gc::Slots;

mod convert;
mod facts;
mod gc;
#[cfg(test)]
pub(crate) mod tests;

/// The symbols `true` and `false`: the first two strings, interned by `Heap::new`.
pub(crate) const TRUE_SYM: u32 = 0;
pub(crate) const FALSE_SYM: u32 = 1;

/// A closure: a residual function (by its index in the program) over the values it captured.
pub struct Closure {
    pub func: u32,
    /// The function's fixed parameter count, or `VARIADIC` (`Domain::arity`).
    pub arity: i64,
    pub captured: Box<[Boxed]>,
}

/// The heap: flat tables for each kind of object, indexed by the word's index. A cell is its
/// address, an integer, as in the term world (`alloc` has result type `int`).
///
/// Objects that no root reaches are freed by `collect` (see `gc.rs`): their slots go to free
/// lists, and a tuple's elements are dropped, so the allocator reuses their memory.
pub struct Heap {
    strings: Vec<Box<[u8]>>,
    /// The content hash of each string (`domain::content::bytes`).
    string_hashes: Vec<u64>,
    string_index: FxHashMap<Box<[u8]>, u32>,
    string_slots: Slots,
    free_strings: Vec<u32>,
    /// Each tuple's elements, by its index. A freed tuple's elements are dropped (empty).
    tuples: Vec<Box<[Boxed]>>,
    tuple_slots: Slots,
    /// Freed tuple indices, reused by `push_tuple`.
    free_tuples: Vec<u32>,
    bigs: Vec<i64>,
    big_index: FxHashMap<i64, u32>,
    big_slots: Slots,
    free_bigs: Vec<u32>,
    cells: Vec<Vec<Boxed>>,
    cell_slots: Slots,
    free_cells: Vec<u32>,
    closures: Vec<Closure>,
    closure_slots: Slots,
    free_closures: Vec<u32>,
    /// The DSL's globals: the symbol (its string index) to its value. Roots of every collection.
    globals: FxHashMap<u32, Boxed>,
    /// The cells transferred at start: they are roots (`pin_boot_cells`).
    boot_cells: usize,
    /// Allocations since the last collection, and the count at which the next one is due.
    allocs: usize,
    gc_due_at: usize,
    /// The elements of the tuples allocated since the last collection, and the count at which the
    /// next one is due: a list copied at each step makes garbage in proportion to its length.
    tuple_words: usize,
    tuple_words_due_at: usize,
    /// The elements of the live tuples, as the last collection marked them.
    live_words: usize,
    /// The lattices and the facts about values (`facts.rs`).
    facts: Registry,
    /// The program's standard output.
    pub out: Vec<u8>,
}

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

fn index_of(n: usize) -> u32 {
    u32::try_from(n).expect("heap index overflow")
}

impl Heap {
    /// Object counts by kind, for `QUENCH_TRACE=rss`: strings, tuples, cells, closures.
    #[must_use]
    pub fn census(&self) -> [(&'static str, usize); 4] {
        [("strings", self.strings.len()), ("tuples", self.tuples.len()), ("cells", self.cells.len()), ("closures", self.closures.len())]
    }

    #[must_use]
    pub fn new() -> Self {
        let mut heap = Self {
            strings: Vec::new(),
            string_hashes: Vec::new(),
            string_index: FxHashMap::default(),
            string_slots: Slots::default(),
            free_strings: Vec::new(),
            tuples: Vec::new(),
            tuple_slots: Slots::default(),
            free_tuples: Vec::new(),
            bigs: Vec::new(),
            big_index: FxHashMap::default(),
            big_slots: Slots::default(),
            free_bigs: Vec::new(),
            cells: Vec::new(),
            cell_slots: Slots::default(),
            free_cells: Vec::new(),
            closures: Vec::new(),
            closure_slots: Slots::default(),
            free_closures: Vec::new(),
            globals: FxHashMap::default(),
            boot_cells: 0,
            allocs: 0,
            gc_due_at: gc::GC_MIN_ALLOCS,
            tuple_words: 0,
            tuple_words_due_at: gc::GC_MIN_TUPLE_WORDS,
            live_words: 0,
            facts: Registry::default(),
            out: Vec::new(),
        };
        assert_eq!(heap.intern_str(b"true"), TRUE_SYM);
        assert_eq!(heap.intern_str(b"false"), FALSE_SYM);
        heap
    }

    fn intern_str(&mut self, bytes: &[u8]) -> u32 {
        if let Some(&i) = self.string_index.get(bytes) {
            return i;
        }
        self.allocs += 1;
        let owned: Box<[u8]> = bytes.into();
        let hash = content::bytes(&owned);
        let i = match self.free_strings.pop() {
            Some(i) => {
                self.strings[i as usize].clone_from(&owned);
                self.string_hashes[i as usize] = hash;
                self.string_slots.revive(i as usize);
                i
            }
            None => {
                self.strings.push(owned.clone());
                self.string_hashes.push(hash);
                index_of(self.string_slots.push())
            }
        };
        self.string_index.insert(owned, i);
        i
    }

    /// A fresh tuple of `items` (not empty: the empty list is `nil`).
    fn push_tuple(&mut self, items: &[Boxed]) -> u32 {
        self.allocs += 1;
        self.tuple_words += items.len();
        let elements: Box<[Boxed]> = items.into();
        match self.free_tuples.pop() {
            Some(i) => {
                self.tuples[i as usize] = elements;
                self.tuple_slots.revive(i as usize);
                i
            }
            None => {
                self.tuples.push(elements);
                index_of(self.tuple_slots.push())
            }
        }
    }

    fn big(&mut self, value: i64) -> Boxed {
        if let Some(&i) = self.big_index.get(&value) {
            return Boxed::big(i);
        }
        self.allocs += 1;
        let i = match self.free_bigs.pop() {
            Some(i) => {
                self.bigs[i as usize] = value;
                self.big_slots.revive(i as usize);
                i
            }
            None => {
                self.bigs.push(value);
                index_of(self.big_slots.push())
            }
        };
        self.big_index.insert(value, i);
        Boxed::big(i)
    }

    /// A closure of residual function `func`, of `arity` parameters, over `captured`.
    pub fn new_closure(&mut self, func: u32, arity: i64, captured: Box<[Boxed]>) -> Boxed {
        self.allocs += 1;
        let i = match self.free_closures.pop() {
            Some(i) => {
                self.closures[i as usize] = Closure { func, arity, captured };
                self.closure_slots.revive(i as usize);
                i
            }
            None => {
                self.closures.push(Closure { func, arity, captured });
                index_of(self.closure_slots.push())
            }
        };
        Boxed::func(i)
    }

    /// The closure a func word names.
    #[must_use]
    pub fn closure(&self, i: u32) -> &Closure {
        &self.closures[i as usize]
    }

    /// Defines the DSL global `name` as `v`: whoever loads the program on words fills the table.
    pub fn define_global(&mut self, name: &str, v: Boxed) {
        let sym = self.intern_str(name.as_bytes());
        self.globals.insert(sym, v);
    }

    /// The value of the DSL global `name`, if one is defined (the printer reads constants so).
    #[must_use]
    pub fn global_named(&self, name: &str) -> Option<Boxed> {
        let i = *self.string_index.get(name.as_bytes())?;
        self.globals.get(&i).copied()
    }

    /// The items of a function value kept as data: a tuple headed by `closure` or `prim`, which
    /// the term world reads as a function (`Domain::is_fn`). Its head is the first item.
    fn fn_data(&self, v: Boxed) -> Option<&[Boxed]> {
        let Shape::Tuple(i) = v.shape() else { return None };
        let parts = self.span(i);
        let Shape::Sym(s) = parts.first()?.shape() else { return None };
        let head: &[u8] = &self.strings[s as usize];
        (head == b"closure" || head == b"prim").then_some(parts)
    }

    /// The arity of a function value kept as data (`closure` or `prim`), as the term world has it.
    fn data_arity(&self, v: Boxed) -> Option<i64> {
        let parts = self.fn_data(v)?;
        match (self.strings_of(parts[0]), parts) {
            (b"closure", [_, params, ..]) => Some(self.items(*params).map_or(VARIADIC, |names| names.len() as i64)),
            (b"prim", [_, name]) => Some(self.prim_named(*name)?.arity.map_or(VARIADIC, |n| n as i64)),
            _ => None,
        }
    }

    /// The text of a symbol word (empty for any other word).
    fn strings_of(&self, v: Boxed) -> &[u8] {
        match v.shape() {
            Shape::Sym(s) => &self.strings[s as usize],
            _ => &[],
        }
    }

    /// Makes the cells allocated so far the boot cells: roots of every collection.
    pub fn pin_boot_cells(&mut self) {
        self.boot_cells = self.cells.len();
    }

    fn span(&self, i: u32) -> &[Boxed] {
        &self.tuples[i as usize]
    }
}

impl Heap {
    /// The content hash of `v` (`domain::content`): equal to the term world's for the same value.
    fn content_hash(&self, v: Boxed) -> u64 {
        match v.shape() {
            Shape::Int(i) => content::int(i),
            Shape::Big(k) => content::int(self.bigs[k as usize]),
            Shape::Cell(a) => content::int(i64::from(a)),
            Shape::Double(x) => content::f64(x.to_bits()),
            Shape::Bool(b) => content::sym(if b { b"true" } else { b"false" }),
            Shape::Nil => content::LIST_SEED,
            Shape::Str(i) => self.string_hashes[i as usize],
            Shape::Sym(i) => self.string_hashes[i as usize] ^ content::SYM_SALT,
            Shape::Tuple(i) => self.span(i).iter().fold(content::LIST_SEED, |h, &x| content::mix(h, self.content_hash(x))),
            Shape::Func(_) | Shape::Other => v.to_bits(),
        }
    }
}

impl Domain for Heap {
    type Value = Boxed;

    fn is_fn(&self, v: Boxed) -> bool {
        matches!(v.shape(), Shape::Func(_)) || self.fn_data(v).is_some()
    }

    fn arity(&self, v: Boxed) -> Option<i64> {
        match v.shape() {
            Shape::Func(c) => Some(self.closure(c).arity),
            _ => self.data_arity(v),
        }
    }

    fn int(&mut self, i: i64) -> Boxed {
        match Boxed::small_int(i) {
            Some(b) => b,
            None => self.big(i),
        }
    }

    /// A cell's address is an integer to every row, as in the term world; only the collector
    /// tells the two apart (`Shape::Cell` is a reference).
    fn as_int(&self, v: Boxed) -> Option<i64> {
        match v.shape() {
            Shape::Int(i) => Some(i),
            Shape::Big(k) => Some(self.bigs[k as usize]),
            Shape::Cell(a) => Some(i64::from(a)),
            _ => None,
        }
    }

    fn f64(&mut self, x: f64) -> Boxed {
        Boxed::double(x)
    }

    fn as_f64(&self, v: Boxed) -> Option<f64> {
        match v.shape() {
            Shape::Double(x) => Some(x),
            _ => None,
        }
    }

    fn sym(&mut self, name: &str) -> Boxed {
        Boxed::sym(self.intern_str(name.as_bytes()))
    }

    fn truth(&mut self, b: bool) -> Boxed {
        Boxed::sym(if b { TRUE_SYM } else { FALSE_SYM })
    }

    fn is_sym(&self, v: Boxed) -> bool {
        matches!(v.shape(), Shape::Sym(_))
    }

    fn sym_text(&mut self, v: Boxed) -> Option<Boxed> {
        match v.shape() {
            Shape::Sym(i) => Some(Boxed::string(i)),
            _ => None,
        }
    }

    fn bytes(&mut self, b: &[u8]) -> Boxed {
        Boxed::string(self.intern_str(b))
    }

    fn as_bytes(&self, v: Boxed) -> Option<&[u8]> {
        match v.shape() {
            Shape::Str(i) => self.strings.get(i as usize).map(|s| &**s),
            _ => None,
        }
    }

    fn nil(&self) -> Boxed {
        Boxed::NIL
    }

    fn list(&mut self, items: &[Boxed]) -> Boxed {
        if items.is_empty() {
            Boxed::NIL
        } else {
            Boxed::tuple(self.push_tuple(items))
        }
    }

    fn eq(&self, a: Boxed, b: Boxed) -> bool {
        if a == b {
            return true;
        }
        match (a.shape(), b.shape()) {
            (Shape::Tuple(i), Shape::Tuple(j)) => {
                let (x, y) = (self.span(i), self.span(j));
                x.len() == y.len() && x.iter().zip(y).all(|(&p, &q)| self.eq(p, q))
            }
            _ => matches!((self.as_int(a), self.as_int(b)), (Some(x), Some(y)) if x == y),
        }
    }

    fn items(&self, v: Boxed) -> Option<&[Boxed]> {
        match v.shape() {
            Shape::Nil => Some(&[]),
            Shape::Tuple(i) => Some(self.span(i)),
            _ => None,
        }
    }

    fn cell_new(&mut self, n: usize) -> Boxed {
        self.allocs += 1;
        let addr = match self.free_cells.pop() {
            Some(a) => {
                self.cells[a as usize] = vec![Boxed::NIL; n];
                self.cell_slots.revive(a as usize);
                a
            }
            None => {
                self.cells.push(vec![Boxed::NIL; n]);
                index_of(self.cell_slots.push())
            }
        };
        Boxed::cell(addr)
    }

    /// The address a cell word names. An integer names one too: the boot cells' addresses are
    /// integers in the residual's constants, and an integer names no cell the heap allocated.
    fn cell_addr(&self, v: Boxed) -> Option<usize> {
        usize::try_from(self.as_int(v)?).ok()
    }

    fn cell_items(&self, addr: usize) -> Option<&[Boxed]> {
        self.cells.get(addr).map(Vec::as_slice)
    }

    fn cell_store(&mut self, addr: usize, i: usize, v: Boxed) -> Option<()> {
        *self.cells.get_mut(addr)?.get_mut(i)? = v;
        Some(())
    }

    fn hash(&self, v: Boxed) -> u64 {
        content::finish(self.content_hash(v))
    }

    fn write(&mut self, v: Boxed) -> Option<()> {
        let Shape::Str(i) = v.shape() else { return None };
        let bytes = self.strings.get(i as usize)?;
        self.out.extend_from_slice(bytes);
        Some(())
    }

    fn lattice_parent(&self, kind: Boxed, v: Boxed) -> Option<Boxed> {
        self.pair_get(Table::Parents, kind, v)
    }

    fn lattice_declares(&self, kind: Boxed, v: Boxed) -> bool {
        self.pair_get(Table::Nodes, kind, v).is_some()
    }

    fn fact_get(&self, subject: Boxed, kind: Boxed) -> Option<Boxed> {
        self.pair_get(Table::Values, kind, subject)
    }

    fn fact_set(&mut self, subject: Boxed, kind: Boxed, value: Boxed) {
        self.pair_set(Table::Values, kind, subject, value);
    }

    fn prim_named(&self, name: Boxed) -> Option<&'static Prim> {
        let Shape::Sym(i) = name.shape() else { return None };
        lookup_name(std::str::from_utf8(self.strings.get(i as usize)?).ok()?)
    }

    fn call_prim(&mut self, p: &Prim, args: &[Boxed]) -> Option<Outcome<Boxed>> {
        kernel::call_word(self, p, args)
    }

    fn global_value(&self, name: Boxed) -> Option<Boxed> {
        let Shape::Sym(i) = name.shape() else { return None };
        self.globals.get(&i).copied()
    }
}
