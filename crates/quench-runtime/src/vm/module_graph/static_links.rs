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
            let Some(valid) = self.validate_static_module_links(p, &dependency, nodes, visited)?
            else {
                return Ok(None);
            };
            if !valid {
                return Ok(Some(false));
            }
        }
        Ok(Some(true))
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
        if p.is_module()
            && self.active_program == ProgramId::MAIN
            && crate::module_identity::same_name(&module.name, &p.source_name)
        {
            let key = module_cache_key(&module.name, "javascript");
            let namespace = self
                .realm
                .promise
                .modules
                .get(&key)
                .and_then(ModuleRecord::pending_namespace);
            if let Some(namespace) = namespace
                && let Some(exports) = self.cached_static_exports(namespace)
            {
                return Ok(StaticModuleGraph::Linked {
                    name: module.name.clone(),
                    exports,
                    incomplete: false,
                });
            }
        }
        if let Some(exports) = crate::Engine::static_module_exports(&module.source, &module.name) {
            return Ok(StaticModuleGraph::Linked {
                name: module.name.clone(),
                exports: exports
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
                    .collect(),
                incomplete: false,
            });
        }
        if let Some(plan) = self.static_module_plan(&module)
            && plan
                .link_plan
                .as_ref()
                .is_some_and(|link_plan| !link_plan.reexports.is_empty())
        {
            active.insert(identity.clone(), Vec::new());
            let result = self.resolve_static_module_plan(p, &module, plan, active);
            active.remove(&identity);
            return result;
        }
        let key = module_cache_key(&module.name, "javascript");
        let namespace =
            self.realm
                .promise
                .modules
                .get(&key)
                .and_then(|record| match record.outcome {
                    ModuleOutcome::Evaluated(namespace) | ModuleOutcome::Deferred(namespace) => {
                        Some(namespace)
                    }
                    ModuleOutcome::Pending(_) => record.pending_namespace(),
                    ModuleOutcome::Errored(_) => None,
                });
        if let Some(namespace) = namespace
            && let Some(exports) = self.cached_static_exports(namespace)
            && !exports.is_empty()
        {
            return Ok(StaticModuleGraph::Linked {
                name: module.name,
                exports,
                incomplete: false,
            });
        }
        Ok(StaticModuleGraph::Unsupported)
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
            let mut remaining = Vec::new();
            let mut changed = false;
            for reexport in pending {
                let source = match &reexport {
                    crate::compile::StaticModuleReexport::Named { source, .. }
                    | crate::compile::StaticModuleReexport::Star { source }
                    | crate::compile::StaticModuleReexport::Namespace { source, .. } => source,
                };
                let dependency = self
                    .host_resolved_module(&module.name, source)
                    .map_err(|error| self.module_load_error(p, error))?;
                let Some(dependency) = dependency else {
                    return Ok(StaticModuleGraph::LinkError);
                };
                let StaticModuleGraph::Linked {
                    name: dependency_name,
                    exports: dependency_exports,
                    incomplete,
                } = self.resolve_static_module_graph(p, dependency, active)?
                else {
                    return Ok(StaticModuleGraph::Unsupported);
                };
                match links.add(reexport.clone(), dependency_name, dependency_exports) {
                    StaticModuleAdd::Added => changed = true,
                    StaticModuleAdd::Missing if incomplete => {
                        remaining.push(reexport);
                        continue;
                    }
                    StaticModuleAdd::Missing => return Ok(StaticModuleGraph::LinkError),
                    StaticModuleAdd::Conflict => return Ok(StaticModuleGraph::LinkError),
                }
                active.insert(identity.clone(), links.partial_exports());
            }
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
}
