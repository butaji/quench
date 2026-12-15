//! The activation a closure's environment reads resolve to: which environment
//! `distance` levels out binds the variables, and whether `this` is lexical there.

use super::*;

impl ClosureReads {
    /// The activation `distance` environments out from `function` that binds its variables,
    /// with its reads and whether `this` resolves lexically through the arrows between them.
    /// An arrow resolves `this` through its chain up to the first enclosing non-arrow,
    /// whose activation binds it (`Function::activation_bindings_observable`).
    pub(super) fn demand_owner(
        &self,
        function: u32,
        distance: u32,
    ) -> Option<(u32, &FunctionReads, bool)> {
        let mut owner = function;
        let mut lexical_this = self.functions.get(function as usize)?.kind.is_arrow();
        for level in 0..distance {
            if level != 0 {
                lexical_this &= self
                    .functions
                    .get(owner as usize)
                    .is_some_and(|f| f.kind.is_arrow());
            }
            owner = self
                .functions
                .get(owner as usize)
                .and_then(FunctionReads::enclosing)?;
        }
        let owner_reads = self.functions.get(owner as usize)?;
        owner_reads.enclosing()?;
        Some((owner, owner_reads, lexical_this))
    }
}
