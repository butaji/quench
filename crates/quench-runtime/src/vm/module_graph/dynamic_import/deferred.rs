//! Deferred dynamic imports: a deferred JavaScript module first runs its asynchronous dependencies, and a synthetic one settles from its deferred namespace.

use super::*;

impl Vm {
    /// A deferred JavaScript import: the module's asynchronous dependencies run first, and the
    /// namespace settles the import once the entry needs no top-level await.
    pub(super) fn import_deferred_javascript<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        if req.module_type != JAVASCRIPT_MODULE_TYPE
            || req.phase != crate::bytecode::ModuleRequestPhase::Defer
        {
            return Ok(Some(req));
        }
        let mut seen = FxHashSet::default();
        let mut asynchronous = Vec::new();
        self.gather_async_transitive_dependencies(
            req.p,
            &req.module,
            &mut seen,
            &mut asynchronous,
        )?;
        if asynchronous.is_empty() {
            self.settle_deferred_import(req)?;
            return Ok(None);
        }
        self.evaluate_asynchronous_dependencies(req.p, asynchronous)?;
        self.settle_deferred_after_dependencies(req)
    }

    /// Runs the asynchronous dependencies of a deferred entry, in the order the graph gathered them.
    fn evaluate_asynchronous_dependencies(
        &mut self,
        p: &ResidualProgram,
        asynchronous: Vec<ModuleSource>,
    ) -> Result<(), JsError> {
        let mut active = ModuleEvaluationStack::default();
        for dependency in asynchronous {
            self.evaluate_static_module_source(p, dependency, &mut active)?;
        }
        Ok(())
    }

    /// Once the asynchronous dependencies ran: an entry without top-level await settles with its
    /// deferred namespace, and an entry that already evaluated settles with its namespace; the
    /// rest go on.
    fn settle_deferred_after_dependencies<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        let entry_has_tla = self
            .static_module_plan(&req.module)
            .is_some_and(|plan| plan.has_top_level_await);
        if !entry_has_tla {
            self.settle_deferred_import(req)?;
            return Ok(None);
        }
        if let Some(ModuleOutcome::Evaluated(namespace)) = self
            .realm
            .promise
            .modules
            .get(&req.record_key)
            .map(|record| record.outcome)
        {
            self.promise_resolve_value(req.p, req.promise, namespace)?;
            return Ok(None);
        }
        Ok(Some(req))
    }

    /// Records the deferred namespace of a JavaScript module and settles the import with it.
    fn settle_deferred_import(&mut self, req: ImportRequest<'_>) -> Result<(), JsError> {
        let namespace = self.deferred_module_namespace(req.p, &req.module)?;
        self.realm
            .promise
            .modules
            .insert(req.record_key, ModuleRecord::deferred(namespace));
        self.promise_resolve_value(req.p, req.promise, namespace)?;
        Ok(())
    }

    /// A deferred import of a synthetic (non-JavaScript) module: its deferred namespace settles it.
    pub(super) fn import_deferred_synthetic<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        if req.module_type == JAVASCRIPT_MODULE_TYPE
            || req.phase != crate::bytecode::ModuleRequestPhase::Defer
        {
            return Ok(Some(req));
        }
        let namespace =
            self.deferred_synthetic_module_namespace(req.p, &req.module, req.module_type)?;
        self.promise_resolve_value(req.p, req.promise, namespace)?;
        Ok(None)
    }
}
