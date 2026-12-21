//! The Block store: every source form the front ends read (a Lua syntax tree, a QuenchCode
//! s-expression) is one Block, a head plus children, kept in flat structure-of-arrays storage.
//!
//! - `items[ranges[n].0..ranges[n].1]`: node `n`'s items, its head first (a predeclared `Head`, any
//!   symbol, or any item) and then its children; contiguous, a node grown while it is not at the
//!   end moved to the end (`grow`);
//! - a `Ref` is one word: a node index or a small payload inline, tagged by `Kind` in its low bits.
//!
//! QuenchCode sees node `n` as the list of its items: `(get n i)` is item `i - 1`, `(len n)` the
//! span's length. The empty list has no head. Lua nodes are `(tag line kid...)`. Building a tree
//! allocates nothing per node: the arrays grow geometrically.

pub mod heads;
pub mod syms;

pub use heads::{HEAD_TEXT, Head};
pub use read::Atom;
use syms::Syms;

/// Bits of a `Ref` that hold its kind; the payload is above them.
pub const KIND_BITS: u32 = 3;
const KIND_MASK: u32 = (1 << KIND_BITS) - 1;
/// The range of an integer held inline (the payload, signed).
pub const INLINE_MIN: i64 = -(1 << (u32::BITS - KIND_BITS - 1));
pub const INLINE_MAX: i64 = (1 << (u32::BITS - KIND_BITS - 1)) - 1;

/// What a `Ref` refers to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Kind {
    /// A node index.
    Node,
    /// An integer in `INLINE_MIN..=INLINE_MAX`.
    Int,
    /// A symbol (an identifier, a head).
    Sym,
    /// A string literal: a symbol's bytes, read as a string.
    Str,
    /// A float: an index into `wide`.
    Float,
    /// An integer too wide to inline: an index into `wide`.
    Wide,
    /// One of the constants `Ref::NIL`, `FALSE`, `TRUE`.
    Const,
}

const KINDS: [Kind; 7] = [Kind::Node, Kind::Int, Kind::Sym, Kind::Str, Kind::Float, Kind::Wide, Kind::Const];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(transparent)]
pub struct Ref(pub u32);

impl Ref {
    pub const NIL: Ref = Ref::of(Kind::Const, 0);
    pub const FALSE: Ref = Ref::of(Kind::Const, 1);
    pub const TRUE: Ref = Ref::of(Kind::Const, 2);

    #[inline(always)]
    pub const fn of(kind: Kind, payload: u32) -> Ref {
        Ref((payload << KIND_BITS) | kind as u32)
    }
    #[inline(always)]
    pub const fn node(n: u32) -> Ref {
        Ref::of(Kind::Node, n)
    }
    #[inline(always)]
    pub const fn head(h: Head) -> Ref {
        Ref::of(Kind::Sym, h as u32)
    }
    pub const fn bool(b: bool) -> Ref {
        if b { Ref::TRUE } else { Ref::FALSE }
    }
    #[inline(always)]
    pub fn kind(self) -> Kind {
        KINDS[(self.0 & KIND_MASK) as usize]
    }
    #[inline(always)]
    pub const fn payload(self) -> u32 {
        self.0 >> KIND_BITS
    }
    /// An inline integer's value.
    #[inline(always)]
    pub const fn int(self) -> i64 {
        (self.0 as i32 >> KIND_BITS) as i64
    }
}

/// A position of the store: what `truncate` returns it to.
#[derive(Clone, Copy)]
pub struct Mark {
    nodes: usize,
    items: usize,
    wide: usize,
    stack: usize,
    syms: usize,
}

#[derive(Clone)]
pub struct Blocks {
    /// Each node's items: its span in `items`.
    ranges: Vec<(u32, u32)>,
    items: Vec<Ref>,
    wide: Vec<u64>,
    pub syms: Syms,
    /// Children of the nodes being built, inner ones above outer ones.
    stack: Vec<Ref>,
}

impl Default for Blocks {
    fn default() -> Self {
        let mut b = Blocks { ranges: Vec::new(), items: Vec::new(), wide: Vec::new(), syms: Syms::default(), stack: Vec::new() };
        HEAD_TEXT.iter().for_each(|h| _ = b.syms.intern(h.as_bytes()));
        b
    }
}

impl Blocks {
    /// The store a `Vm` keeps while its own is lent out (`Vm::with_blocks`): empty, where `default`
    /// would intern the heads.
    pub fn lent() -> Blocks {
        Blocks { ranges: Vec::new(), items: Vec::new(), wide: Vec::new(), syms: Syms::lent(), stack: Vec::new() }
    }
}

mod build;
mod copy;
pub mod read;
pub mod write;
