//! Specialization as one shared abstraction: what a site has been proven to see (its shape, its operand kinds, its
//! call target, its integer range), bound to the dependency and generation it rests on. The interpreter's quickened
//! forms, its inline caches, the b-jit, the u-jit and AOT all read a site's `Specialization`; none keeps its own
//! feedback, memo or site table. `observe` is the only constructor: it stamps a fact an edge proved (`prove_site`)
//! with the registry's current generation, so a specialization is a proof, a snapshot is built from
//! specializations (`Specialization::proof`), and a change to its dependency retires every entry built on it.
//! The site facts themselves (`SiteFact`, `Observed`) are quench-edge's, re-exported here.

pub use quench_edge::{Observed, SiteFact};

use crate::binding::{Dep, Proven, Stamp};
use crate::region::Instr;
use crate::registry::Registry;
use crate::snapshot::Proof;

/// A site: what a specialization is about. An instruction of a function, or an inline-cache site of a program (the
/// per-program cache index a field cache and the b-jit's decoder key loads by, shared by every function that runs it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Site {
    Instr(Instr),
    Cache { program: u32, site: u32 },
}

impl Site {
    pub const fn instr(instr: Instr) -> Self {
        Site::Instr(instr)
    }
    pub const fn cache(program: u32, site: u32) -> Self {
        Site::Cache { program, site }
    }
}

impl From<Instr> for Site {
    fn from(instr: Instr) -> Self {
        Site::Instr(instr)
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

/// The one constructor of `Specialization`: stamps the proof of a site's fact with `dependency`'s current generation.
/// The proof comes only from an edge's mint, so a specialization is always a checked fact.
pub fn observe(
    registry: &impl Registry,
    site: impl Into<Site>,
    dependency: Dep,
    proven: Proven<SiteFact>,
) -> Option<Specialization> {
    let fact = proven.fact();
    let id = fact.id()?;
    let stamp = Stamp {
        dependency,
        generation: registry.generation(dependency),
    };
    Some(Specialization {
        site: site.into(),
        fact,
        proof: Proof::new(id, proven, stamp),
    })
}

/// The argument kinds a call site's observation holds (`SiteFact::Args`), the `seen` a keyed body's `ArgFacts` takes:
/// none where the site was never observed, or its observation names no argument kinds.
pub fn observed_args(observed: Option<&Specialization>) -> quench_facts::call_facts::ArgFactBits {
    match observed.map(Specialization::fact) {
        Some(SiteFact::Args(bits)) => bits,
        _ => quench_facts::call_facts::ArgFactBits::NONE,
    }
}
