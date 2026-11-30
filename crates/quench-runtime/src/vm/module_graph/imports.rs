//! Import resolution: a request's host-resolved module and the values its import bindings name.

use super::*;

impl Vm {
    fn missing_module_export(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        name: &str,
    ) -> Result<Value, JsError> {
        self.syntax_error_result(
            p,
            &format!("The requested module '{source}' does not provide an export named '{name}'"),
        )
    }

    pub(in crate::vm) fn resolve_module_import_values(
        &mut self,
        p: &ResidualProgram,
        bindings: &ResidualProgram,
        referrer: &str,
        imports: &[crate::bytecode::ModuleImportBinding],
        active: &mut ActiveModuleExports,
    ) -> Result<Vec<(u16, crate::vm::program_store::ModuleImport)>, JsError> {
        let Some(root) = bindings.functions.first() else {
            return Ok(Vec::new());
        };
        let local_slots = local_slots(root);
        let mut values = Vec::with_capacity(imports.len());
        for import in imports {
            let module_name = self
                .resolved_module_name(referrer, &import.source)
                .map_err(|error| self.module_load_error(p, error))?
                .ok_or_else(|| self.type_error(p, "module import was not resolved".into()))?;
            let local = self
                .lookup_atom(&import.local)
                .and_then(|atom| local_slots.get(&atom).copied())
                .and_then(|slot| u16::try_from(slot).ok())
                .ok_or_else(|| self.type_error(p, "module import slot is unavailable".into()))?;
            if import.phase == crate::bytecode::ModuleRequestPhase::Source {
                values.push((
                    local,
                    crate::vm::program_store::ModuleImport::Value(
                        {
                            let module = self.imported_module(p, referrer, &import.source)?;
                            self.module_source_value(p, &module)?
                        },
                    ),
                ));
                continue;
            }
            let module_type = import.module_type.as_deref().unwrap_or("javascript");
            let key = module_cache_key(&module_name, module_type);
            let outcome = self
                .realm
                .promise
                .modules
                .get(&key)
                .map(|record| record.outcome);
            let deferred_namespace = self
                .realm
                .promise
                .modules
                .get(&key)
                .and_then(ModuleRecord::deferred_namespace);
            let pending_namespace = self
                .realm
                .promise
                .modules
                .get(&key)
                .and_then(ModuleRecord::pending_namespace);
            let namespace = if import.phase == crate::bytecode::ModuleRequestPhase::Defer {
                deferred_namespace.or(match outcome {
                    Some(
                        ModuleOutcome::Evaluated(namespace) | ModuleOutcome::Deferred(namespace),
                    ) => Some(namespace),
                    _ => None,
                })
            } else {
                match outcome {
                    Some(
                        ModuleOutcome::Evaluated(namespace) | ModuleOutcome::Deferred(namespace),
                    ) => Some(namespace),
                    Some(ModuleOutcome::Pending(_)) if pending_namespace.is_some() => {
                        pending_namespace
                    }
                    Some(ModuleOutcome::Pending(_))
                        if self_import_referrer(referrer, &module_name) =>
                    {
                        let module = self.imported_module(p, referrer, &import.source)?;
                        self.pending_self_import_namespace(p, &module, &key, pending_namespace)?
                    }
                    Some(ModuleOutcome::Errored(reason)) => {
                        return Err(JsError::thrown(reason, "module import failed".into()));
                    }
                    None if self_import_referrer(referrer, &module_name) => {
                        let module = self.imported_module(p, referrer, &import.source)?;
                        match self.root_module_namespace(p, &module)? {
                            Some(namespace) => Some(namespace),
                            None => self.resolve_self_import_namespace(p, &module, active)?,
                        }
                    }
                    Some(ModuleOutcome::Pending(_)) | None => {
                        return Err(self.type_error(p, "module import was not evaluated".into()));
                    }
                }
            };
            let Some(namespace) = namespace else {
                if let crate::bytecode::ModuleImportName::Named(name) = &import.imported
                    && Self::static_module_declares_export(&self.imported_module(p, referrer, &import.source)?, name) == Some(false)
                {
                    return self
                        .missing_module_export(p, &import.source, name)
                        .map(|_| Vec::new());
                }
                return Err(self.type_error(p, "deferred module namespace is unavailable".into()));
            };
            let named_binding = match (&import.imported, module_type) {
                (crate::bytecode::ModuleImportName::Named(name), "javascript") => {
                    let atom = self.intern_atom(name);
                    self.object_data(namespace)
                        .and_then(|object| object.module_binding(atom))
                }
                _ => None,
            };
            let value = match (&import.phase, &import.imported) {
                (
                    crate::bytecode::ModuleRequestPhase::Defer,
                    crate::bytecode::ModuleImportName::Namespace,
                ) => namespace,
                (_, crate::bytecode::ModuleImportName::Namespace) => namespace,
                (_, crate::bytecode::ModuleImportName::Named(name))
                    if module_type == "json" && name != "default" =>
                {
                    return self
                        .missing_module_export(p, &import.source, name)
                        .map(|_| Vec::new());
                }
                (_, crate::bytecode::ModuleImportName::Named(name)) => {
                    let atom = self.intern_atom(name);
                    let is_namespace = self
                        .object_data(namespace)
                        .is_some_and(Object::is_module_namespace);
                    // A named import of a pending builtin export takes the member's value now.
                    let fallback = match self.own_property(namespace, atom) {
                        Some(value) => Some(self.resolve_pending_binding(p, value)?),
                        None => None,
                    };
                    if is_namespace && named_binding.is_none() && fallback.is_none() {
                        return self
                            .missing_module_export(p, &import.source, name)
                            .map(|_| Vec::new());
                    }
                    match (named_binding, fallback) {
                        (Some(_), Some(value)) => value,
                        (Some(_), None) => Value::UNDEFINED,
                        (None, _) => self.get_property(p, namespace, atom)?,
                    }
                }
            };
            let binding = match named_binding {
                Some((program, slot)) => {
                    crate::vm::program_store::ModuleImport::Binding(program, slot, value)
                }
                None => crate::vm::program_store::ModuleImport::Value(value),
            };
            values.push((local, binding));
        }
        Ok(values)
    }

    fn static_module_declares_export(module: &ModuleSource, name: &str) -> Option<bool> {
        crate::Engine::module_export_names(&module.source, &module.name)
            .map(|exports| exports.iter().any(|(_, exported)| exported == name))
    }

    /// Resolve a static module request and, for an evaluation, validate its type.
    /// The module the host loads for `specifier` from `referrer`, resolved once until the next
    /// collection (`Vm::resolved_module_requests`). A failed load is not kept.
    pub(in crate::vm) fn host_resolved_module(
        &mut self,
        referrer: &str,
        specifier: &str,
    ) -> Result<Option<ModuleSource>, crate::ModuleLoadError> {
        let key = (referrer.to_owned(), specifier.to_owned());
        if let Some(module) = self.resolved_module_requests.get(&key) {
            return Ok(Some(module.clone()));
        }
        let module = self.host.resolve_dynamic_import(referrer, specifier)?;
        if let Some(module) = &module {
            self.resolved_module_names.insert(key.clone(), module.name.clone());
            self.resolved_module_requests.insert(key, module.clone());
        }
        Ok(module)
    }

    /// The name of the module `host_resolved_module` resolves (referrer, specifier) to, from
    /// the resolutions kept across collections when it has been resolved before.
    fn resolved_module_name(&mut self, referrer: &str, specifier: &str) -> Result<Option<String>, crate::ModuleLoadError> {
        let key = (referrer.to_owned(), specifier.to_owned());
        if let Some(name) = self.resolved_module_names.get(&key) {
            return Ok(Some(name.clone()));
        }
        Ok(self.host_resolved_module(referrer, specifier)?.map(|module| module.name))
    }

    /// The module an import of `p` resolves to, as an import binding needs it.
    fn imported_module(&mut self, p: &ResidualProgram, referrer: &str, specifier: &str) -> Result<ModuleSource, JsError> {
        self.host_resolved_module(referrer, specifier)
            .map_err(|error| self.module_load_error(p, error))?
            .ok_or_else(|| self.type_error(p, "module import was not resolved".into()))
    }

    pub(in crate::vm) fn resolve_module_request(
        &mut self,
        p: &ResidualProgram,
        referrer: &str,
        request: &crate::bytecode::ModuleRequest,
    ) -> Result<Option<ModuleSource>, JsError> {
        let module = self
            .host_resolved_module(referrer, &request.source)
            .map_err(|error| self.module_load_error(p, error))?;
        if let Some(module) = &module
            && request.phase == crate::bytecode::ModuleRequestPhase::Evaluation
        {
            let requested = request.module_type.as_deref().unwrap_or(JAVASCRIPT_MODULE_TYPE);
            self.host
                .validate_module_type(module, requested)
                .map_err(|error| self.module_load_error(p, error))?;
        }
        Ok(module)
    }
}
