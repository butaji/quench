//! Static export resolution: a module's graph node, its export names and star exports, and where each export resolves.

use super::*;

mod nodes;

impl Vm {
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
                    let Some(dependency_names) =
                        self.static_star_export_names(p, module, source, nodes, visited)?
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

    /// The export names a star re-export of `source` contributes, or `None` when that source
    /// cannot be resolved.
    fn static_star_export_names(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        source: &String,
        nodes: &mut StaticModuleNodes,
        visited: &mut FxHashSet<ModuleIdentity>,
    ) -> Result<Option<Vec<String>>, JsError> {
        let Some(dependency) = self.static_node_dependency(p, module, source, nodes)? else {
            return Ok(None);
        };
        self.static_module_export_names(p, &dependency, nodes, visited)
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
        if let Some(record) = self.core.realm.promise.modules.get(&key)
            && let Some(program) = record
                .program
                .and_then(|program| self.program_state.programs.get(program))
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
        let node = nodes
            .get(&crate::module_identity::normalize(std::path::Path::new(
                &module.name,
            )))
            .cloned();
        if let Some(node) = &node
            && let Some(name) = node.dependencies.borrow().get(source)
            && nodes.contains_key(&crate::module_identity::normalize(std::path::Path::new(
                name,
            )))
        {
            return Ok(Some(ModuleSource::text(name.clone(), "")));
        }
        let dependency = self.static_module_dependency(p, &module.name, source)?;
        if let (Some(node), Some(dependency)) = (&node, &dependency) {
            node.dependencies
                .borrow_mut()
                .insert(source.to_owned(), dependency.name.clone());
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
                index
                    .exporters
                    .entry(name.clone())
                    .or_default()
                    .push(position);
            }
            index
                .dependencies
                .push(ModuleSource::text(dependency.name, ""));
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
            Some(StaticExportSite::Reexport(index)) => {
                return self.resolve_reexport(
                    p,
                    module,
                    &node.reexports[index],
                    nodes,
                    resolve_set,
                );
            }
            None => self.resolve_star_export(p, module, &node, name, nodes, resolve_set),
        }
    }

    /// The resolution of a name no local or named re-export of `module` provides: the star
    /// re-exports supply it, and `default` never comes from a star.
    fn resolve_star_export(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        node: &Rc<StaticModuleNode>,
        name: &str,
        nodes: &mut StaticModuleNodes,
        resolve_set: &mut StaticModuleResolveSet,
    ) -> Result<StaticModuleResolution, JsError> {
        if name == "default" {
            return Ok(StaticModuleResolution::Missing);
        }
        let Some(candidates) = self.star_candidates(p, module, node, name, nodes)? else {
            return Ok(StaticModuleResolution::Missing);
        };
        self.resolve_star_candidates(p, candidates, name, nodes, resolve_set)
    }

    /// The resolution of a name a module re-exports: a named re-export follows its source, and a
    /// namespace re-export is a namespace of its source.
    fn resolve_reexport(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        reexport: &crate::compile::StaticModuleReexport,
        nodes: &mut StaticModuleNodes,
        resolve_set: &mut StaticModuleResolveSet,
    ) -> Result<StaticModuleResolution, JsError> {
        match reexport {
            crate::compile::StaticModuleReexport::Named {
                source, imported, ..
            } => {
                let Some(dependency) = self.static_node_dependency(p, module, source, nodes)?
                else {
                    return Ok(StaticModuleResolution::Missing);
                };
                self.resolve_static_module_export(p, &dependency, imported, nodes, resolve_set)
            }
            crate::compile::StaticModuleReexport::Namespace { source, .. } => {
                self.resolve_namespace_reexport(p, module, source, nodes)
            }
            crate::compile::StaticModuleReexport::Star { .. } => {
                unreachable!("star re-exports define no named site")
            }
        }
    }

    /// A namespace re-export: the source's namespace, cached when it exists, else one built from
    /// the source's export names.
    fn resolve_namespace_reexport(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        source: &String,
        nodes: &mut StaticModuleNodes,
    ) -> Result<StaticModuleResolution, JsError> {
        let Some(dependency) = self.static_node_dependency(p, module, source, nodes)? else {
            return Ok(StaticModuleResolution::Missing);
        };
        if let Some(namespace) = self.cached_dependency_namespace(&dependency) {
            return Ok(StaticModuleResolution::Binding(StaticModuleValue::Cached(
                namespace,
            )));
        }
        let Some(names) =
            self.static_module_export_names(p, &dependency, nodes, &mut FxHashSet::default())?
        else {
            return Ok(StaticModuleResolution::Unsupported);
        };
        let Some(exports) = self.namespace_export_values(p, &dependency, names, nodes)? else {
            return Ok(StaticModuleResolution::Unsupported);
        };
        Ok(StaticModuleResolution::Binding(
            StaticModuleValue::Namespace {
                name: dependency.name,
                exports,
            },
        ))
    }

    /// The binding of each of a namespace's `names`, resolved from `dependency`; `None` when one
    /// of them is unsupported.
    pub(super) fn namespace_export_values(
        &mut self,
        p: &ResidualProgram,
        dependency: &ModuleSource,
        names: Vec<String>,
        nodes: &mut StaticModuleNodes,
    ) -> Result<Option<Vec<(String, StaticModuleValue)>>, JsError> {
        let mut exports = Vec::new();
        for name in names {
            match self.resolve_static_module_export(
                p,
                dependency,
                &name,
                nodes,
                &mut StaticModuleResolveSet::default(),
            )? {
                StaticModuleResolution::Binding(value) => exports.push((name, value)),
                StaticModuleResolution::Missing | StaticModuleResolution::Ambiguous => {}
                StaticModuleResolution::Unsupported => return Ok(None),
            }
        }
        Ok(Some(exports))
    }

    /// The namespace a dependency's record already holds, when it has one.
    pub(super) fn cached_dependency_namespace(&self, dependency: &ModuleSource) -> Option<Value> {
        let key = module_cache_key(&dependency.name, "javascript");
        self.core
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
            })
    }

    /// The star modules that can provide `name`, in source order: those GetExportedNames finds
    /// it in (`static_module_exported_name_set`). `None` when a star source cannot be resolved.
    fn star_candidates(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        node: &Rc<StaticModuleNode>,
        name: &str,
        nodes: &mut StaticModuleNodes,
    ) -> Result<Option<Vec<ModuleSource>>, JsError> {
        let candidates = match self.static_star_index(p, module, node, nodes)? {
            Some(index) => index
                .exporters
                .get(name)
                .map_or_else(Vec::new, |positions| {
                    positions
                        .iter()
                        .map(|&position| index.dependencies[position].clone())
                        .collect()
                }),
            None => {
                let Some(candidates) =
                    self.unindexed_star_candidates(p, module, node, name, nodes)?
                else {
                    return Ok(None);
                };
                candidates
            }
        };
        Ok(Some(candidates))
    }

    /// The star candidates of `name` found by walking the star re-exports one by one, for a module
    /// without a star index. `None` when a star source cannot be resolved.
    fn unindexed_star_candidates(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        node: &Rc<StaticModuleNode>,
        name: &str,
        nodes: &mut StaticModuleNodes,
    ) -> Result<Option<Vec<ModuleSource>>, JsError> {
        let mut candidates = Vec::new();
        for reexport in &node.reexports {
            let crate::compile::StaticModuleReexport::Star { source } = reexport else {
                continue;
            };
            let Some(dependency) = self.static_node_dependency(p, module, source, nodes)? else {
                return Ok(None);
            };
            if !self
                .static_module_exported_name_set(p, &dependency, nodes)?
                .is_some_and(|names| !names.contains(name))
            {
                candidates.push(dependency);
            }
        }
        Ok(Some(candidates))
    }

    /// The one binding the star candidates agree on; a disagreement is ambiguous.
    fn resolve_star_candidates(
        &mut self,
        p: &ResidualProgram,
        candidates: Vec<ModuleSource>,
        name: &str,
        nodes: &mut StaticModuleNodes,
        resolve_set: &mut StaticModuleResolveSet,
    ) -> Result<StaticModuleResolution, JsError> {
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

    pub(in crate::vm) fn cached_static_exports(
        &self,
        namespace: Value,
    ) -> Option<Vec<(String, StaticModuleValue)>> {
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

/// The constant exports of a module whose source only declares constants.
pub(super) fn constant_static_exports(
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
