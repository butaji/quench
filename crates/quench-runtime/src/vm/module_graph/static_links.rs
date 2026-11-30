//! Static linking: validating a graph's links and resolving its plan before any module runs.

use super::*;

impl Vm {
    fn validate_static_module_links(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        nodes: &mut StaticModuleNodes,
        visited: &mut FxHashSet<ModuleIdentity>,
    ) -> Result<Option<bool>, JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if !visited.insert(identity.clone()) {
            return Ok(Some(true));
        }
        if !self.ensure_static_module_node(p, module, nodes)? {
            return Ok(None);
        }
        let Some(node) = nodes.get(&identity).cloned() else {
            return Ok(Some(true));
        };
        for reexport in node.reexports.iter().cloned() {
            match self.validate_reexport(p, module, nodes, visited, reexport)? {
                Some(true) => {}
                outcome => return Ok(outcome),
            }
        }
        Ok(Some(true))
    }

    /// Whether one re-export links: a named re-export's binding must exist, and its source's own
    /// links must be valid. `None` when a source cannot be resolved.
    fn validate_reexport(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        nodes: &mut StaticModuleNodes,
        visited: &mut FxHashSet<ModuleIdentity>,
        reexport: crate::compile::StaticModuleReexport,
    ) -> Result<Option<bool>, JsError> {
        let (source, named) = match reexport {
            crate::compile::StaticModuleReexport::Named {
                source, imported, ..
            } => (source, Some(imported)),
            crate::compile::StaticModuleReexport::Star { source }
            | crate::compile::StaticModuleReexport::Namespace { source, .. } => (source, None),
        };
        let Some(dependency) = self.static_module_dependency(p, &module.name, &source)? else {
            return Ok(Some(false));
        };
        if let Some(imported) = named {
            match self.resolve_static_module_export(
                p,
                &dependency,
                &imported,
                nodes,
                &mut StaticModuleResolveSet::default(),
            )? {
                StaticModuleResolution::Binding(_) => {}
                StaticModuleResolution::Missing | StaticModuleResolution::Ambiguous => {
                    return Ok(Some(false));
                }
                StaticModuleResolution::Unsupported => return Ok(None),
            }
        }
        self.validate_static_module_links(p, &dependency, nodes, visited)
    }

    fn resolve_static_module_plan_graph(
        &mut self,
        p: &ResidualProgram,
        module: ModuleSource,
    ) -> Result<Option<StaticModuleGraph>, JsError> {
        self.resolve_static_module_plan_graph_with_nodes(
            p,
            module,
            &mut StaticModuleNodes::default(),
        )
    }

    pub(in crate::vm) fn resolve_static_module_plan_graph_with_nodes(
        &mut self,
        p: &ResidualProgram,
        module: ModuleSource,
        nodes: &mut StaticModuleNodes,
    ) -> Result<Option<StaticModuleGraph>, JsError> {
        let Some(names) =
            self.static_module_export_names(p, &module, nodes, &mut FxHashSet::default())?
        else {
            return Ok(None);
        };
        let Some(valid) =
            self.validate_static_module_links(p, &module, nodes, &mut FxHashSet::default())?
        else {
            return Ok(None);
        };
        if !valid {
            return Ok(Some(StaticModuleGraph::LinkError));
        }
        let mut exports = Vec::new();
        for name in names {
            match self.resolve_static_module_export(
                p,
                &module,
                &name,
                nodes,
                &mut StaticModuleResolveSet::default(),
            )? {
                StaticModuleResolution::Binding(value) => exports.push((name, value)),
                StaticModuleResolution::Missing | StaticModuleResolution::Ambiguous => {}
                StaticModuleResolution::Unsupported => return Ok(None),
            }
        }
        Ok(Some(StaticModuleGraph::Linked {
            name: module.name,
            exports,
            incomplete: false,
        }))
    }

    pub(in crate::vm) fn resolve_static_module_graph(
        &mut self,
        p: &ResidualProgram,
        module: ModuleSource,
        active: &mut ActiveModuleExports,
    ) -> Result<StaticModuleGraph, JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if let Some(exports) = active.get(&identity) {
            return Ok(StaticModuleGraph::Linked {
                name: module.name.clone(),
                exports: exports.clone(),
                incomplete: true,
            });
        }
        if self.static_module_plan(&module).is_some_and(|plan| {
            plan.link_plan
                .is_some_and(|link_plan| !link_plan.reexports.is_empty())
        }) && let Some(graph) = self.resolve_static_module_plan_graph(p, module.clone())?
        {
            return Ok(graph);
        }
        self.resolve_module_from_sources(p, module, identity, active)
    }

    /// The graph of a module that is not linked yet, from the main program's cached namespace,
    /// the module's constant exports, its re-exporting plan, or a cached evaluated namespace, in
    /// that order.
    fn resolve_module_from_sources(
        &mut self,
        p: &ResidualProgram,
        module: ModuleSource,
        identity: ModuleIdentity,
        active: &mut ActiveModuleExports,
    ) -> Result<StaticModuleGraph, JsError> {
        let cached = self.main_program_cached_exports(p, &module).or_else(|| {
            crate::Engine::static_module_exports(&module.source, &module.name)
                .map(|exports| super::static_exports::constant_static_exports(&module, exports))
        });
        if let Some(exports) = cached {
            return Ok(StaticModuleGraph::Linked {
                name: module.name.clone(),
                exports,
                incomplete: false,
            });
        }
        if let Some(result) = self.reexporting_plan_graph(p, &module, &identity, active) {
            return result;
        }
        Ok(self
            .evaluated_module_exports(&module)
            .map_or(StaticModuleGraph::Unsupported, |exports| {
                StaticModuleGraph::Linked {
                    name: module.name,
                    exports,
                    incomplete: false,
                }
            }))
    }

    /// The graph of a module whose link plan has re-exports, linked while its own locals are
    /// active. `None` when the module has no such plan.
    fn reexporting_plan_graph(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        identity: &ModuleIdentity,
        active: &mut ActiveModuleExports,
    ) -> Option<Result<StaticModuleGraph, JsError>> {
        let plan = self.static_module_plan(module)?;
        if !plan
            .link_plan
            .as_ref()
            .is_some_and(|link_plan| !link_plan.reexports.is_empty())
        {
            return None;
        }
        active.insert(identity.clone(), Vec::new());
        let result = self.resolve_static_module_plan(p, module, plan, active);
        active.remove(identity);
        Some(result)
    }

    /// The exports of the main program's own module record, when it is the module being linked
    /// and its namespace is cached.
    fn main_program_cached_exports(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Option<Vec<(String, StaticModuleValue)>> {
        if !p.is_module()
            || self.active_program != ProgramId::MAIN
            || !crate::module_identity::same_name(&module.name, &p.source_name)
        {
            return None;
        }
        let key = module_cache_key(&module.name, "javascript");
        let namespace = self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(ModuleRecord::pending_namespace)?;
        self.cached_static_exports(namespace)
    }

    /// The exports of a module whose record holds an evaluated namespace, when it has any.
    fn evaluated_module_exports(
        &mut self,
        module: &ModuleSource,
    ) -> Option<Vec<(String, StaticModuleValue)>> {
        let key = module_cache_key(&module.name, "javascript");
        let namespace = self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(|record| match record.outcome {
                ModuleOutcome::Evaluated(namespace) | ModuleOutcome::Deferred(namespace) => {
                    Some(namespace)
                }
                ModuleOutcome::Pending(_) => record.pending_namespace(),
                ModuleOutcome::Errored(_) => None,
            })?;
        let exports = self.cached_static_exports(namespace)?;
        (!exports.is_empty()).then_some(exports)
    }

    fn resolve_static_module_plan(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        plan: crate::compile::StaticModulePlan,
        active: &mut ActiveModuleExports,
    ) -> Result<StaticModuleGraph, JsError> {
        let Some(link_plan) = plan.link_plan else {
            return Ok(StaticModuleGraph::Unsupported);
        };
        let locals = if link_plan.locals.is_empty() {
            Vec::new()
        } else {
            self.evaluate_module_locals(p, module, link_plan.locals, active)?
        };
        self.resolve_static_module_links(p, module, locals, link_plan.reexports, active)
    }

    pub(in crate::vm) fn resolve_static_module_links(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        locals: Vec<(String, StaticModuleValue)>,
        reexports: Vec<crate::compile::StaticModuleReexport>,
        active: &mut ActiveModuleExports,
    ) -> Result<StaticModuleGraph, JsError> {
        let mut links = StaticModuleLinks::default();
        if links.add_locals(locals) != StaticModuleAdd::Added {
            return Ok(StaticModuleGraph::LinkError);
        }
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        active.insert(identity.clone(), links.partial_exports());
        let mut pending = reexports;
        loop {
            let (remaining, changed) = match self.link_reexport_pass(
                p,
                module,
                &identity,
                &mut links,
                pending,
                active,
            )? {
                Ok(pass) => pass,
                Err(outcome) => return Ok(outcome),
            };
            if remaining.is_empty() {
                active.remove(&identity);
                return Ok(links.finish(module.name.clone(), false));
            }
            if !changed {
                let result = links.finish(module.name.clone(), true);
                active.remove(&identity);
                return Ok(result);
            }
            pending = remaining;
        }
    }

    /// One pass over the pending re-exports: each whose source resolves is linked, and the rest
    /// are returned for a later pass, with whether any link was added. `Err` ends the link with
    /// that outcome.
    fn link_reexport_pass(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        identity: &ModuleIdentity,
        links: &mut StaticModuleLinks,
        pending: Vec<crate::compile::StaticModuleReexport>,
        active: &mut ActiveModuleExports,
    ) -> Result<Result<(Vec<crate::compile::StaticModuleReexport>, bool), StaticModuleGraph>, JsError>
    {
        let mut remaining = Vec::new();
        let mut changed = false;
        for reexport in pending {
            let (dependency_name, dependency_exports, incomplete) =
                match self.resolve_reexport_link(p, module, &reexport, active)? {
                    Ok(link) => link,
                    Err(outcome) => return Ok(Err(outcome)),
                };
            match links.add(reexport.clone(), dependency_name, dependency_exports) {
                StaticModuleAdd::Added => changed = true,
                StaticModuleAdd::Missing if incomplete => {
                    remaining.push(reexport);
                    continue;
                }
                StaticModuleAdd::Missing => return Ok(Err(StaticModuleGraph::LinkError)),
                StaticModuleAdd::Conflict => return Ok(Err(StaticModuleGraph::LinkError)),
            }
            active.insert(identity.clone(), links.partial_exports());
        }
        Ok(Ok((remaining, changed)))
    }

    /// The name, exports and completeness of one re-export's source. `Err` is the outcome when
    /// the source is missing or cannot be linked.
    fn resolve_reexport_link(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        reexport: &crate::compile::StaticModuleReexport,
        active: &mut ActiveModuleExports,
    ) -> Result<Result<(String, Vec<(String, StaticModuleValue)>, bool), StaticModuleGraph>, JsError>
    {
        let source = match reexport {
            crate::compile::StaticModuleReexport::Named { source, .. }
            | crate::compile::StaticModuleReexport::Star { source }
            | crate::compile::StaticModuleReexport::Namespace { source, .. } => source,
        };
        let dependency = self
            .host_resolved_module(&module.name, source)
            .map_err(|error| self.module_load_error(p, error))?;
        let Some(dependency) = dependency else {
            return Ok(Err(StaticModuleGraph::LinkError));
        };
        let StaticModuleGraph::Linked {
            name,
            exports,
            incomplete,
        } = self.resolve_static_module_graph(p, dependency, active)?
        else {
            return Ok(Err(StaticModuleGraph::Unsupported));
        };
        Ok(Ok((name, exports, incomplete)))
    }
}
