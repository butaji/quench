//! Conversions between terms and words, for quoted constants, tests and printing.

use crate::domain::Domain;
use crate::heap::Heap;
use crate::repr::word::{Boxed, Shape};
use crate::term::{NodeRef, Store, T};
use smallvec::SmallVec;

/// The parts of a list node held inline: a node of up to this many items is built without a heap
/// buffer.
const INLINE_PARTS: usize = 8;

impl Heap {
    /// The word of a quoted constant: integers, doubles, symbols, byte strings and lists of them.
    pub fn from_term(&mut self, store: &Store, t: T) -> Boxed {
        match store.node(t) {
            NodeRef::Int(i) => self.int(i),
            NodeRef::F64(bits) => self.f64(f64::from_bits(bits)),
            NodeRef::Sym(s) => self.sym(store.name(s)),
            NodeRef::Bytes(b) => self.bytes(b),
            NodeRef::List(items) => {
                let words: SmallVec<[Boxed; INLINE_PARTS]> = items.iter().map(|&x| self.from_term(store, x)).collect();
                self.list(&words)
            }
        }
    }

    /// The term of a word, built in `store`.
    pub fn to_term(&self, v: Boxed, store: &mut Store) -> T {
        match v.shape() {
            Shape::Tuple(i) => {
                let parts: SmallVec<[T; INLINE_PARTS]> = self.span(i).iter().map(|&x| self.to_term(x, store)).collect();
                store.list(&parts)
            }
            _ => self.leaf_term(v, store),
        }
    }

    /// The term of a word that holds no other word.
    fn leaf_term(&self, v: Boxed, store: &mut Store) -> T {
        match v.shape() {
            Shape::Int(i) => store.int(i),
            Shape::Cell(a) => store.int(i64::from(a)),
            Shape::Big(k) => store.int(self.bigs[k as usize]),
            Shape::Double(x) => store.f64(x),
            Shape::Bool(b) => store.atom(if b { "true" } else { "false" }),
            Shape::Nil => store.nil,
            Shape::Str(i) => store.bytes(&self.strings[i as usize]),
            Shape::Sym(i) => store.atom(&String::from_utf8_lossy(&self.strings[i as usize])),
            Shape::Tuple(_) | Shape::Func(_) | Shape::Other => {
                unreachable!("no word of this shape is built yet: {v:?}")
            }
        }
    }
}
