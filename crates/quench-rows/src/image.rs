//! Row images: a combinator packed in one word, so a lane record names the combinator it runs with no heap and no
//! second column. The word is the record's row kind: the identity a rewrite compares is the combinator itself
//! (SSOT), and every reader asks the image (`RowImage::of`) what a record composes, never its handler.
//!
//! Layout (bit 0 is always set, so no image is the blank word 0):
//! - bits 1..=3: the shape (`Shape`);
//! - a `Leaf`: bits 4..=5 its family, bits 6..=14 its opcode, bits 15..=63 its form (const parameters);
//! - a `Pair`: bits 4..=12 and 13..=21 its two opcodes, bits 22..=63 its settings;
//! - a `Chain`: four 9-bit opcodes from bit 4 (`NO_OP` where a chain is shorter), bits 40..=63 its settings;
//! - a `Named`, `Edge` or `Kernel` row: bits 4..=63 a digest of its definition and parameters.

use crate::{Combinator, RowRef};

/// Bits of an opcode in an image: every opcode table holds fewer than `NO_OP` rows.
pub const OP_BITS: u32 = 9;
/// The opcode an absent chain link packs as.
pub const NO_OP: u16 = (1 << OP_BITS) - 1;
/// The opcode a `RowRef` of a named row carries (no opcode): its form is a digest of its name.
pub const NAMED_OP: u16 = u16::MAX;

const SHAPE_SHIFT: u32 = 1;
const SHAPE_MASK: u64 = (1 << (BODY_SHIFT - SHAPE_SHIFT)) - 1;
const BODY_SHIFT: u32 = 4;
const OP_MASK: u64 = (1 << OP_BITS) - 1;
const FAMILY_BITS: u32 = 2;
const LEAF_OP_SHIFT: u32 = BODY_SHIFT + FAMILY_BITS;
const LEAF_FORM_SHIFT: u32 = LEAF_OP_SHIFT + OP_BITS;
const PAIR_SETTINGS_SHIFT: u32 = BODY_SHIFT + 2 * OP_BITS;
/// The links a chain image holds.
pub const CHAIN_LINKS: usize = 4;
const CHAIN_SETTINGS_SHIFT: u32 = BODY_SHIFT + CHAIN_LINKS as u32 * OP_BITS;
const FORM_MASK: u64 = u16::MAX as u64;
const GUARD_FACT_SHIFT: u32 = BODY_SHIFT + OP_BITS;
const GUARD_FORM_SHIFT: u32 = GUARD_FACT_SHIFT + u32::BITS;
const FACT_MASK: u64 = u32::MAX as u64;
/// The bits a guard's form holds.
pub const GUARD_FORM_BITS: u32 = u64::BITS - GUARD_FORM_SHIFT;
/// The bits a leaf's form holds.
pub const LEAF_FORM_BITS: u32 = u64::BITS - LEAF_FORM_SHIFT;
/// The bits a pair's settings hold.
pub const PAIR_SETTINGS_BITS: u32 = u64::BITS - PAIR_SETTINGS_SHIFT;
/// The bits a chain's settings hold.
pub const CHAIN_SETTINGS_BITS: u32 = u64::BITS - CHAIN_SETTINGS_SHIFT;
/// The bits a named row's digest holds.
pub const NAMED_BITS: u32 = u64::BITS - BODY_SHIFT;

/// The shape of a row: which combinator its record is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Shape {
    /// A row with no opcode of its own (an exit, a call form, a protocol step): a leaf named by its definition.
    Named = 0,
    /// The edge of a guard: the row that proves its fact (a miss, a first run, a refresh) and requickens.
    Edge = 1,
    /// A loop or case kernel's head: its body is the records it runs.
    Kernel = 2,
    /// One staged row of an opcode at a form.
    Leaf = 3,
    /// Two rows as one record: `seq(leaf, leaf)`.
    Pair = 4,
    /// Up to four rows as one record: `seq` of leaves.
    Chain = 5,
    /// One staged row of an opcode specialized on a site fact: `guard(fact, leaf)`, a quickened form.
    Guard = 6,
}

impl Shape {
    const ALL: [Shape; 7] = [
        Shape::Named,
        Shape::Edge,
        Shape::Kernel,
        Shape::Leaf,
        Shape::Pair,
        Shape::Chain,
        Shape::Guard,
    ];
}

/// A combinator packed in a word (`image` module docs): what a record runs, as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RowImage(u64);

impl RowImage {
    /// The image of no row: a blank record's.
    pub const NONE: RowImage = RowImage(0);

    /// The image a row kind word holds.
    pub const fn of(word: u64) -> RowImage {
        RowImage(word)
    }
    pub const fn word(self) -> u64 {
        self.0
    }

    /// A row with no opcode (`Named`, `Edge` or `Kernel`), told apart by `digest`.
    pub const fn named(shape: Shape, digest: u64) -> RowImage {
        Self::pack(shape, digest)
    }
    /// Opcode `op`'s row of family `family` (the definition its instances share) at form `form`.
    pub const fn leaf(family: u8, op: u16, form: u64) -> RowImage {
        let body = (family as u64 & ((1 << FAMILY_BITS) - 1))
            | (op as u64 & OP_MASK) << FAMILY_BITS
            | form << (LEAF_FORM_SHIFT - BODY_SHIFT);
        Self::pack(Shape::Leaf, body)
    }
    /// Opcode `op`'s row at form `form`, specialized on site fact `fact` (a `SiteFact::id`).
    pub const fn guard(op: u16, fact: u32, form: u64) -> RowImage {
        let body = (op as u64 & OP_MASK)
            | (fact as u64) << (GUARD_FACT_SHIFT - BODY_SHIFT)
            | form << (GUARD_FORM_SHIFT - BODY_SHIFT);
        Self::pack(Shape::Guard, body)
    }
    /// The one encoding of `seq` of leaves as a record: `links` are its opcodes in order, two of them a `Pair` and
    /// more a `Chain` (padded with `NO_OP` to `CHAIN_LINKS`). `digest` is the record's settings, fitted to the
    /// shape's settings bits (the high bits of `digest`).
    pub const fn seq(links: &[u16], digest: u64) -> RowImage {
        let (shape, count, settings_shift, settings_bits) = if links.len() == 2 {
            (Shape::Pair, 2, PAIR_SETTINGS_SHIFT, PAIR_SETTINGS_BITS)
        } else {
            (Shape::Chain, CHAIN_LINKS, CHAIN_SETTINGS_SHIFT, CHAIN_SETTINGS_BITS)
        };
        let mut body = (digest >> (u64::BITS - settings_bits)) << (settings_shift - BODY_SHIFT);
        let mut k = 0;
        while k < count {
            let op = if k < links.len() { links[k] } else { NO_OP };
            body |= (op as u64 & OP_MASK) << (k as u32 * OP_BITS);
            k += 1;
        }
        Self::pack(shape, body)
    }

    const fn pack(shape: Shape, body: u64) -> RowImage {
        RowImage(1 | (shape as u64) << SHAPE_SHIFT | body << BODY_SHIFT)
    }

    /// The shape; `None` for `NONE`.
    pub const fn shape(self) -> Option<Shape> {
        if self.0 == 0 {
            return None;
        }
        let tag = ((self.0 >> SHAPE_SHIFT) & SHAPE_MASK) as usize;
        if tag < Shape::ALL.len() {
            Some(Shape::ALL[tag])
        } else {
            None
        }
    }

    const fn op_at(self, shift: u32) -> u16 {
        ((self.0 >> shift) & OP_MASK) as u16
    }

    /// A leaf's family, opcode and form.
    pub const fn as_leaf(self) -> Option<(u8, u16, u64)> {
        match self.shape() {
            Some(Shape::Leaf) => Some((
                ((self.0 >> BODY_SHIFT) & ((1 << FAMILY_BITS) - 1)) as u8,
                self.op_at(LEAF_OP_SHIFT),
                self.0 >> LEAF_FORM_SHIFT,
            )),
            None | Some(Shape::Named | Shape::Edge | Shape::Kernel | Shape::Pair | Shape::Chain | Shape::Guard) => None,
        }
    }
    /// A guard's opcode, fact and form.
    pub const fn as_guard(self) -> Option<(u16, u32, u64)> {
        match self.shape() {
            Some(Shape::Guard) => Some((
                self.op_at(BODY_SHIFT),
                ((self.0 >> GUARD_FACT_SHIFT) & FACT_MASK) as u32,
                self.0 >> GUARD_FORM_SHIFT,
            )),
            None | Some(Shape::Named | Shape::Edge | Shape::Kernel | Shape::Leaf | Shape::Pair | Shape::Chain) => None,
        }
    }
    /// A pair's two opcodes.
    pub const fn as_pair(self) -> Option<(u16, u16)> {
        match self.shape() {
            Some(Shape::Pair) => Some((self.op_at(BODY_SHIFT), self.op_at(BODY_SHIFT + OP_BITS))),
            None | Some(Shape::Named | Shape::Edge | Shape::Kernel | Shape::Leaf | Shape::Chain | Shape::Guard) => None,
        }
    }
    /// A chain's links (`NO_OP` past its end).
    pub const fn as_chain(self) -> Option<[u16; CHAIN_LINKS]> {
        match self.shape() {
            Some(Shape::Chain) => {
                let mut links = [NO_OP; CHAIN_LINKS];
                let mut k = 0;
                while k < CHAIN_LINKS {
                    links[k] = self.op_at(BODY_SHIFT + k as u32 * OP_BITS);
                    k += 1;
                }
                Some(links)
            }
            None | Some(Shape::Named | Shape::Edge | Shape::Kernel | Shape::Leaf | Shape::Pair | Shape::Guard) => None,
        }
    }

    /// Whether this is opcode `op`'s leaf of `family` at a form `form` accepts.
    pub fn is_leaf_of(self, family: u8, op: u16, form: impl Fn(u64) -> bool) -> bool {
        match self.as_leaf() {
            Some((f, o, k)) => f == family && o == op & OP_MASK as u16 && form(k),
            None => false,
        }
    }

    /// The `RowRef` of a leaf: its opcode and form (the form's low bits, which tell its instances apart).
    const fn leaf_ref(op: u16, form: u64) -> RowRef {
        RowRef::new(op, (form & FORM_MASK) as u16)
    }
    const fn named_ref(self) -> RowRef {
        RowRef::new(NAMED_OP, ((self.0 >> BODY_SHIFT) & FORM_MASK) as u16)
    }

    pub fn guarded_leaf(self) -> Option<crate::GuardedLeaf> {
        let (op, fact, form) = self.as_guard()?;
        Some(crate::GuardedLeaf { fact, leaf: Self::leaf_ref(op, form) })
    }

    /// The combinator this image packs: a leaf, `seq` of leaves for a pair or chain, `loop_` over a head.
    pub fn combinator(self) -> Combinator {
        match self.shape() {
            None => Combinator::id(),
            Some(Shape::Named | Shape::Edge) => Combinator::leaf(self.named_ref()),
            Some(Shape::Kernel) => Combinator::loop_(0, 1, Combinator::leaf(self.named_ref())),
            Some(Shape::Leaf) => {
                let (_, op, form) = self.as_leaf().expect("a leaf image");
                Combinator::leaf(Self::leaf_ref(op, form))
            }
            Some(Shape::Guard) => self.guarded_leaf().expect("a guard image").combinator(),
            Some(Shape::Pair) => {
                let (a, b) = self.as_pair().expect("a pair image");
                [a, b].into_iter().map(|op| Combinator::leaf(Self::leaf_ref(op, 0))).collect()
            }
            Some(Shape::Chain) => self
                .as_chain()
                .expect("a chain image")
                .into_iter()
                .filter(|op| *op != NO_OP)
                .map(|op| Combinator::leaf(Self::leaf_ref(op, 0)))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Test;

    #[test]
    fn images_round_trip() {
        let leaf = RowImage::leaf(1, 300, 0x0102);
        assert_eq!(leaf.shape(), Some(Shape::Leaf));
        assert_eq!(leaf.as_leaf(), Some((1, 300, 0x0102)));
        assert!(leaf.is_leaf_of(1, 300, |form| form == 0x0102));
        let pair = RowImage::seq(&[7, 9], 5);
        assert_eq!(pair.as_pair(), Some((7, 9)));
        let chain = RowImage::seq(&[1, 2, 3], 0);
        assert_eq!(chain.as_chain(), Some([1, 2, 3, NO_OP]));
        assert_eq!(RowImage::NONE.shape(), None);
        let guard = RowImage::guard(65, 5, 0x0301);
        let key = crate::GuardedLeaf { fact: 5, leaf: RowRef::new(65, 0x0301) };
        assert_eq!(guard.guarded_leaf(), Some(key));
        assert_eq!(key.combinator().guarded_leaf(), Some(key));
        assert_eq!(Combinator::guard(5, key.combinator()).guarded_leaf(), None);
        assert_eq!(leaf.guarded_leaf(), None);
        assert_eq!(guard.as_guard(), Some((65, 5, 0x0301)));
        assert!(matches!(
            guard.combinator(),
            Combinator::Branch { test: Test::Fact(5), .. }
        ));
        assert_ne!(RowImage::named(Shape::Edge, 1).word(), 0);
    }

    #[test]
    fn images_are_their_combinators() {
        let pair = RowImage::seq(&[7, 9], 5).combinator();
        let seq = Combinator::seq(
            Combinator::leaf(RowRef::new(7, 0)),
            Combinator::leaf(RowRef::new(9, 0)),
        );
        assert_eq!(pair, seq);
        let chain = RowImage::seq(&[1, 2, 3], 0).combinator();
        let mut rows = Vec::new();
        chain.rows(&mut rows);
        assert_eq!(
            rows.iter().map(|row| row.op).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(matches!(
            RowImage::named(Shape::Kernel, 3).combinator(),
            Combinator::Loop { .. }
        ));
    }
}
