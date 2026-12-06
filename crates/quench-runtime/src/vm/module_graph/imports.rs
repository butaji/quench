//! Import resolution: a request's host-resolved module and the values its import bindings name.

use super::*;

/// Where an import binding appears: the program that imports it, the referrer and the request.
struct ImportSite<'a> {
    p: &'a ResidualProgram,
    referrer: &'a str,
    import: &'a crate::bytecode::ModuleImportBinding,
}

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
            let site = ImportSite {
                p,
                referrer,
                import,
            };
            let module_name = self.import_module_name(&site)?;
            let local = self
                .lookup_atom(&import.local)
                .and_then(|atom| local_slots.get(&atom).copied())
                .and_then(|slot| u16::try_from(slot).ok())
                .ok_or_else(|| self.type_error(p, "module import slot is unavailable".into()))?;
            let Some(value) = self.resolve_module_import(&site, &module_name, local, active)?
            else {
                return Ok(Vec::new());
            };
            values.push(value);
        }
        Ok(values)
    }

    /// The name of the module an import's specifier resolves to from its referrer.
    fn import_module_name(&mut self, site: &ImportSite<'_>) -> Result<String, JsError> {
        let p = site.p;
        self.resolved_module_name(site.referrer, &site.import.source)
            .map_err(|error| self.module_load_error(p, error))?
            .ok_or_else(|| self.type_error(p, "module import was not resolved".into()))
    }

    /// One import binding: the value or binding its name reads, with its local slot. `None` when
    /// the import names a missing export, which empties the whole import list.
    fn resolve_module_import(
        &mut self,
        site: &ImportSite<'_>,
        module_name: &str,
        local: u16,
        active: &mut ActiveModuleExports,
    ) -> Result<Option<(u16, crate::vm::program_store::ModuleImport)>, JsError> {
        let (p, import) = (site.p, site.import);
        if import.phase == crate::bytecode::ModuleRequestPhase::Source {
            let value = {
                let module = self.imported_module(p, site.referrer, &import.source)?;
                self.module_source_value(p, &module)?
            };
            return Ok(Some((
                local,
                crate::vm::program_store::ModuleImport::Value(value),
            )));
        }
        let module_type = import.module_type.as_deref().unwrap_or("javascript");
        let Some(namespace) = self.import_namespace(site, module_name, module_type, active)? else {
            return self.unresolved_import_namespace(site);
        };
        let named_binding = self.import_named_binding(import, namespace, module_type);
        let Some(value) = self.import_value(site, namespace, named_binding, module_type)? else {
            return Ok(None);
        };
        let binding = match named_binding {
            Some((program, slot)) => {
                crate::vm::program_store::ModuleImport::Binding(program, slot, value)
            }
            None => crate::vm::program_store::ModuleImport::Value(value),
        };
        Ok(Some((local, binding)))
    }

    /// An import whose namespace did not resolve: a named export the module does not declare
    /// empties the import list (`None`), and anything else is an unavailable namespace.
    fn unresolved_import_namespace(
        &mut self,
        site: &ImportSite<'_>,
    ) -> Result<Option<(u16, crate::vm::program_store::ModuleImport)>, JsError> {
        let (p, import) = (site.p, site.import);
        if let crate::bytecode::ModuleImportName::Named(name) = &import.imported
            && Self::static_module_declares_export(
                &self.imported_module(p, site.referrer, &import.source)?,
                name,
            ) == Some(false)
        {
            self.missing_module_export(p, &import.source, name)?;
            return Ok(None);
        }
        Err(self.type_error(p, "deferred module namespace is unavailable".into()))
    }

    /// The namespace an import reads from: the record's own, or one a self-import resolves to.
    fn import_namespace(
        &mut self,
        site: &ImportSite<'_>,
        module_name: &str,
        module_type: &str,
        active: &mut ActiveModuleExports,
    ) -> Result<Option<Value>, JsError> {
        let key = module_cache_key(module_name, module_type);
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
        if site.import.phase == crate::bytecode::ModuleRequestPhase::Defer {
            return Ok(deferred_namespace.or(match outcome {
                Some(ModuleOutcome::Evaluated(namespace) | ModuleOutcome::Deferred(namespace)) => {
                    Some(namespace)
                }
                _ => None,
            }));
        }
        self.namespace_for_outcome(site, module_name, &key, outcome, pending_namespace, active)
    }

    /// The namespace of a non-deferred import, by the module record's outcome.
    fn namespace_for_outcome(
        &mut self,
        site: &ImportSite<'_>,
        module_name: &str,
        key: &str,
        outcome: Option<ModuleOutcome>,
        pending_namespace: Option<Value>,
        active: &mut ActiveModuleExports,
    ) -> Result<Option<Value>, JsError> {
        let p = site.p;
        match outcome {
            Some(ModuleOutcome::Evaluated(namespace) | ModuleOutcome::Deferred(namespace)) => {
                Ok(Some(namespace))
            }
            Some(ModuleOutcome::Pending(_)) if pending_namespace.is_some() => Ok(pending_namespace),
            Some(ModuleOutcome::Pending(_)) if self_import_referrer(site.referrer, module_name) => {
                let module = self.imported_module(p, site.referrer, &site.import.source)?;
                self.pending_self_import_namespace(p, &module, key, pending_namespace)
            }
            Some(ModuleOutcome::Errored(reason)) => {
                Err(JsError::thrown(reason, "module import failed".into()))
            }
            None if self_import_referrer(site.referrer, module_name) => {
                let module = self.imported_module(p, site.referrer, &site.import.source)?;
                match self.root_module_namespace(p, &module)? {
                    Some(namespace) => Ok(Some(namespace)),
                    None => self.resolve_self_import_namespace(p, &module, active),
                }
            }
            Some(ModuleOutcome::Pending(_)) | None => {
                Err(self.type_error(p, "module import was not evaluated".into()))
            }
        }
    }

    /// The module binding a named JavaScript import reads through, when its namespace has one.
    fn import_named_binding(
        &mut self,
        import: &crate::bytecode::ModuleImportBinding,
        namespace: Value,
        module_type: &str,
    ) -> Option<(ProgramId, u16)> {
        match (&import.imported, module_type) {
            (crate::bytecode::ModuleImportName::Named(name), "javascript") => {
                let atom = self.intern_atom(name);
                self.object_data(namespace)
                    .and_then(|object| object.module_binding(atom))
            }
            _ => None,
        }
    }

    /// The value an import reads from its namespace: the namespace itself, or the named export.
    /// `None` when the named export is missing, which empties the whole import list.
    fn import_value(
        &mut self,
        site: &ImportSite<'_>,
        namespace: Value,
        named_binding: Option<(ProgramId, u16)>,
        module_type: &str,
    ) -> Result<Option<Value>, JsError> {
        let (p, import) = (site.p, site.import);
        let value = match (&import.phase, &import.imported) {
            (
                crate::bytecode::ModuleRequestPhase::Defer,
                crate::bytecode::ModuleImportName::Namespace,
            ) => namespace,
            (_, crate::bytecode::ModuleImportName::Namespace) => namespace,
            (_, crate::bytecode::ModuleImportName::Named(name))
                if module_type == "json" && name != "default" =>
            {
                self.missing_module_export(p, &import.source, name)?;
                return Ok(None);
            }
            (_, crate::bytecode::ModuleImportName::Named(name)) => {
                return self.import_named_value(site, namespace, named_binding, name);
            }
        };
        Ok(Some(value))
    }

    /// A named import's value: the binding's own value, else the namespace member's.
    fn import_named_value(
        &mut self,
        site: &ImportSite<'_>,
        namespace: Value,
        named_binding: Option<(ProgramId, u16)>,
        name: &str,
    ) -> Result<Option<Value>, JsError> {
        let (p, import) = (site.p, site.import);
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
            self.missing_module_export(p, &import.source, name)?;
            return Ok(None);
        }
        let value = match (named_binding, fallback) {
            (Some(_), Some(value)) => value,
            (Some(_), None) => Value::UNDEFINED,
            (None, _) => self.get_property(p, namespace, atom)?,
        };
        Ok(Some(value))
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
        if let Some(module) = self.program_state.resolved_module_requests.get(&key) {
            return Ok(Some(module.clone()));
        }
        let module = self.core.host.resolve_dynamic_import(referrer, specifier)?;
        if let Some(module) = &module {
            self.program_state
                .resolved_module_names
                .insert(key.clone(), module.name.clone());
            self.program_state
                .resolved_module_requests
                .insert(key, module.clone());
        }
        Ok(module)
    }

    /// The name of the module `host_resolved_module` resolves (referrer, specifier) to, from
    /// the resolutions kept across collections when it has been resolved before.
    fn resolved_module_name(
        &mut self,
        referrer: &str,
        specifier: &str,
    ) -> Result<Option<String>, crate::ModuleLoadError> {
        let key = (referrer.to_owned(), specifier.to_owned());
        if let Some(name) = self.program_state.resolved_module_names.get(&key) {
            return Ok(Some(name.clone()));
        }
        Ok(self
            .host_resolved_module(referrer, specifier)?
            .map(|module| module.name))
    }

    /// The module an import of `p` resolves to, as an import binding needs it.
    fn imported_module(
        &mut self,
        p: &ResidualProgram,
        referrer: &str,
        specifier: &str,
    ) -> Result<ModuleSource, JsError> {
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
            let requested = request
                .module_type
                .as_deref()
                .unwrap_or(JAVASCRIPT_MODULE_TYPE);
            self.core
                .host
                .validate_module_type(module, requested)
                .map_err(|error| self.module_load_error(p, error))?;
        }
        Ok(module)
    }
}
