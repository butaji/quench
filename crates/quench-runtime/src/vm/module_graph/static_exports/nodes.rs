//! Static module nodes: built from a module's compiled program, or from its source.

use super::*;

impl Vm {
    pub(in crate::vm) fn ensure_static_module_node(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        nodes: &mut StaticModuleNodes,
    ) -> Result<bool, JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if nodes.contains_key(&identity) {
            return Ok(true);
        }
        let key = module_cache_key(&module.name, "javascript");
        if let Some(program) = self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(|record| record.program)
        {
            return self.program_static_node(p, module, identity, program, nodes);
        }
        self.require_source_compilation(p)?;
        if let Some(exports) = crate::Engine::static_module_exports(&module.source, &module.name) {
            let exports = constant_static_exports(module, exports);
            nodes.insert(identity, StaticModuleNode::new(exports, Vec::new()));
            return Ok(true);
        }
        self.source_static_node(p, module, identity, nodes)
    }

    /// The node of a module that already has a compiled program: its link plan's locals, with
    /// each re-exported source-phase import rebound to the requested module's source object.
    fn program_static_node(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        identity: ModuleIdentity,
        program: ProgramId,
        nodes: &mut StaticModuleNodes,
    ) -> Result<bool, JsError> {
        let residual = self
            .programs
            .get(program)
            .ok_or_else(|| self.type_error(p, "module program is unavailable".into()))?;
        let Some(plan) = &residual.module_link_plan else {
            return Ok(false);
        };
        let mut locals = self
            .module_local_exports(program, plan.locals.clone())
            .ok_or_else(|| self.type_error(p, "module export binding is unavailable".into()))?;
        self.rebind_source_imports(p, module, &residual, &plan.locals, &mut locals)?;
        nodes.insert(
            identity,
            StaticModuleNode::new(locals, plan.reexports.clone()),
        );
        Ok(true)
    }

    /// A re-exported source-phase import resolves to the requested module's source object, not to
    /// the re-exporting module's slot.
    fn rebind_source_imports(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        residual: &ResidualProgram,
        plan_locals: &[(String, String)],
        locals: &mut [(String, StaticModuleValue)],
    ) -> Result<(), JsError> {
        for ((local, _), (_, value)) in plan_locals.iter().zip(locals) {
            let Some(import) = residual.module_imports.iter().find(|import| {
                import.phase == crate::bytecode::ModuleRequestPhase::Source
                    && &import.local == local
            }) else {
                continue;
            };
            let dependency = self
                .static_module_dependency(p, &module.name, &import.source)?
                .ok_or_else(|| self.type_error(p, "module import was not resolved".into()))?;
            *value = StaticModuleValue::ModuleSource(self.module_source_value(p, &dependency)?);
        }
        Ok(())
    }

    /// The node of a module compiled from its source: its link plan's locals, evaluated.
    fn source_static_node(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        identity: ModuleIdentity,
        nodes: &mut StaticModuleNodes,
    ) -> Result<bool, JsError> {
        let Some(plan) = self.static_module_plan(module) else {
            return Ok(false);
        };
        let Some(link_plan) = plan.link_plan else {
            return Ok(false);
        };
        let residual = self.specialize_static_module(p, module)?;
        if !residual.module_imports.is_empty() {
            return Ok(false);
        }
        let locals = if link_plan.locals.is_empty() {
            Vec::new()
        } else {
            self.evaluate_module_locals(
                p,
                module,
                link_plan.locals,
                &mut ActiveModuleExports::default(),
            )?
        };
        nodes.insert(identity, StaticModuleNode::new(locals, link_plan.reexports));
        Ok(true)
    }

    /// The residual program of a module's source, specialized for static analysis.
    fn specialize_static_module(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<ResidualProgram, JsError> {
        crate::Engine::specialize_module_with_atom_prefix(
            &module.source,
            &module.name,
            module.typescript,
            &*self,
            crate::compile::ReleasedRecords::Dropped,
        )
        .map_err(|diagnostics| {
            if diagnostics
                .iter()
                .any(crate::compile::Diagnostic::is_stack_exhausted)
            {
                return self.stack_exhaustion_error();
            }
            self.type_error(
                p,
                format!("dynamic module compilation failed: {diagnostics:?}"),
            )
        })
    }
}

/// The constant exports of a module whose source only declares constants.
fn constant_static_exports(
    module: &ModuleSource,
    exports: Vec<(String, Constant)>,
) -> Vec<(String, StaticModuleValue)> {
    exports
        .into_iter()
        .map(|(name, value)| {
            (
                name.clone(),
                StaticModuleValue::Constant {
                    module: module.name.clone(),
                    export: name,
                    value,
                },
            )
        })
        .collect()
}
