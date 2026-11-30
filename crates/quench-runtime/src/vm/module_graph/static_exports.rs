//! Static export resolution: a module's graph node, its export names and star exports, and where each export resolves.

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
            // A re-exported source-phase import resolves to the requested
            // module's source object, not to the re-exporting module's slot.
            for ((local, _), (_, value)) in plan.locals.iter().zip(&mut locals) {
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
            nodes.insert(
                identity,
                StaticModuleNode::new(locals, plan.reexports.clone()),
            );
            return Ok(true);
        }
        self.require_source_compilation(p)?;
        if let Some(exports) = crate::Engine::static_module_exports(&module.source, &module.name) {
            let exports = exports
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
                .collect();
            nodes.insert(identity, StaticModuleNode::new(exports, Vec::new()));
            return Ok(true);
        }
        let Some(plan) = self.static_module_plan(module) else {
            return Ok(false);
        };
        let Some(link_plan) = plan.link_plan else {
            return Ok(false);
        };
        let residual = crate::Engine::specialize_module_with_atom_prefix(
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
        })?;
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

    pub(in crate::vm) fn static_module_export_names(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        nodes: &mut StaticModuleNodes,
        visited: &mut FxHashSet<ModuleIdentity>,
    ) -> Result<Option<Vec<String>>, JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if !visited.insert(identity.clone()) {
            return Ok(Some(Vec::new()));
        }
        if !self.ensure_static_module_node(p, module, nodes)? {
            return Ok(None);
        }
        let Some(node) = nodes.get(&identity).cloned() else {
            return Ok(None);
        };
        let mut names: Vec<String> = node.locals.iter().map(|(name, _)| name.clone()).collect();
        for reexport in &node.reexports {
            match reexport {
                crate::compile::StaticModuleReexport::Named { exported, .. }
                | crate::compile::StaticModuleReexport::Namespace { exported, .. } => {
                    names.push(exported.clone());
                }
                crate::compile::StaticModuleReexport::Star { source } => {
                    let Some(dependency) =
                        self.static_node_dependency(p, module, source, nodes)?
                    else {
                        return Ok(None);
                    };
                    let Some(dependency_names) =
                        self.static_module_export_names(p, &dependency, nodes, visited)?
                    else {
                        return Ok(None);
                    };
                    names.extend(dependency_names);
                }
            }
        }
        names.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
        names.dedup();
        Ok(Some(names))
    }

    pub(in crate::vm) fn static_module_dependency(
        &mut self,
        p: &ResidualProgram,
        referrer: &str,
        source: &str,
    ) -> Result<Option<ModuleSource>, JsError> {
        // Export resolution follows the graph's already-resolved module edges.
        // It needs compiled metadata, never another host load or another source
        // copy. Execution and source-phase imports keep their original byte path.
        let key = module_cache_key(referrer, "javascript");
        if let Some(record) = self.realm.promise.modules.get(&key)
            && let Some(program) = record
                .program
                .and_then(|program| self.programs.get(program))
            && let Some(index) = program
                .module_requests
                .iter()
                .position(|request| request.source == source)
            && let Some(name) = record.resolved_requests.get(index)
        {
            return Ok(Some(ModuleSource::text(name.clone(), "")));
        }
        self.host_resolved_module(referrer, source)
            .map_err(|error| self.module_load_error(p, error))
    }

    /// `static_module_dependency` of a module with a node in `nodes`, through the node's
    /// memo of its edges: a dependency whose node exists needs neither the host nor its text.
    fn static_node_dependency(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        source: &str,
        nodes: &StaticModuleNodes,
    ) -> Result<Option<ModuleSource>, JsError> {
        let node = nodes.get(&crate::module_identity::normalize(std::path::Path::new(&module.name))).cloned();
        if let Some(node) = &node
            && let Some(name) = node.dependencies.borrow().get(source)
            && nodes.contains_key(&crate::module_identity::normalize(std::path::Path::new(name)))
        {
            return Ok(Some(ModuleSource::text(name.clone(), "")));
        }
        let dependency = self.static_module_dependency(p, &module.name, source)?;
        if let (Some(node), Some(dependency)) = (&node, &dependency) {
            node.dependencies.borrow_mut().insert(source.to_owned(), dependency.name.clone());
        }
        Ok(dependency)
    }

    /// GetExportedNames of `module` with an empty export-star set, as a set, memoized on its
    /// node. A name outside it cannot resolve through `module`: ResolveExport reaches no module
    /// GetExportedNames does not, so a star re-export of `module` is skipped for it.
    fn static_module_exported_name_set(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        nodes: &mut StaticModuleNodes,
    ) -> Result<Option<Rc<FxHashSet<String>>>, JsError> {
        if !self.ensure_static_module_node(p, module, nodes)? {
            return Ok(None);
        }
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        let Some(node) = nodes.get(&identity).cloned() else {
            return Ok(None);
        };
        if let Some(names) = node.exported_names.get() {
            return Ok(names.clone());
        }
        let names = self
            .static_module_export_names(p, module, nodes, &mut FxHashSet::default())?
            .map(|names| Rc::new(names.into_iter().collect::<FxHashSet<_>>()));
        Ok(node.exported_names.get_or_init(|| names).clone())
    }

    /// `node`'s star re-exports, indexed by the names each exports (`StaticStarIndex`).
    fn static_star_index(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        node: &Rc<StaticModuleNode>,
        nodes: &mut StaticModuleNodes,
    ) -> Result<Option<Rc<StaticStarIndex>>, JsError> {
        if let Some(index) = node.stars.get() {
            return Ok(index.clone());
        }
        let mut index = StaticStarIndex::default();
        let mut complete = true;
        for reexport in &node.reexports {
            let crate::compile::StaticModuleReexport::Star { source } = reexport else {
                continue;
            };
            let Some(dependency) = self.static_node_dependency(p, module, source, nodes)? else {
                complete = false;
                break;
            };
            let Some(names) = self.static_module_exported_name_set(p, &dependency, nodes)? else {
                complete = false;
                break;
            };
            let position = index.dependencies.len();
            for name in names.iter() {
                index.exporters.entry(name.clone()).or_default().push(position);
            }
            index.dependencies.push(ModuleSource::text(dependency.name, ""));
        }
        let index = complete.then(|| Rc::new(index));
        Ok(node.stars.get_or_init(|| index).clone())
    }

    pub(in crate::vm) fn resolve_static_module_export(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        name: &str,
        nodes: &mut StaticModuleNodes,
        resolve_set: &mut StaticModuleResolveSet,
    ) -> Result<StaticModuleResolution, JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if !resolve_set.insert((identity.clone(), name.to_owned())) {
            return Ok(StaticModuleResolution::Missing);
        }
        if !self.ensure_static_module_node(p, module, nodes)? {
            return Ok(StaticModuleResolution::Unsupported);
        }
        let Some(node) = nodes.get(&identity).cloned() else {
            return Ok(StaticModuleResolution::Unsupported);
        };
        match node.sites.get(name).copied() {
            Some(StaticExportSite::Local(index)) => {
                return Ok(StaticModuleResolution::Binding(
                    node.locals[index].1.clone(),
                ));
            }
            Some(StaticExportSite::Reexport(index)) => match &node.reexports[index] {
                crate::compile::StaticModuleReexport::Named { source, imported, .. } => {
                    let Some(dependency) = self.static_node_dependency(p, module, source, nodes)?
                    else {
                        return Ok(StaticModuleResolution::Missing);
                    };
                    return self.resolve_static_module_export(
                        p,
                        &dependency,
                        imported,
                        nodes,
                        resolve_set,
                    );
                }
                crate::compile::StaticModuleReexport::Namespace { source, .. } => {
                    let Some(dependency) = self.static_node_dependency(p, module, source, nodes)?
                    else {
                        return Ok(StaticModuleResolution::Missing);
                    };
                    let key = module_cache_key(&dependency.name, "javascript");
                    if let Some(namespace) =
                        self.realm.promise.modules.get(&key).and_then(|record| {
                            match record.outcome {
                                ModuleOutcome::Evaluated(namespace)
                                | ModuleOutcome::Deferred(namespace) => Some(namespace),
                                ModuleOutcome::Pending(_) => record.pending_namespace(),
                                ModuleOutcome::Errored(_) => None,
                            }
                        })
                    {
                        return Ok(StaticModuleResolution::Binding(StaticModuleValue::Cached(
                            namespace,
                        )));
                    }
                    let Some(names) = self.static_module_export_names(
                        p,
                        &dependency,
                        nodes,
                        &mut FxHashSet::default(),
                    )?
                    else {
                        return Ok(StaticModuleResolution::Unsupported);
                    };
                    let mut exports = Vec::new();
                    for name in names {
                        match self.resolve_static_module_export(
                            p,
                            &dependency,
                            &name,
                            nodes,
                            &mut StaticModuleResolveSet::default(),
                        )? {
                            StaticModuleResolution::Binding(value) => exports.push((name, value)),
                            StaticModuleResolution::Missing | StaticModuleResolution::Ambiguous => {
                            }
                            StaticModuleResolution::Unsupported => {
                                return Ok(StaticModuleResolution::Unsupported);
                            }
                        }
                    }
                    return Ok(StaticModuleResolution::Binding(
                        StaticModuleValue::Namespace {
                            name: dependency.name,
                            exports,
                        },
                    ));
                }
                crate::compile::StaticModuleReexport::Star { .. } => {
                    unreachable!("star re-exports define no named site")
                }
            },
            None => {}
        }
        // A star re-export never provides `default`.
        if name == "default" {
            return Ok(StaticModuleResolution::Missing);
        }
        // The star modules that can provide `name`, in source order: those GetExportedNames
        // finds it in (`static_module_exported_name_set`).
        let candidates = match self.static_star_index(p, module, &node, nodes)? {
            Some(index) => index
                .exporters
                .get(name)
                .map_or_else(Vec::new, |positions| {
                    positions.iter().map(|&position| index.dependencies[position].clone()).collect()
                }),
            None => {
                let mut candidates = Vec::new();
                for reexport in &node.reexports {
                    let crate::compile::StaticModuleReexport::Star { source } = reexport else {
                        continue;
                    };
                    let Some(dependency) = self.static_node_dependency(p, module, source, nodes)? else {
                        return Ok(StaticModuleResolution::Missing);
                    };
                    if !self
                        .static_module_exported_name_set(p, &dependency, nodes)?
                        .is_some_and(|names| !names.contains(name))
                    {
                        candidates.push(dependency);
                    }
                }
                candidates
            }
        };
        let mut star_resolution: Option<StaticModuleValue> = None;
        for dependency in candidates {
            let mut branch = resolve_set.clone();
            match self.resolve_static_module_export(p, &dependency, name, nodes, &mut branch)? {
                StaticModuleResolution::Binding(value) => match &star_resolution {
                    Some(existing) if !same_static_module_binding(existing, &value) => {
                        return Ok(StaticModuleResolution::Ambiguous);
                    }
                    None => star_resolution = Some(value),
                    _ => {}
                },
                StaticModuleResolution::Ambiguous => {
                    return Ok(StaticModuleResolution::Ambiguous);
                }
                StaticModuleResolution::Missing => {}
                StaticModuleResolution::Unsupported => {
                    return Ok(StaticModuleResolution::Unsupported);
                }
            }
        }
        Ok(star_resolution.map_or(
            StaticModuleResolution::Missing,
            StaticModuleResolution::Binding,
        ))
    }

    pub(in crate::vm) fn cached_static_exports(&self, namespace: Value) -> Option<Vec<(String, StaticModuleValue)>> {
        let object = self.object_data(namespace)?;
        let bindings = object
            .module_bindings()
            .iter()
            .map(|(atom, program, slot)| (*atom, (*program, *slot)))
            .collect::<FxHashMap<_, _>>();
        let keys = self.shape_keys(object.shape());
        Some(
            keys.iter()
                .filter_map(|key| {
                    let crate::vm::property_key::PropertyKey::String(atom) = key else {
                        return None;
                    };
                    let value = self.own_property(namespace, *atom)?;
                    let export = match bindings.get(atom) {
                        Some((program, slot)) => StaticModuleValue::Binding {
                            program: *program,
                            slot: *slot,
                            value,
                        },
                        None => StaticModuleValue::Cached(value),
                    };
                    Some((self.atom_name(*atom).to_owned(), export))
                })
                .collect::<Vec<_>>(),
        )
    }
}
