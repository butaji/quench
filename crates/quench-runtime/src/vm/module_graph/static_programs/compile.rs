//! Static module programs for linking: the kept, precompiled, or freshly compiled program of a
//! module, and the outcome of a module whose compilation fails.

use super::*;

impl Vm {
    /// The program a static module is linked with: the one given, else the one the host kept for
    /// its text, else one compiled now. `None` when compiling it hit a syntax error.
    pub(super) fn static_module_program(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        precompiled: Option<ProgramId>,
    ) -> Result<Option<ProgramId>, JsError> {
        match precompiled {
            Some(program) => Ok(Some(program)),
            None => self.compile_static_module_program(p, module),
        }
    }

    /// Compiles a static module's source and stores its program. `None` when the source has a
    /// syntax error, which is the outcome of the load.
    fn compile_static_module_program(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<Option<ProgramId>, JsError> {
        self.require_source_compilation(p)?;
        // A typed module is analyzed first: its analysis checks the tree before admission,
        // which the compilation's checks do not (`Engine::admit_typescript`).
        if module.typescript
            && let Some(message) = self.static_module_early_error(module)
        {
            return self.syntax_error_result(p, &message).map(|_| None);
        }
        // Compiled first otherwise: a module that compiles has no early error, as its
        // compilation checks every body alone. Only one that does not is analyzed
        // (`static_module_early_error`), which reports its early error as a load always has,
        // and else its compilation failure.
        let residual = match crate::Engine::specialize_module_with_atom_prefix(
            &module.source,
            &module.name,
            module.typescript,
            &*self,
            crate::compile::ReleasedRecords::Dropped,
        ) {
            Ok(residual) => residual,
            Err(diagnostics) => return self.reject_static_module_compile(p, module, diagnostics),
        };
        let residual = self.intern_program_atoms(residual);
        let program = self
            .store_module_program(residual)
            .ok_or_else(|| self.expected_error(p, Expected::ModuleProgramStoreIsFull))?;
        Ok(Some(program))
    }

    /// The outcome of a static module whose compilation failed: its early error when it has one,
    /// else the compilation's own failure.
    fn reject_static_module_compile(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        diagnostics: Vec<crate::compile::Diagnostic>,
    ) -> Result<Option<ProgramId>, JsError> {
        if let Some(message) = self.static_module_early_error(module) {
            return self.syntax_error_result(p, &message).map(|_| None);
        }
        Err(
            if diagnostics
                .iter()
                .any(crate::compile::Diagnostic::is_stack_exhausted)
            {
                self.stack_exhaustion_error()
            } else {
                self.type_error(
                    p,
                    format!("dynamic module compilation failed: {diagnostics:?}"),
                )
            },
        )
    }
}
