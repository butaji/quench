//! The words of quoted atoms and of the nil and false constants a native body compares with.
//! Each atom word is made once per occurrence and kept as a root of the program, as the closure
//! printer keeps its quoted words.

use crate::domain::Domain;
use crate::heap::{FALSE_SYM, Heap};
use crate::repr::word::Boxed;
use crate::term::{Store, T};

pub struct Words<'a> {
    pub store: &'a Store,
    pub heap: &'a mut Heap,
    pub roots: &'a mut Vec<Boxed>,
}

impl Words<'_> {
    /// The word of the atom `t`, rooted.
    pub fn atom(&mut self, t: T) -> u64 {
        let v = self.heap.from_term(self.store, t);
        self.roots.push(v);
        v.to_bits()
    }

    #[must_use]
    pub fn nil_bits(&self) -> u64 {
        self.heap.nil().to_bits()
    }
}

/// The false word, the symbol the kernel's truth values use.
#[must_use]
pub fn false_bits() -> u64 {
    Boxed::sym(FALSE_SYM).to_bits()
}
