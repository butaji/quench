//! Reading Blocks: a node's head and children, its items as QuenchCode lists them, and atoms.

use super::{Blocks, Kind, Ref};

/// A `Ref` decoded: what a Rust reader matches on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Atom<'a> {
    Node(u32),
    Int(i64),
    Sym(&'a [u8]),
    Str(&'a [u8]),
    Float(f64),
    Bool(bool),
    Nil,
}

impl Blocks {
    #[inline]
    pub fn head(&self, n: u32) -> Ref {
        self.heads[n as usize]
    }
    #[inline]
    pub fn kids(&self, n: u32) -> &[Ref] {
        &self.kids[self.spans[n as usize] as usize..self.spans[n as usize + 1] as usize]
    }
    /// The number of items QuenchCode sees: the head and the children.
    #[inline]
    pub fn len(&self, n: u32) -> usize {
        let arity = (self.spans[n as usize + 1] - self.spans[n as usize]) as usize;
        if self.heads[n as usize] == Ref::NONE { 0 } else { 1 + arity }
    }
    /// Item `i` (0-based) as QuenchCode lists them: the head, then the children.
    #[inline]
    pub fn item(&self, n: u32, i: usize) -> Option<Ref> {
        match i.checked_sub(1) {
            None => Some(self.heads[n as usize]).filter(|&h| h != Ref::NONE),
            Some(k) => self.kids(n).get(k).copied(),
        }
    }
    /// Replaces item `i` (0-based); false when the node has no such item.
    pub fn set_item(&mut self, n: u32, i: usize, r: Ref) -> bool {
        match i.checked_sub(1) {
            None if self.heads[n as usize] != Ref::NONE => self.heads[n as usize] = r,
            Some(k) if k < self.len(n).saturating_sub(1) => self.kids[self.spans[n as usize] as usize + k] = r,
            _ => return false,
        }
        true
    }
    /// The bits of a float or wide integer `r`.
    #[inline]
    pub fn wide(&self, r: Ref) -> u64 {
        self.wide[r.payload() as usize]
    }

    pub fn atom(&self, r: Ref) -> Atom<'_> {
        match r.kind() {
            Kind::Node => Atom::Node(r.payload()),
            Kind::Int => Atom::Int(r.int()),
            Kind::Sym => Atom::Sym(self.syms.bytes(r.payload())),
            Kind::Str => Atom::Str(self.syms.bytes(r.payload())),
            Kind::Float => Atom::Float(f64::from_bits(self.wide(r))),
            Kind::Wide => Atom::Int(self.wide(r) as i64),
            Kind::Const if r == Ref::TRUE || r == Ref::FALSE => Atom::Bool(r == Ref::TRUE),
            Kind::Const => Atom::Nil,
        }
    }
}
