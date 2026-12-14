//! Specialization as one shared abstraction: what a site has been proven to see (its shape, its operand kinds, its
//! call target, its integer range), bound to the dependency and generation it rests on. The interpreter's quickened
//! forms, its inline caches, the b-jit, the u-jit and AOT all read a site's `Specialization`; none keeps its own
//! feedback, memo or site table. `observe` is the only constructor: it checks the fact at an edge (`Edge::check`) and
//! stamps it with the registry's current generation, so a specialization is a proof, a snapshot is built from
//! specializations (`Specialization::proof`), and a change to its dependency retires every entry built on it.

use crate::binding::{Dep, Edge, Fact, Stamp};
use crate::region::Instr;
use crate::registry::Registry;
use crate::snapshot::Proof;

/// A site: the instruction a specialization is about.
pub type Site = Instr;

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
}

/// What an edge observed at a site, for a fact to be checked against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Shape(u32),
    Operands(u16),
    Target(u32),
    Int(i32),
}

impl Fact for SiteFact {
    type Subject = Observed;
    fn holds(self, seen: &Observed) -> bool {
        match (self, *seen) {
            (SiteFact::Shape(fact), Observed::Shape(seen))
            | (SiteFact::Target(fact), Observed::Target(seen)) => fact == seen,
            (SiteFact::Operands(fact), Observed::Operands(seen)) => fact & seen == seen,
            (SiteFact::Range { signed, bits }, Observed::Int(seen)) => {
                fits(i64::from(seen), signed, bits)
            }
            _ => false,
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
const PAYLOAD: u32 = 30;

impl SiteFact {
    /// The fact as one word, the id a `Proof` and `Facts::holds` name it by: kind in the top two bits, payload below.
    /// Exact: two facts share an id only if they are equal; a payload that does not fit has none.
    pub fn id(self) -> Option<u32> {
        let (kind, payload) = match self {
            SiteFact::Shape(shape) => (0, shape),
            SiteFact::Operands(kinds) => (1, u32::from(kinds)),
            SiteFact::Target(target) => (2, target),
            SiteFact::Range { signed, bits } => (3, u32::from(signed) << 8 | u32::from(bits)),
        };
        (payload < 1 << PAYLOAD).then_some(kind << PAYLOAD | payload)
    }
}

/// A site's proven fact and the stamp it rests on. No public constructor: `observe` makes it.
///
/// ```compile_fail,E0451
/// use quench_rows::specialization::{SiteFact, Specialization};
/// let _ = Specialization { site: todo!(), fact: SiteFact::Shape(1), proof: todo!() };
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Specialization {
    site: Site,
    fact: SiteFact,
    proof: Proof,
}

impl Specialization {
    pub const fn site(&self) -> Site {
        self.site
    }
    pub const fn fact(&self) -> SiteFact {
        self.fact
    }
    /// The proof a snapshot carries: the fact's id and the stamp `install` checks.
    pub const fn proof(&self) -> Proof {
        self.proof
    }
    pub fn stamp(&self) -> Stamp {
        self.proof.stamp()
    }
}

/// The edge: checks `fact` against what `site` saw and, if it holds, stamps it with `dependency`'s current
/// generation. The only constructor of `Specialization`.
pub fn observe(
    edge: &Edge<'_>,
    registry: &impl Registry,
    site: Site,
    dependency: Dep,
    fact: SiteFact,
    seen: &Observed,
) -> Option<Specialization> {
    let id = fact.id()?;
    let proven = edge.check(fact, seen)?;
    let stamp = Stamp {
        dependency,
        generation: registry.generation(dependency),
    };
    Some(Specialization {
        site,
        fact,
        proof: Proof::new(id, proven, stamp),
    })
}
