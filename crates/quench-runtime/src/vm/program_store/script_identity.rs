//! ProgramStore: script identity.

use super::*;

impl ProgramStore {
    pub(in crate::vm) fn register_owned_script(
        &mut self,
        script: &Rc<crate::api::CompiledScriptState>,
    ) {
        *grown_slot(&mut self.owned_scripts, script.source.index()) = Some(OwnedScript {
            owner: Rc::downgrade(script),
            instances: Vec::new(),
        });
    }

    /// The owned script a source program holds, if it is registered.
    fn owned_script(&self, source: ProgramId) -> Option<&OwnedScript> {
        self.owned_scripts.get(source.index())?.as_ref()
    }

    /// The owned script a source program holds, for its instances to change.
    fn owned_script_mut(&mut self, source: ProgramId) -> Option<&mut OwnedScript> {
        self.owned_scripts.get_mut(source.index())?.as_mut()
    }

    /// Every registered owned script, with its source program.
    pub(super) fn owned_scripts(&self) -> impl Iterator<Item = (ProgramId, &OwnedScript)> + '_ {
        self.owned_scripts
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| Some((ProgramId::from_index(index)?, slot.as_ref()?)))
    }

    pub(in crate::vm) fn owns_script(&self, script: &Rc<crate::api::CompiledScriptState>) -> bool {
        self.owned_script(script.source)
            .is_some_and(|entry| std::ptr::eq(entry.owner.as_ptr(), Rc::as_ptr(script)))
    }

    pub(in crate::vm) fn owned_script_instance(
        &self,
        source: ProgramId,
        realm: WeakHandle,
    ) -> Option<ProgramId> {
        self.owned_script(source)?
            .instances
            .iter()
            .find_map(|(owner, id)| (*owner == realm).then_some(*id))
    }

    pub(in crate::vm) fn bind_script_instance(
        &mut self,
        source: ProgramId,
        realm: WeakHandle,
        id: ProgramId,
    ) {
        self.set_origin(id, CompilationOrigin::SharedScript { source });
        self.owned_script_mut(source)
            .expect("registered Script source")
            .instances
            .push((realm, id));
    }

    pub(in crate::vm) fn source_identity(&self, id: ProgramId) -> ProgramId {
        match self.entry(id).map(|entry| &entry.origin) {
            Some(CompilationOrigin::SharedScript { source }) => *source,
            _ => id,
        }
    }

    /// Prune realm identities before swept heap slots can be reused. Compiled
    /// Script ownership must never keep a realm global alive through this cache.
    pub(in crate::vm) fn prune_owned_script_realms(
        &mut self,
        mut live: impl FnMut(WeakHandle) -> bool,
    ) {
        for script in self.owned_scripts.iter_mut().flatten() {
            let before = script.instances.len();
            script.instances.retain(|(realm, _)| live(*realm));
            self.unchecked_reclaimable += before - script.instances.len();
        }
    }

    pub(in crate::vm) fn set_origin(&mut self, id: ProgramId, origin: CompilationOrigin) {
        if let Some(entry) = self.entry_mut(id) {
            entry.origin = origin;
        }
    }

    pub(in crate::vm) fn eval_origin(&self, id: ProgramId) -> Option<EvalOrigin> {
        match &self.entry(id)?.origin {
            CompilationOrigin::Source | CompilationOrigin::SharedScript { .. } => None,
            CompilationOrigin::Eval { origin } => {
                Some(origin.clone().unwrap_or_else(|| {
                    EvalOrigin::Caller(JsString::from_str(ANONYMOUS_EVAL_ORIGIN))
                }))
            }
            CompilationOrigin::FunctionConstructor { origin } => Some(origin.clone()),
        }
    }

    /// The origin of the eval or `Function` code stored at `id` that `caller` compiled: the
    /// code's own `//# sourceURL`, read from its source once as its origin is installed, else
    /// its caller.
    pub(in crate::vm) fn dynamic_code_origin(&self, id: ProgramId, caller: JsString) -> EvalOrigin {
        self.entry(id)
            .and_then(|entry| entry.residual.source.as_ref())
            .and_then(|source| {
                crate::magic_comment::value(&source.text, crate::magic_comment::SOURCE_URL)
            })
            .map_or(EvalOrigin::Caller(caller), |url| {
                EvalOrigin::SourceUrl(JsString::from_str(url))
            })
    }

    pub(in crate::vm) fn is_function_constructor_body(&self, id: ProgramId, function: u32) -> bool {
        self.entry(id).is_some_and(|entry| {
            matches!(entry.origin, CompilationOrigin::FunctionConstructor { .. })
                && entry
                    .residual
                    .functions
                    .get(function as usize)
                    .is_some_and(|function| {
                        function.header().parent == Some(super::super::ROOT_FUNCTION_ID)
                    })
        })
    }

    /// Program `id`, a first-call chunk of a function of program `of`, loads names where its
    /// stub does: through environments, unless `of` runs in the global scope.
    pub(in crate::vm) fn inherit_scope(&mut self, id: ProgramId, of: ProgramId) {
        if !self.runs_in_global_scope(of) {
            self.set_scope(id, ProgramScope::Enclosed);
        }
    }

    pub(crate) fn mark_global_scope(&mut self, id: ProgramId) {
        self.set_scope(id, ProgramScope::Global);
    }

    pub(crate) fn mark_global_variables(&mut self, id: ProgramId) {
        self.set_scope(id, ProgramScope::GlobalVariables);
    }

    /// Whether the program's root declares the realm's global variables.
    pub(crate) fn declares_global_variables(&self, id: ProgramId) -> bool {
        self.entry(id).is_some_and(|entry| match entry.scope {
            ProgramScope::Own => entry.residual.kind == crate::bytecode::ProgramKind::Script,
            ProgramScope::Global | ProgramScope::GlobalVariables => true,
            ProgramScope::Caller | ProgramScope::Enclosed => false,
        })
    }

    pub(crate) fn mark_caller_scope(&mut self, id: ProgramId) {
        self.set_scope(id, ProgramScope::Caller);
    }

    /// Whether the program's root variables belong to its caller.
    pub(crate) fn runs_in_caller_scope(&self, id: ProgramId) -> bool {
        self.entry(id)
            .is_some_and(|entry| entry.scope == ProgramScope::Caller)
    }

    pub(super) fn set_scope(&mut self, id: ProgramId, scope: ProgramScope) {
        if let Some(entry) = self.entry_mut(id) {
            entry.scope = scope;
        }
    }

    /// Whether a by-name load the compiler left unresolved in any function of the program,
    /// its root included, can only denote a global binding, given that the function's names
    /// resolve statically: a module's environment holds only bindings the compiler resolved;
    /// a global-scope program reaches even its root's vars by name (`frame_var`), and declares
    /// them on the global object before its body runs (`general_global_get` asks the same).
    pub fn names_are_global(&self, id: ProgramId) -> bool {
        self.module_kind(id) || self.runs_in_global_scope(id)
    }

    /// Whether the program's root body evaluates in the global environment.
    pub(crate) fn runs_in_global_scope(&self, id: ProgramId) -> bool {
        self.entry(id).is_some_and(|entry| match entry.scope {
            ProgramScope::Own => entry.residual.kind == crate::bytecode::ProgramKind::Script,
            ProgramScope::Global => true,
            ProgramScope::GlobalVariables | ProgramScope::Caller | ProgramScope::Enclosed => false,
        })
    }

    pub(crate) fn source_name(&self, id: ProgramId) -> Option<&str> {
        Some(&self.entry(id)?.residual.source_name)
    }
}
