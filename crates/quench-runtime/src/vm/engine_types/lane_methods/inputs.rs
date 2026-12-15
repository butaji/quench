//! Stable inputs to specialized code. Expand compact facts at publication only.
//! The program store owns root lifetimes separately from heap subscriptions.

use super::{LaneDependencies, StableFacts};
use crate::code_dependencies::{DependentCode, PrototypeChain, SlotDependency};
use crate::heap::{GlobalFact, GlobalLayoutFact};
use crate::vm::program_store::ProgramId;
use crate::vm::tier_queries::FactWatch;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Chain(PrototypeChain),
    PrototypeValue(u32),
    Slot(SlotDependency),
    Shape(u32),
    Global(GlobalFact),
    Layout(GlobalLayoutFact),
    Site(u32),
    Argument(quench_rows::Dep),
    FieldCache(u32),
    Integrity,
    Views,
    ThisTrust,
}

impl StableFacts {
    /// Walking a chain can mark a new prototype and retire earlier readers.
    /// Finish all chain walks before publishing the values read through them.
    fn inputs(&self) -> impl Iterator<Item = Input> + '_ {
        self.chains
            .iter()
            .copied()
            .chain(self.instanceofs.iter().map(|fact| fact.chain))
            .map(Input::Chain)
            .chain(self.holders.iter().copied().map(Input::PrototypeValue))
            .chain(self.instanceofs.iter().flat_map(|fact| {
                [
                    Input::Slot(fact.slot_dependency()),
                    Input::Shape(fact.shape),
                    Input::PrototypeValue(fact.holder),
                ]
            }))
            .chain(self.shapes.iter().copied().map(Input::Shape))
            .chain(self.globals.iter().copied().map(Input::Global))
            .chain(self.layouts.iter().copied().map(Input::Layout))
            .chain(self.slots.iter().copied().map(Input::Slot))
            .chain(self.sites.iter().copied().map(Input::Site))
            .chain(self.integrity.then_some(Input::Integrity))
            .chain(self.arguments.iter().copied().map(Input::Argument))
            .chain(self.views.then_some(Input::Views))
            .chain(self.this_trust.then_some(Input::ThisTrust))
    }
}

impl Input {
    fn subscribe(self, code: &Rc<dyn DependentCode>, facts: &mut FactWatch<'_>) -> bool {
        use crate::tier_surface as heap;
        match self {
            Self::Chain(chain) => facts.subscribe_prototype_chain(chain, code),
            Self::PrototypeValue(holder) => heap::subscribe_prototype_values(holder, code),
            Self::Slot(slot) => facts.subscribe_slot_observation(slot, code),
            Self::Shape(shape) => facts.subscribe_shape(shape, code),
            Self::Global(global) => heap::subscribe_global_value(global, code),
            Self::Layout(layout) => heap::subscribe_global_layout(layout, code),
            Self::Site(site) => crate::code_dependencies::subscribe_site_feedback(site, code),
            Self::Argument(dependency) => crate::code_dependencies::subscribe_argument_observation(dependency, code),
            Self::FieldCache(site) => crate::code_dependencies::subscribe_field_cache(site, code),
            Self::Integrity => crate::code_dependencies::subscribe_integrity(code),
            Self::Views => heap::subscribe_typed_views(code),
            Self::ThisTrust => heap::subscribe_this_trust(code),
        }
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

    /// A refused subscription prevents publication. Field loads and departures
    /// already include callees in LaneDependencies::of, so visit those once.
    #[must_use]
    pub fn subscribe(
        &self,
        stable: &StableFacts,
        code: &Rc<dyn DependentCode>,
        facts: &mut FactWatch<'_>,
    ) -> bool {
        let mut subscribe = |input: Input| input.subscribe(code, facts);
        self.slots
            .iter()
            .copied()
            .map(Input::Slot)
            .chain(self.departure_shapes.iter().copied().map(Input::Shape))
            .chain(self.field_caches.iter().copied().map(Input::FieldCache))
            .all(&mut subscribe)
            && self.visit_stable(stable, &mut |body| body.inputs().all(&mut subscribe))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_dependencies::InstanceofFact;

    #[test]
    fn folded_inputs_expand_in_publication_order() {
        assert_eq!(StableFacts::default().inputs().next(), None);
        let fact = InstanceofFact {
            link: 1,
            shape: 2,
            slot: 3,
            holder: 4,
            chain: PrototypeChain { link: 5, depth: 1 },
        };
        let stable = StableFacts {
            holders: Box::new([6]),
            instanceofs: Box::new([fact]),
            sites: Box::new([7]),
            views: true,
            this_trust: true,
            ..Default::default()
        };
        assert!(stable.inputs().eq([
            Input::Chain(fact.chain),
            Input::PrototypeValue(6),
            Input::Slot(fact.slot_dependency()),
            Input::Shape(2),
            Input::PrototypeValue(4),
            Input::Site(7),
            Input::Views,
            Input::ThisTrust,
        ]));
        let mut visited = 0;
        assert!(!stable.inputs().all(|input| {
            visited += 1;
            input != Input::Shape(2)
        }));
        assert_eq!(visited, 4);
    }
}
