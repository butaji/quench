//! Stable inputs to specialized code: the stamps a body's publication records for the facts it relies on.
//! The program store owns root lifetimes separately from heap subscriptions.

use super::{LaneDependencies, StableFacts};
use crate::code_dependencies;
use crate::tier_surface as heap;
use crate::vm::program_store::ProgramId;
use crate::vm::tier_queries::FactWatch;
use quench_rows::{Dep, Stamps};

/// Records the shapes whose departure retires code (`Dep::shape`), shared by lane bodies and OSR regions; whether all
/// of them hold.
pub(in crate::vm::engine_types) fn record_departures(
    departures: &[Dep],
    facts: &FactWatch<'_>,
    stamps: &mut Stamps,
) -> bool {
    departures.iter().all(|shape| {
        stamps.admit(facts.record_shape(quench_edge::ShapeId::from_raw(shape.index())))
    })
}

impl StableFacts {
    /// Records the prototype chains the body walks. A walk can mark a new prototype and advance the generation of a
    /// stamp already recorded, so every chain is walked before any other fact is recorded (`record_rest`).
    fn record_chains(&self, facts: &mut FactWatch<'_>, stamps: &mut Stamps) {
        self.chains
            .iter()
            .copied()
            .chain(self.instanceofs.iter().map(|fact| fact.chain))
            .for_each(|chain| stamps.extend(facts.record_prototype_chain(chain).as_slice().iter().copied()));
    }

    /// Records the facts a body folds, after every chain walk; whether all of them hold.
    fn record_rest(&self, facts: &FactWatch<'_>, stamps: &mut Stamps) -> bool {
        self.record_prototypes(facts, stamps)
            && self.shapes.iter().all(|shape| stamps.admit(facts.record_shape(quench_edge::ShapeId::from_raw(*shape))))
            && self.globals.iter().all(|global| stamps.admit(heap::record_global_value(*global)))
            && self.layouts.iter().all(|layout| stamps.admit(heap::record_global_layout(*layout)))
            && self.slots.iter().all(|slot| stamps.admit(facts.record_slot_observation(*slot)))
            && self.record_flags(stamps)
    }

    /// Records the holders' values and the `instanceof` facts, which read a holder's value and its constructor's slot.
    fn record_prototypes(&self, facts: &FactWatch<'_>, stamps: &mut Stamps) -> bool {
        self.holders
            .iter()
            .for_each(|holder| stamps.push(heap::record_prototype_values(quench_edge::ShapeId::from_raw(*holder))));
        self.instanceofs.iter().all(|fact| {
            let holds = stamps.admit(facts.record_slot_observation(fact.slot_dependency()))
                && stamps.admit(facts.record_shape(fact.shape));
            stamps.push(heap::record_prototype_values(quench_edge::ShapeId::from_raw(fact.holder)));
            holds
        })
    }

    /// Records the feedback sites, the integrity, typed views and `this` trust the body folded.
    fn record_flags(&self, stamps: &mut Stamps) -> bool {
        self.sites
            .iter()
            .for_each(|site| stamps.push(code_dependencies::site_feedback_stamp(*site)));
        if self.integrity {
            stamps.push(code_dependencies::integrity_stamp());
        }
        if self.views {
            stamps.push(heap::record_typed_views());
        }
        !self.this_trust || stamps.admit(heap::record_this_trust())
    }
}

impl LaneDependencies {
    fn visit_stable(
        &self,
        stable: &StableFacts,
        visit: &mut impl FnMut(&StableFacts) -> bool,
    ) -> bool {
        visit(stable)
            && self
                .callees
                .iter()
                .all(|callee| callee.dependencies.visit_stable(&callee.stable, visit))
    }

    /// Records the stamps of the facts the body and its direct callees rely on, into `stamps`; whether all of them hold.
    /// Field loads and departures already include callees in `LaneDependencies::of`, so the callees' own facts are
    /// visited once through `visit_stable`. Every chain walk comes first, as `StableFacts::record_chains` orders it.
    #[must_use]
    pub fn record(&self, stable: &StableFacts, facts: &mut FactWatch<'_>, stamps: &mut Stamps) -> bool {
        self.visit_stable(stable, &mut |body| {
            body.record_chains(facts, stamps);
            true
        }) && self.record_own(facts, stamps)
            && self.visit_stable(stable, &mut |body| body.record_rest(facts, stamps))
    }

    /// Records the body's own field caches and departures, which `Dep`s name, and its slot observations, which
    /// resolve their owner when recorded (`FactWatch::record_slot_observation`).
    fn record_own(&self, facts: &FactWatch<'_>, stamps: &mut Stamps) -> bool {
        self.field_caches
            .iter()
            .for_each(|cache| stamps.push(code_dependencies::current_stamp(*cache)));
        self.slots.iter().all(|slot| stamps.admit(facts.record_slot_observation(*slot)))
            && record_departures(&self.departure_shapes, facts, stamps)
    }

    /// Programs whose root constants were folded, in first-use order.
    pub fn root_programs(&self, stable: &StableFacts) -> Vec<ProgramId> {
        let mut programs = Vec::new();
        self.visit_stable(stable, &mut |body| {
            if let Some(program) = body.root_program
                && !programs.contains(&program)
            {
                programs.push(program);
            }
            true
        });
        programs
    }
}
