//! Leaf forms a round copies at a call site, built on demand and kept per round.

use super::*;

impl<'m, 'a, I: Operators<'a>> LeafPlan<'m, 'a, I> {
    /// The leaf `operator` calls from `caller` in `round`, if it is a call to one.
    pub(super) fn leaf_call(
        &self,
        operator: &Operator<'_>,
        caller: usize,
        round: usize,
    ) -> Option<(usize, std::rc::Rc<Leaf>)> {
        let Operator::Call { function_index } = operator else {
            return None;
        };
        let callee = self.signatures.defined_index(*function_index)?;
        let calls = match *self.rounds[round].kinds.get(callee)? {
            LeafKind::None => return None,
            LeafKind::CallFree => false,
            LeafKind::Calls => true,
        };
        // A call-free body may enter any other function; a calling body only
        // its own call sites.
        ((callee == caller) == calls).then(|| (callee, self.built_leaf(round, callee)))
    }

    /// The form of `callee`, a leaf of `round`, built again from its source when this plan
    /// has not built it: the same form the module's plan decided it was a leaf by.
    fn built_leaf(&self, round: usize, callee: usize) -> std::rc::Rc<Leaf> {
        if let Some(leaf) = self.rounds[round].built.borrow().get(&(callee as u32)) {
            return leaf.clone();
        }
        let leaf = self
            .leaf(round, callee, self.budget)
            .ok()
            .flatten()
            .unwrap_or_else(|| panic!("Wasm leaf {callee} of {} does not build again", self.name));
        let leaf = std::rc::Rc::new(leaf);
        let mut built = self.rounds[round].built.borrow_mut();
        // A module's compile lowers every function, which copies most leaves: the forms
        // held at once stay bounded, and a dropped one is built again when copied again.
        if built.len() >= BUILT_LEAVES {
            built.clear();
        }
        built.insert(callee as u32, leaf.clone());
        leaf
    }
}
