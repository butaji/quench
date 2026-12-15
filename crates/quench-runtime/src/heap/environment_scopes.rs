//! The scopes environment records name: shared ones named by their program, and owned ones in
//! the heap's scope slab (`Heap::environment_scopes`), freed with the record that names them.

use super::*;

impl Heap {
    /// The scope `scope` names: an owned one from the slab, or a shared one from its program.
    #[inline]
    pub fn scope_view(&self, scope: EnvironmentScopeRef) -> ScopeView<'_> {
        scope_view_in(&self.environment_scopes, scope)
    }

    /// The scope of the environment `environment` names, while it lives.
    #[inline]
    pub fn environment_scope(&self, environment: Value) -> Option<ScopeView<'_>> {
        Some(self.scope_view(self.environment(environment)?.scope))
    }

    /// The handle of `scope`: a program-only scope is shared, any other takes a slab slot.
    pub fn intern_scope(&mut self, scope: EnvironmentScope) -> EnvironmentScopeRef {
        if scope.is_program_only() {
            return EnvironmentScopeRef::shared(scope.program);
        }
        let id = self
            .environment_scopes
            .insert(scope)
            .expect("environment scope slots are exhausted");
        EnvironmentScopeRef::owned(id)
    }

    /// The owned scope of `environment`, mutably. A shared scope first takes a slab slot of its
    /// own, holding the program-only scope it named, which the record names from then on.
    pub(crate) fn environment_scope_mut(
        &mut self,
        environment: Value,
    ) -> Option<&mut EnvironmentScope> {
        let scope = self.environment(environment)?.scope;
        let id = match scope.owned_id() {
            Some(id) => id,
            None => {
                let owned = EnvironmentScope::program_only(scope.shared_program());
                let id = self.environment_scopes.insert(owned)?;
                self.environment_mut(environment)?.scope = EnvironmentScopeRef::owned(id);
                id
            }
        };
        self.environment_scopes.get_mut(id)
    }
}

/// `Heap::scope_view` over the scope slab `scopes`.
pub(crate) fn scope_view_in(
    scopes: &Slab<EnvironmentScope>,
    scope: EnvironmentScopeRef,
) -> ScopeView<'_> {
    match scope.decode() {
        DecodedScope::Owned(id) => {
            ScopeView::of(scopes.get(id).expect("a live environment names a live scope"))
        }
        DecodedScope::Shared { program, index } => {
            debug_assert_eq!(index, 0, "a program's scope table has its activation scope only");
            ScopeView::shared(program)
        }
    }
}

/// Frees the owned scope `scope` names, if it names one: the sweep of the record that held it.
pub(crate) fn release_scope(scopes: &mut Slab<EnvironmentScope>, scope: EnvironmentScopeRef) {
    if let Some(id) = scope.owned_id() {
        scopes.remove(id);
    }
}
