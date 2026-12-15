//! Specialization as one shared abstraction: what a site has been proven to see (its shape, its operand kinds, its
//! call target, its integer range), bound to the dependency and generation it rests on. The interpreter's quickened
//! forms, its inline caches, the b-jit, the u-jit and AOT all read a site's `Specialization`; none keeps its own
//! feedback, memo or site table. `observe` is the only constructor: it stamps a fact an edge proved (`prove_site`)
//! with the registry's current generation, so a specialization is a proof, a snapshot is built from
//! specializations (`Snapshot::single`), and a change to its dependency retires every entry built on it.
//! The site facts themselves (`SiteFact`, `Observed`) are quench-edge's, re-exported here.

pub use quench_edge::{Observed, SiteFact};

use crate::binding::{Dep, Proven, Stamp};
use crate::guard::{Assumes, Discharge};
use crate::region::Instr;
use crate::registry::Registry;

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

/// A site and its one stamped fact. Only an edge observation can project a cacheable specialization.
/// Copying the cache entry never copies the linear evidence needed for a rewrite.
///
/// ```compile_fail,E0451
/// use quench_rows::specialization::{SiteFact, Specialization};
/// let _ = Specialization { site: todo!(), fact: SiteFact::Target(1), stamp: todo!() };
/// ```
///
/// ```compile_fail,E0599
/// use quench_rows::{Specialization, guard::{Cons, Nil, Shape}};
/// fn rewrite(cached: Specialization) { cached.discharge::<Cons<Shape, Nil>>(); }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Specialization<F = SiteFact> {
    site: Site,
    fact: F,
    stamp: Stamp,
}

impl<F> Specialization<F> {
    pub const fn site(&self) -> Site {
        self.site
    }
    pub const fn stamp(&self) -> Stamp {
        self.stamp
    }
}

impl Specialization {
    pub const fn fact(&self) -> SiteFact {
        self.fact
    }
}

/// A checked site before projection. Its edge proof retains the subject for guard discharge.
pub type Observation = Specialization<Proven<SiteFact>>;

impl Observation {
    pub fn specialization(&self) -> Specialization {
        Specialization { site: self.site, fact: *self.fact.fact(), stamp: self.stamp }
    }

    /// The specialization by value, for a caller that keeps it past the observation.
    pub fn into_specialization(self) -> Specialization {
        self.specialization()
    }

    /// The token of a rewrite that assumes the facts `N`, where the observed proof discharges them (`Discharge`).
    pub fn discharge<N: Discharge>(&self) -> Option<Assumes<N>> {
        N::discharge(std::slice::from_ref(&self.fact))
    }
}

/// The one constructor of `Specialization`: stamps the proof of a site's fact with `dependency`'s current generation.
/// The proof comes only from an edge's mint, so a specialization is always a checked fact.
pub fn observe(
    registry: &impl Registry,
    site: impl Into<Site>,
    dependency: Dep,
    proven: Proven<SiteFact>,
) -> Option<Observation> {
    // Only facts the residual image can name are eligible.
    proven.fact().id()?;
    Some(Observation {
        site: site.into(),
        fact: proven,
        stamp: Stamp::at(dependency, registry),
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
