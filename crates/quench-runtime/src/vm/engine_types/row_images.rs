//! Row kinds as combinator images (`quench_rows::RowImage`): a row's kind word packs what it composes. A row of an
//! opcode's family is a `Leaf` of its opcode and form, a fused pair a `Pair`, a fused run a `Chain`, a row that
//! proves a guard's fact an `Edge`; any other row is `Named` by a digest of its
//! definition. The families are the engine's row macros (`lane_row!`), named here once.

use crate::fnv::{FNV_OFFSET_BASIS, fnv_bytes};
use quench_rows::image::{CHAIN_LINKS, LEAF_FORM_BITS, NO_OP};
use quench_rows::{RowImage, Shape};

/// The families whose instances are one opcode's row: the first const parameter is the opcode.
const LEAF_FAMILIES: [&[u8]; 4] = [
    b"generated_row",
    b"protocol_row",
    b"returning_row",
    b"row_jump",
];
/// The seq families: a fused pair (`fused_rows`) and a fused run (`chain_rows`), each with the links its
/// params lead with, then its settings.
const SEQ_FAMILIES: [(&[u8], usize); 2] = [(b"fused_rows", 2), (b"chain_rows", CHAIN_LINKS)];
/// The quickened operator rows (`operator_row<OP, ACC, OPERATOR, FORM>`): opcode `OP` at accumulator `ACC`
/// and operator `OPERATOR`, specialized on the operand form `FORM` its site proved (`guard(FORM, leaf)`).
const OPERATOR_FAMILY: &[u8] = b"operator_row";
/// The suffixes of a guard's edge rows: a miss, a first run, a refresh.
const EDGE_SUFFIXES: [&[u8]; 3] = [b"_miss", b"_refresh", b"_first"];
/// The family whose form is its accumulator field and site flag, packed exactly (`ACC`, `FLAG`: one byte each).
const GENERATED_FAMILY: u8 = 0;
/// The jump family (`row_jump`): its form is its direction, then its flag.
const JUMP_FAMILY: u8 = 3;
const FLAG_BITS: u32 = u8::BITS;
const FLAG_MASK: u64 = u8::MAX as u64;
/// Where a jump's flag sits in its form: past its direction bit.
const JUMP_FLAG_SHIFT: u32 = 1;
/// A chain link that is absent (`staged::NO_LINK`).
const NO_LINK: u64 = crate::staged::NO_LINK as u64;

const _: () = assert!(
    crate::bytecode::Op::COUNT < NO_OP as usize,
    "an opcode fits a row image's 9 bits"
);

const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut k = 0;
    while k < a.len() {
        if a[k] != b[k] {
            return false;
        }
        k += 1;
    }
    true
}

const fn ends_with(name: &[u8], suffix: &[u8]) -> bool {
    name.len() >= suffix.len() && same(name.split_at(name.len() - suffix.len()).1, suffix)
}

/// Whether row `name` is a guard's edge (`EDGE_SUFFIXES`).
const fn is_edge(name: &[u8]) -> bool {
    let mut k = 0;
    while k < EDGE_SUFFIXES.len() {
        if ends_with(name, EDGE_SUFFIXES[k]) {
            return true;
        }
        k += 1;
    }
    false
}

const fn position(names: &[&[u8]], name: &[u8]) -> Option<usize> {
    let mut k = 0;
    while k < names.len() {
        if same(names[k], name) {
            return Some(k);
        }
        k += 1;
    }
    None
}

/// The high `bits` of `hash`: a digest that fits a field of the image.
const fn fit(hash: u64, bits: u32) -> u64 {
    hash >> (u64::BITS - bits)
}

/// FNV-1a of `params` from `seed`.
const fn digest(seed: u64, params: &[u64]) -> u64 {
    let mut hash = seed;
    let mut p = 0;
    while p < params.len() {
        hash = fnv_bytes(hash, &params[p].to_le_bytes());
        p += 1;
    }
    hash
}

/// The form of leaf family `family`'s instance at `rest` (its parameters after the opcode).
const fn leaf_form(family: u8, rest: &[u64]) -> u64 {
    if family == GENERATED_FAMILY {
        rest[0] << FLAG_BITS | rest[1]
    } else if family == JUMP_FAMILY {
        rest[0] | rest[1] << JUMP_FLAG_SHIFT
    } else {
        fit(digest(FNV_OFFSET_BASIS, rest), LEAF_FORM_BITS)
    }
}

/// The one encoding of a `seq` of leaves as a record (`quench_rows::RowImage::seq`): the first `links` params are
/// its opcodes (`NO_LINK` an absent chain link), the rest its settings, digested.
const fn seq_image(links: usize, params: &[u64]) -> RowImage {
    let (opcodes, settings) = params.split_at(links);
    let mut row = [NO_OP; CHAIN_LINKS];
    let mut k = 0;
    while k < links {
        if opcodes[k] != NO_LINK {
            row[k] = opcodes[k] as u16;
        }
        k += 1;
    }
    RowImage::seq(row.split_at(links).0, digest(FNV_OFFSET_BASIS, settings))
}

/// Feedback collection is a handler choice above the operand class domain.
/// Both twins prove the same class. Their row images differ above the
/// two bytes of the semantic leaf (accumulator and operator).
pub const OPERANDS_NOTED: u8 = u16::BITS as u8;
const NOTED_FORM: u64 = 1 << u16::BITS;
const _: () = assert!(quench_rows::image::GUARD_FORM_BITS > u16::BITS);

/// The operand class bit of operand form `form` (`OPERANDS_*`): each form is one class of operand pair, the bit a
/// `SiteFact::Operands` of an operator site holds.
pub const fn operand_class(form: u8) -> u16 {
    1 << (form & !OPERANDS_NOTED)
}

/// The site fact of an operator row at operand form `form`: the one operand class it was chosen for.
const fn operand_fact(form: u64) -> u32 {
    match quench_rows::specialization::SiteFact::Operands(operand_class(form as u8)).id() {
        Some(id) => id,
        None => panic!("an operand form names a class bit"),
    }
}

/// The image of row `name` at `params`: the word its kind is (`RowKind::of`).
pub(super) const fn image_of(name: &[u8], params: &[u64]) -> RowImage {
    if let (Some(family), [op, rest @ ..]) = (position(&LEAF_FAMILIES, name), params) {
        return RowImage::leaf(family as u8, *op as u16, leaf_form(family as u8, rest));
    }
    let mut seq = 0;
    while seq < SEQ_FAMILIES.len() {
        let (family, links) = SEQ_FAMILIES[seq];
        if same(name, family) {
            return seq_image(links, params);
        }
        seq += 1;
    }
    if let (true, [op, acc, operator, fact]) = (same(name, OPERATOR_FAMILY), params) {
        let feedback = if *fact & OPERANDS_NOTED as u64 == 0 { 0 } else { NOTED_FORM };
        let form = feedback | *acc << FLAG_BITS | *operator;
        return RowImage::guard(*op as u16, operand_fact(*fact), form);
    }
    let named = digest(fnv_bytes(FNV_OFFSET_BASIS, name), params);
    let shape = if is_edge(name) {
        Shape::Edge
    } else {
        Shape::Named
    };
    RowImage::named(shape, named)
}

/// What a leaf row is, read from its image: the queries a rewrite decides by (`RowKind::leaf`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafRow {
    /// Opcode `op`'s generated row at accumulator field `acc` and site flag `flag`.
    Generated { op: u16, acc: u8, flag: u8 },
    /// Opcode `op`'s jump row: its direction and its flag.
    Jump { op: u16, backward: bool, flag: u8 },
    /// Opcode `op`'s row of another family (a protocol or returning row).
    Other { op: u16 },
}

impl super::RowKind {
    /// The leaf this row is, where it is one opcode's row.
    pub const fn leaf(self) -> Option<LeafRow> {
        let Some((family, op, form)) = self.image().as_leaf() else {
            return None;
        };
        Some(match family {
            GENERATED_FAMILY => LeafRow::Generated {
                op,
                acc: (form >> FLAG_BITS) as u8,
                flag: (form & FLAG_MASK) as u8,
            },
            JUMP_FAMILY => LeafRow::Jump {
                op,
                backward: form & 1 != 0,
                flag: ((form >> JUMP_FLAG_SHIFT) & FLAG_MASK) as u8,
            },
            _ => LeafRow::Other { op },
        })
    }
}

/// A generated row's site flag that names no fact (`FLAG_UNREAD`): the row is the plain leaf.
const NO_SITE_FACT: u8 = 0;

impl super::RowKind {
    /// The quickened form this row is, as the combinator it projects: `guard(fact, leaf(op, form))`, `fact` a
    /// `SiteFact::id`. An operator row's fact is its operand class (`SiteFact::Operands`, `Shape::Guard`); a
    /// generated row's, its site flag as the form it was chosen for (`SiteFact::Form`) over the leaf at its accumulator. A row chosen by no site fact is no quickened form.
    pub fn quickened(self) -> Option<quench_rows::Combinator> {
        self.quickened_leaf().map(quench_rows::GuardedLeaf::combinator)
    }

    pub fn quickened_leaf(self) -> Option<quench_rows::GuardedLeaf> {
        use quench_rows::specialization::SiteFact;
        use quench_rows::{GuardedLeaf, RowRef};
        if let Some(key) = self.image().guarded_leaf() {
            return Some(key);
        }
        match self.leaf()? {
            LeafRow::Generated { op, acc, flag } if flag != NO_SITE_FACT => Some(GuardedLeaf {
                fact: SiteFact::Form(u16::from(flag)).id()?,
                leaf: RowRef::new(op, u16::from(acc) << FLAG_BITS),
            }),
            LeafRow::Generated { .. } | LeafRow::Jump { .. } | LeafRow::Other { .. } => None,
        }
    }
}
