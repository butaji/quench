//! Site facts: what a site was seen to do, and what an edge observed there. The edge checks a `SiteFact` against an
//! `Observed` (`prove_site`), so a specialization is always a checked fact.

use crate::fact::{Int32, Number};
use crate::id::ShapeId;
use crate::lattice::Lattice;
use crate::value::Value;
use crate::proof::{Fact, Holds, sealed::Sealed};

/// The argument positions a call's observed kinds name: one bit per position, the first `ARG_SLOTS` of a call.
pub const ARG_SLOTS: usize = 14;

/// The kinds a call's arguments were seen to hold, one bit per argument position: `numbers` where the argument was a
/// Number (an int32 is one), `int32s` where it was an int32. An observation holds of the call that made it; a site's
/// widened observation keeps only the bits every call it made had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ArgFactBits {
    pub numbers: u32,
    pub int32s: u32,
}

impl ArgFactBits {
    /// No argument proved: the kinds of a call whose arguments are not observed.
    pub const NONE: Self = Self { numbers: 0, int32s: 0 };

    /// The kinds the argument `words` hold, word `k` at position `k`. Positions past `ARG_SLOTS` are not observed.
    pub fn of_words<W: core::borrow::Borrow<u64>>(words: impl IntoIterator<Item = W>) -> Self {
        words.into_iter().take(ARG_SLOTS).enumerate().fold(Self::NONE, |bits, (k, word)| {
            let word = *word.borrow();
            let at = 1 << k;
            let int32 = Value::<Int32>::prove(Value::from_raw(word)).is_some();
            let number = int32 || Value::<Number>::prove(Value::from_raw(word)).is_some();
            Self {
                numbers: bits.numbers | if number { at } else { 0 },
                int32s: bits.int32s | if int32 { at } else { 0 },
            }
        })
    }

    /// Whether argument `k` is observed a Number.
    pub const fn number(self, k: usize) -> bool {
        k < ARG_SLOTS && self.numbers >> k & 1 == 1
    }

    /// Whether argument `k` is observed an int32.
    pub const fn int32(self, k: usize) -> bool {
        k < ARG_SLOTS && self.int32s >> k & 1 == 1
    }
}

/// The bits of every argument position, the domain of `ArgFactBits::BOTTOM`.
const SLOT_MASK: u32 = (1 << ARG_SLOTS) - 1;

/// The kinds of a call's arguments as a lattice: more bits is a lower fact, so observations join by intersection (the
/// bits every observation made) and meet by union.
impl Lattice for ArgFactBits {
    /// Nothing proved: no argument position holds any kind.
    const TOP: Self = Self::NONE;
    /// Every kind at every position: the unit of `join`, so a first observation narrows nothing.
    const BOTTOM: Self = Self { numbers: SLOT_MASK, int32s: SLOT_MASK };

    fn join(self, other: Self) -> Self {
        Self { numbers: self.numbers & other.numbers, int32s: self.int32s & other.int32s }
    }

    fn meet(self, other: Self) -> Self {
        Self { numbers: self.numbers | other.numbers, int32s: self.int32s | other.int32s }
    }
}

/// What a site was seen to do. One lattice for every tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteFact {
    /// The receiver's shape (a layout id): its field offsets are constants under this fact.
    Shape(ShapeId),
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
    /// The arguments of a call: the kinds its arguments were seen to hold (`ArgFactBits`).
    Args(ArgFactBits),
    /// The site's program text is decoded: the one fact a structural row (no operand or receiver seen) rests on.
    Decoded,
}

/// What an edge observed at a site, for a fact to be checked against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Shape(ShapeId),
    Operands(u16),
    Target(u32),
    Int(i32),
    Form(u16),
    IntKinds(u16),
    Args(ArgFactBits),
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
            SiteFact::Args(fact) => matches!(*seen, Observed::Args(seen)
                if fact.numbers & !seen.numbers == 0 && fact.int32s & !seen.int32s == 0),
            SiteFact::Range { signed, bits } => {
                matches!(*seen, Observed::Int(seen) if fits(i64::from(seen), signed, bits))
            }
        }
    }
}

/// The widest bit count a fit check reads; a wider request saturates to this many bits.
const MAX_FIT_BITS: u8 = 32;

fn fits(value: i64, signed: bool, bits: u8) -> bool {
    let bits = u32::from(bits.min(MAX_FIT_BITS));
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
const ARGS: u32 = 7;

/// The payload of an argument fact: its Number bits, then its int32 bits above them. A bit past `ARG_SLOTS` has no id.
const fn args_payload(bits: ArgFactBits) -> u32 {
    let slots = ARG_SLOTS as u32;
    if (bits.numbers | bits.int32s) >> slots != 0 {
        u32::MAX
    } else {
        bits.numbers | bits.int32s << slots
    }
}

impl SiteFact {
    /// The fact as one word, the id a `Proof` and `Facts::holds` name it by: kind in the top three bits, payload below.
    /// Exact: two facts share an id only if they are equal; a payload that does not fit has none.
    pub const fn id(self) -> Option<u32> {
        let (kind, payload) = match self {
            SiteFact::Shape(shape) => (SHAPE, shape.raw()),
            SiteFact::Operands(kinds) => (OPERANDS, kinds as u32),
            SiteFact::Target(target) => (TARGET, target),
            SiteFact::Range { signed, bits } => (RANGE, (signed as u32) << u8::BITS | bits as u32),
            SiteFact::Form(form) => (FORM, form as u32),
            SiteFact::IntKinds(kinds) => (INT_KINDS, kinds as u32),
            SiteFact::Args(bits) => (ARGS, args_payload(bits)),
            SiteFact::Decoded => (DECODED, 0),
        };
        if payload < 1 << PAYLOAD { Some(kind << PAYLOAD | payload) } else { None }
    }

    /// The fact an id names: the exact inverse of `id`, so an id the algebra or an image carries decodes to the one
    /// fact a proof holds.
    pub fn from_id(id: u32) -> Option<Self> {
        let (kind, payload) = (id >> PAYLOAD, id & ((1 << PAYLOAD) - 1));
        Some(match kind {
            SHAPE => SiteFact::Shape(ShapeId::from_raw(payload)),
            OPERANDS => SiteFact::Operands(u16::try_from(payload).ok()?),
            TARGET => SiteFact::Target(payload),
            RANGE if payload >> (u8::BITS + 1) == 0 => {
                SiteFact::Range { signed: payload >> u8::BITS == 1, bits: payload as u8 }
            }
            FORM => SiteFact::Form(u16::try_from(payload).ok()?),
            INT_KINDS => SiteFact::IntKinds(u16::try_from(payload).ok()?),
            ARGS if payload != u32::MAX => SiteFact::Args(args_from_payload(payload)),
            DECODED if payload == 0 => SiteFact::Decoded,
            _ => return None,
        })
    }
}

/// The argument fact a payload names: the exact inverse of `args_payload`.
const fn args_from_payload(payload: u32) -> ArgFactBits {
    let slots = ARG_SLOTS as u32;
    ArgFactBits { numbers: payload & ((1 << slots) - 1), int32s: payload >> slots }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{TAG_NULL, int_bits};

    #[test]
    fn argument_facts_read_only_the_represented_prefix() {
        let mut words = [TAG_NULL; ARG_SLOTS];
        words[0] = 0.5f64.to_bits();
        words[ARG_SLOTS - 1] = int_bits(-1);
        let last = 1 << (ARG_SLOTS - 1);
        let expected = ArgFactBits { numbers: 1 | last, int32s: last };
        assert_eq!(ArgFactBits::of_words(&words[..0]), ArgFactBits::NONE);
        assert_eq!(ArgFactBits::of_words(&words[..]), expected);
        let extra = core::iter::from_fn(|| panic!("read past the argument fact mask"));
        assert_eq!(ArgFactBits::of_words(words.into_iter().chain(extra)), expected);
    }
}
