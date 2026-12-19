//! Reading Blocks: a node's items, head and children, and atoms.

use super::{Blocks, Head, Kind, Ref};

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
    /// The items of node `n`: its head, then its children.
    #[inline]
    pub fn items(&self, n: u32) -> &[Ref] {
        &self.items[self.spans[n as usize] as usize..self.spans[n as usize + 1] as usize]
    }
    #[inline]
    pub fn head(&self, n: u32) -> Option<Ref> {
        self.items(n).first().copied()
    }
    /// The children of node `n`: its items after the head.
    #[inline]
    pub fn kids(&self, n: u32) -> &[Ref] {
        self.items(n).get(1..).unwrap_or_default()
    }
    /// Replaces item `i`; false when the node has no such item.
    pub fn set_item(&mut self, n: u32, i: usize, r: Ref) -> bool {
        let at = self.spans[n as usize] as usize + i;
        let fits = at < self.spans[n as usize + 1] as usize;
        if fits {
            self.items[at] = r;
        }
        fits
    }
    /// The bits of a float or wide integer `r`.
    #[inline]
    pub fn wide(&self, r: Ref) -> u64 {
        self.wide[r.payload() as usize]
    }

    /// The text of symbol `r`.
    #[inline]
    pub fn sym(&self, r: Ref) -> Option<&str> {
        (r.kind() == Kind::Sym).then(|| self.syms.str(r.payload())).flatten()
    }
    /// The items of node `r`.
    #[inline]
    pub fn list(&self, r: Ref) -> Option<&[Ref]> {
        (r.kind() == Kind::Node).then(|| self.items(r.payload()))
    }
    /// A form `(name args...)` headed by a symbol: its name and arguments.
    #[inline]
    pub fn form(&self, r: Ref) -> Option<(&str, &[Ref])> {
        let (&head, args) = self.list(r)?.split_first()?;
        Some((self.sym(head)?, args))
    }
    /// A form `(head args...)` headed by a predeclared head: the head and its arguments.
    #[inline]
    pub fn head_form(&self, r: Ref) -> Option<(Head, &[Ref])> {
        let (&head, args) = self.list(r)?.split_first()?;
        Some((Head::of(head)?, args))
    }
    /// The quoted datum of `(quote x)`.
    #[inline]
    pub fn quoted(&self, r: Ref) -> Option<Ref> {
        match self.list(r)? {
            &[q, x] if q == Ref::head(super::Head::Quote) => Some(x),
            _ => None,
        }
    }

    /// Whether `a` and `b` are the same datum: equal atoms, or nodes with the same items.
    pub fn same(&self, a: Ref, b: Ref) -> bool {
        match (self.list(a), self.list(b)) {
            (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(&p, &q)| self.same(p, q)),
            _ => self.atom(a) == self.atom(b),
        }
    }

    /// The hash of `r`'s datum: equal for any two `same` datums, whatever their nodes.
    pub fn content_hash(&self, r: Ref) -> u64 {
        let word = |x: u64| crate::hash::mix(r.kind() as u64, x);
        match r.kind() {
            Kind::Node => self.items(r.payload()).iter().fold(word(self.items(r.payload()).len() as u64), |h, &x| crate::hash::mix(h, self.content_hash(x))),
            Kind::Sym | Kind::Str => word(u64::from(self.syms.hash(r.payload()))),
            Kind::Float | Kind::Wide => word(self.wide(r)),
            Kind::Int | Kind::Const => word(u64::from(r.0)),
        }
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
