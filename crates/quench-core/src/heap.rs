//! The word world: values as `Boxed` words over flat tables (spec rule W1: terms are code,
//! words are data).
//!
//! Interning makes byte strings, symbols (which are their names) and big integers canonical: each
//! has one index. Tuples are not interned: each `list` allocates a fresh tuple, and `eq` compares
//! tuples structurally. `hash` is a function of the content, so equal values hash equal in both
//! worlds. Cells are mutable and not interned; a cell is its address.

use rustc_hash::FxHashMap;

use crate::domain::{Domain, content};
use crate::repr::word::{Boxed, Shape};

mod convert;
#[cfg(test)]
pub(crate) mod tests;

/// The symbols `true` and `false`: the first two strings, interned by `Heap::new`.
const TRUE_SYM: u32 = 0;
const FALSE_SYM: u32 = 1;


/// Where a tuple's elements sit in the pool.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: u32,
    len: u32,
}

/// The heap: flat tables for each kind of object, indexed by the word's index. A cell is its
/// address, an integer, as in the term world (`alloc` has result type `int`).
pub struct Heap {
    strings: Vec<Box<[u8]>>,
    /// The content hash of each string (`domain::content::bytes`).
    string_hashes: Vec<u64>,
    string_index: FxHashMap<Box<[u8]>, u32>,
    /// Every tuple's elements, back to back; `spans` locates each tuple.
    pool: Vec<Boxed>,
    spans: Vec<Span>,
    bigs: Vec<i64>,
    big_index: FxHashMap<i64, u32>,
    cells: Vec<Vec<Boxed>>,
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
    #[must_use]
    pub fn new() -> Self {
        let mut heap = Self {
            strings: Vec::new(),
            string_hashes: Vec::new(),
            string_index: FxHashMap::default(),
            pool: Vec::new(),
            spans: Vec::new(),
            bigs: Vec::new(),
            big_index: FxHashMap::default(),
            cells: Vec::new(),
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
        let i = index_of(self.strings.len());
        let owned: Box<[u8]> = bytes.into();
        self.string_hashes.push(content::bytes(&owned));
        self.strings.push(owned.clone());
        self.string_index.insert(owned, i);
        i
    }

    /// A fresh tuple of `items` (not empty: the empty list is `nil`).
    fn push_tuple(&mut self, items: &[Boxed]) -> u32 {
        let i = index_of(self.spans.len());
        let start = index_of(self.pool.len());
        self.pool.extend_from_slice(items);
        self.spans.push(Span { start, len: index_of(items.len()) });
        i
    }

    fn big(&mut self, value: i64) -> Boxed {
        let i = match self.big_index.get(&value) {
            Some(&i) => i,
            None => {
                let i = index_of(self.bigs.len());
                self.bigs.push(value);
                self.big_index.insert(value, i);
                i
            }
        };
        Boxed::big(i)
    }

    fn span(&self, i: u32) -> &[Boxed] {
        let Span { start, len } = self.spans[i as usize];
        &self.pool[start as usize..(start + len) as usize]
    }
}

impl Heap {
    /// The content hash of `v` (`domain::content`): equal to the term world's for the same value.
    fn content_hash(&self, v: Boxed) -> u64 {
        match v.shape() {
            Shape::Int(i) => content::int(i),
            Shape::Big(k) => content::int(self.bigs[k as usize]),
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
        matches!(v.shape(), Shape::Func(_))
    }

    fn int(&mut self, i: i64) -> Boxed {
        match Boxed::small_int(i) {
            Some(b) => b,
            None => self.big(i),
        }
    }

    fn as_int(&self, v: Boxed) -> Option<i64> {
        match v.shape() {
            Shape::Int(i) => Some(i),
            Shape::Big(k) => Some(self.bigs[k as usize]),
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
            _ => false,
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
        let addr = self.cells.len();
        self.cells.push(vec![Boxed::NIL; n]);
        self.int(addr as i64)
    }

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
}
