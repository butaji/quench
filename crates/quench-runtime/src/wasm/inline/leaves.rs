//! Leaf forms a round copies at a call site, built on demand and kept per round.

use super::*;

impl LeafKind {
    /// Collapse a forwarding path once. Marking each visited edge as a
    /// real call makes cycles stop without recursion or a depth heuristic.
    pub(super) fn resolve_forwards(kinds: &mut [Self]) {
        let mut path = Vec::new();
        for start in 0..kinds.len() {
            let mut at = start;
            while let Self::Forward(next) = kinds[at] {
                path.push(at);
                kinds[at] = Self::Calls;
                at = next as usize;
            }
            if kinds[at] == Self::CallFree {
                for &index in &path {
                    kinds[index] = Self::Forward(at as u32);
                }
            }
            path.clear();
        }
    }
}

impl<'m, 'a, I: Operators<'a>> LeafPlan<'m, 'a, I> {
    /// The validated body must pass every parameter exactly once, in
    /// order, with no intervening effects or change of result signature.
    pub(super) fn forwarded(&self, index: usize, arity: usize) -> Option<u32> {
        let mut ops = self.sources.operators(index).ok()?.into_iter();
        for param in 0..arity {
            let Operator::LocalGet { local_index } = ops.next()?.ok()? else { return None };
            if local_index as usize != param { return None }
        }
        let Operator::Call { function_index } = ops.next()?.ok()? else { return None };
        let target = self.signatures.defined_index(function_index)?;
        if !matches!(ops.next(), Some(Ok(Operator::End))) || ops.next().is_some()
            || self.signatures.defined_signature(index)? != self.signatures.defined_signature(target)?
        {
            return None;
        }
        target.try_into().ok()
    }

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
        let mut callee = self.signatures.defined_index(*function_index)?;
        let calls = match *self.rounds[round].kinds.get(callee)? {
            LeafKind::None => return None,
            LeafKind::CallFree => false,
            LeafKind::Forward(target) => {
                callee = target as usize;
                false
            }
            LeafKind::Calls if round < SELF_ROUNDS => true,
            LeafKind::Calls => return None,
        };
        // A call-free body may enter any other function; a calling body only
        // its own call sites.
        ((callee == caller) == calls).then(|| (callee, self.built_leaf(round, callee)))
    }

    /// The form of `callee`, a leaf of `round`, built again from its source when this plan
    /// has not built it: the same form the module's plan decided it was a leaf by.
    fn built_leaf(&self, round: usize, callee: usize) -> std::rc::Rc<Leaf> {
        if let Some(leaf) = self.rounds[round].built.borrow().get(callee) {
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
        built.insert(callee, leaf.clone());
        leaf
    }
}
