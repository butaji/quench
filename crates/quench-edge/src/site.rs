//! Site facts: what a site was seen to do, and what an edge observed there. The edge checks a `SiteFact` against an
//! `Observed` (`prove_site`), so a specialization is always a checked fact.

use crate::proof::{Fact, Holds, sealed::Sealed};

/// What a site was seen to do. One lattice for every tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteFact {
    /// The receiver's shape (a layout id): its field offsets are constants under this fact.
    Shape(u32),
    /// The operands' kinds, one class bit each: a site that saw only these classes.
    Operands(u16),
    /// The one callee the site calls.
    Target(u32),
    /// The site's integer result fits `bits` bits, signed or not: the representation a residual may keep it in.
    Range { signed: bool, bits: u8 },
    /// The storage form the site's receiver was seen in (a row family's form index: flat, inline, behind extras):
    /// a quickened field row's fact.
    Form(u16),
    /// The site's operands that the int32 solve proves int32, one bit per operand (bit 0 the left, bit 1 the right):
    /// a proven operator or comparison row's fact.
    IntKinds(u16),
    /// The site's program text is decoded: the one fact a structural row (no operand or receiver seen) rests on.
    Decoded,
}

/// What an edge observed at a site, for a fact to be checked against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Shape(u32),
    Operands(u16),
    Target(u32),
    Int(i32),
    Form(u16),
    IntKinds(u16),
    Decoded,
}

impl Sealed for SiteFact {}

impl Fact for SiteFact {
    type Subject = Observed;
}

impl Holds for SiteFact {
    fn holds(&self, seen: &Observed) -> bool {
        match *self {
            SiteFact::Decoded => matches!(*seen, Observed::Decoded),
            SiteFact::Shape(fact) => matches!(*seen, Observed::Shape(seen) if fact == seen),
            SiteFact::Target(fact) => matches!(*seen, Observed::Target(seen) if fact == seen),
            SiteFact::Form(fact) => matches!(*seen, Observed::Form(seen) if fact == seen),
            SiteFact::IntKinds(fact) => matches!(*seen, Observed::IntKinds(seen) if fact & seen == fact),
            SiteFact::Operands(fact) => matches!(*seen, Observed::Operands(seen) if fact & seen == seen),
            SiteFact::Range { signed, bits } => {
                matches!(*seen, Observed::Int(seen) if fits(i64::from(seen), signed, bits))
            }
        }
    }
}

fn fits(value: i64, signed: bool, bits: u8) -> bool {
    let bits = u32::from(bits.min(32));
    if signed {
        let half = 1i64 << (bits.max(1) - 1);
        (-half..half).contains(&value)
    } else {
        (0..1i64 << bits).contains(&value)
    }
}

/// Bits of a fact id below its kind: a shape or target id past them has no id, so it is never proven.
const PAYLOAD: u32 = 29;
/// The kinds of fact, in the bits above the payload.
const SHAPE: u32 = 0;
const OPERANDS: u32 = 1;
const TARGET: u32 = 2;
const RANGE: u32 = 3;
const FORM: u32 = 4;
const INT_KINDS: u32 = 5;
const DECODED: u32 = 6;

impl SiteFact {
    /// The fact as one word, the id a `Proof` and `Facts::holds` name it by: kind in the top two bits, payload below.
    /// Exact: two facts share an id only if they are equal; a payload that does not fit has none.
    pub const fn id(self) -> Option<u32> {
        let (kind, payload) = match self {
            SiteFact::Shape(shape) => (SHAPE, shape),
            SiteFact::Operands(kinds) => (OPERANDS, kinds as u32),
            SiteFact::Target(target) => (TARGET, target),
            SiteFact::Range { signed, bits } => (RANGE, (signed as u32) << u8::BITS | bits as u32),
            SiteFact::Form(form) => (FORM, form as u32),
            SiteFact::IntKinds(kinds) => (INT_KINDS, kinds as u32),
            SiteFact::Decoded => (DECODED, 0),
        };
        if payload < 1 << PAYLOAD { Some(kind << PAYLOAD | payload) } else { None }
    }

    /// The fact an id names: the exact inverse of `id`, so an id the algebra or an image carries decodes to the one
    /// fact a proof holds.
    pub fn from_id(id: u32) -> Option<Self> {
        let (kind, payload) = (id >> PAYLOAD, id & ((1 << PAYLOAD) - 1));
        Some(match kind {
            SHAPE => SiteFact::Shape(payload),
            OPERANDS => SiteFact::Operands(u16::try_from(payload).ok()?),
            TARGET => SiteFact::Target(payload),
            RANGE if payload >> (u8::BITS + 1) == 0 => {
                SiteFact::Range { signed: payload >> u8::BITS == 1, bits: payload as u8 }
            }
            FORM => SiteFact::Form(u16::try_from(payload).ok()?),
            INT_KINDS => SiteFact::IntKinds(u16::try_from(payload).ok()?),
            DECODED if payload == 0 => SiteFact::Decoded,
            _ => return None,
        })
    }
}
