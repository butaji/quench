//! The module graph: ES module records linked statically, evaluated synchronously or
//! asynchronously, deferred or dynamically imported, and the namespaces they expose.

use super::module::{ModuleEvaluationStack, ModuleOutcome, ModulePhase, ModuleRecord};
use super::promise::PromiseState;
use super::*;
use crate::{ModuleSource, module_identity::ModuleIdentity};
use rustc_hash::FxHashSet;

/// The module type of an import without a `type` attribute.
const JAVASCRIPT_MODULE_TYPE: &str = "javascript";

mod async_evaluation;
mod deferred;
mod dynamic_import;
mod evaluation;
mod imports;
mod instantiation;
mod namespace;
mod sources;
mod static_exports;
mod static_links;
mod static_programs;

pub(super) fn module_cache_key(name: &str, module_type: &str) -> String {
    format!(
        "{}:{module_type}",
        crate::module_identity::normalized_text(name)
    )
}

fn self_import_referrer(referrer: &str, resolved: &str) -> bool {
    crate::module_identity::normalize(std::path::Path::new(referrer))
        == crate::module_identity::normalize(std::path::Path::new(resolved))
}

#[derive(Clone)]
enum StaticModuleValue {
    Constant {
        module: String,
        export: String,
        value: Constant,
    },
    Cached(Value),
    ModuleSource(Value),
    Binding {
        program: ProgramId,
        slot: u16,
        value: Value,
    },
    Namespace {
        name: String,
        exports: Vec<(String, StaticModuleValue)>,
    },
}

type ActiveModuleExports = FxHashMap<ModuleIdentity, Vec<(String, StaticModuleValue)>>;

type StaticModuleNodes = FxHashMap<ModuleIdentity, Rc<StaticModuleNode>>;

type StaticModuleResolveSet = FxHashSet<(ModuleIdentity, String)>;

/// A module's static exports: its own bindings and its re-exports. Each resolution step
/// looks a name up once, so resolving every export of a module is linear in its exports.
struct StaticModuleNode {
    locals: Vec<(String, StaticModuleValue)>,
    reexports: Vec<crate::compile::StaticModuleReexport>,
    /// Where each export name is defined: a local binding wins over a named or namespace
    /// re-export, and an earlier re-export over a later one. Star re-exports are unnamed.
    sites: FxHashMap<String, StaticExportSite>,
    /// The module each of its requests names, by specifier (`Vm::static_node_dependency`):
    /// resolving every export of a module walks the same edges once per name.
    dependencies: std::cell::RefCell<FxHashMap<String, String>>,
    /// GetExportedNames from this module with an empty export-star set, once known
    /// (`Vm::static_module_exported_name_set`); `None` inside when unsupported.
    exported_names: std::cell::OnceCell<Option<Rc<FxHashSet<String>>>>,
    /// Its star re-exports, indexed once (`Vm::static_star_index`); `None` inside when one
    /// of them does not resolve or is unsupported, and each lookup then walks them in order.
    stars: std::cell::OnceCell<Option<Rc<StaticStarIndex>>>,
}

/// A module's star re-exports: their modules in source order and, for each name one of them
/// exports, which of them do, so a name's ResolveExport visits only those.
#[derive(Default)]
struct StaticStarIndex {
    dependencies: Vec<ModuleSource>,
    exporters: FxHashMap<String, Vec<usize>>,
}

#[derive(Clone, Copy)]
enum StaticExportSite {
    Local(usize),
    Reexport(usize),
}

impl StaticModuleNode {
    fn new(
        locals: Vec<(String, StaticModuleValue)>,
        reexports: Vec<crate::compile::StaticModuleReexport>,
    ) -> Rc<Self> {
        let mut sites = FxHashMap::default();
        for (index, (name, _)) in locals.iter().enumerate() {
            sites
                .entry(name.clone())
                .or_insert(StaticExportSite::Local(index));
        }
        for (index, reexport) in reexports.iter().enumerate() {
            if let crate::compile::StaticModuleReexport::Named { exported, .. }
            | crate::compile::StaticModuleReexport::Namespace { exported, .. } = reexport
            {
                sites
                    .entry(exported.clone())
                    .or_insert(StaticExportSite::Reexport(index));
            }
        }
        Rc::new(Self {
            locals,
            reexports,
            sites,
            dependencies: Default::default(),
            exported_names: Default::default(),
            stars: Default::default(),
        })
    }
}

enum StaticModuleResolution {
    Binding(StaticModuleValue),
    Missing,
    Ambiguous,
    Unsupported,
}

enum StaticModuleGraph {
    Linked {
        name: String,
        exports: Vec<(String, StaticModuleValue)>,
        incomplete: bool,
    },
    Unsupported,
    LinkError,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StaticModuleAdd {
    Added,
    Missing,
    Conflict,
}

#[derive(Default)]
struct StaticModuleLinks {
    explicit: FxHashMap<String, StaticModuleValue>,
    stars: FxHashMap<String, StaticModuleValue>,
    ambiguous: FxHashSet<String>,
}

impl StaticModuleLinks {
    fn add_local(&mut self, name: String, value: StaticModuleValue) -> StaticModuleAdd {
        self.insert_explicit(name, value)
    }

    fn add_locals(&mut self, locals: Vec<(String, StaticModuleValue)>) -> StaticModuleAdd {
        for (name, value) in locals {
            if self.add_local(name, value) != StaticModuleAdd::Added {
                return StaticModuleAdd::Conflict;
            }
        }
        StaticModuleAdd::Added
    }

    fn add(
        &mut self,
        reexport: crate::compile::StaticModuleReexport,
        dependency: String,
        exports: Vec<(String, StaticModuleValue)>,
    ) -> StaticModuleAdd {
        match reexport {
            crate::compile::StaticModuleReexport::Named {
                imported, exported, ..
            } => {
                let Some(value) = exports
                    .into_iter()
                    .find_map(|(name, value)| (name == imported).then_some(value))
                else {
                    return StaticModuleAdd::Missing;
                };
                self.insert_explicit(exported, value)
            }
            crate::compile::StaticModuleReexport::Namespace { exported, .. } => self
                .insert_explicit(
                    exported,
                    StaticModuleValue::Namespace {
                        name: dependency,
                        exports,
                    },
                ),
            crate::compile::StaticModuleReexport::Star { .. } => {
                for (name, value) in exports {
                    if name == "default"
                        || self.explicit.contains_key(&name)
                        || self.ambiguous.contains(&name)
                    {
                        continue;
                    }
                    match self.stars.get(&name) {
                        Some(existing) if same_static_module_binding(existing, &value) => {}
                        Some(_) => {
                            self.stars.remove(&name);
                            self.ambiguous.insert(name);
                        }
                        None => {
                            self.stars.insert(name, value);
                        }
                    }
                }
                StaticModuleAdd::Added
            }
        }
    }

    fn insert_explicit(&mut self, name: String, value: StaticModuleValue) -> StaticModuleAdd {
        if self.explicit.insert(name, value).is_some() {
            StaticModuleAdd::Conflict
        } else {
            StaticModuleAdd::Added
        }
    }

    fn partial_exports(&self) -> Vec<(String, StaticModuleValue)> {
        let mut exports = self.explicit.clone();
        exports.extend(self.stars.clone());
        let mut exports = exports.into_iter().collect::<Vec<_>>();
        exports.sort_by(|left, right| left.0.encode_utf16().cmp(right.0.encode_utf16()));
        exports
    }

    fn finish(self, name: String, incomplete: bool) -> StaticModuleGraph {
        let exports = self.partial_exports();
        StaticModuleGraph::Linked {
            name,
            exports,
            incomplete,
        }
    }
}

fn same_static_module_binding(left: &StaticModuleValue, right: &StaticModuleValue) -> bool {
    match (left, right) {
        (
            StaticModuleValue::Binding {
                program: left_program,
                slot: left_slot,
                ..
            },
            StaticModuleValue::Binding {
                program: right_program,
                slot: right_slot,
                ..
            },
        ) => left_program == right_program && left_slot == right_slot,
        (
            StaticModuleValue::Constant {
                module: left_module,
                export: left_export,
                ..
            },
            StaticModuleValue::Constant {
                module: right_module,
                export: right_export,
                ..
            },
        ) => {
            left_export == right_export
                && crate::module_identity::normalize(std::path::Path::new(left_module))
                    == crate::module_identity::normalize(std::path::Path::new(right_module))
        }
        (
            StaticModuleValue::Namespace { name: left, .. },
            StaticModuleValue::Namespace { name: right, .. },
        ) => {
            crate::module_identity::normalize(std::path::Path::new(left))
                == crate::module_identity::normalize(std::path::Path::new(right))
        }
        (StaticModuleValue::Cached(left), StaticModuleValue::Cached(right)) => left == right,
        (StaticModuleValue::ModuleSource(left), StaticModuleValue::ModuleSource(right)) => {
            left == right
        }
        _ => false,
    }
}

#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub(super) struct DynamicImportJob {
    pub(super) cache_key: String,
    pub(super) module: ModuleSource,
    pub(super) promise: Value,
    pub(super) realm: Value,
    /// Absent is the default JavaScript request; synthetic types retain their attribute.
    pub(super) module_type: Option<String>,
}

impl DynamicImportJob {
    pub(super) fn roots(&self) -> [Value; 2] {
        [self.promise, self.realm]
    }
}

/// The compile-cache part naming a static module's analysis (`Vm::static_module_analysis`).
const STATIC_MODULE_ANALYSIS_GOAL: &str = "static-module-analysis";

/// The slot of each atom among a function's locals: the first slot naming it, as a scan from
/// the first local finds it. Module linking looks up every import, export and hoisted binding.
fn local_slots(function: &crate::bytecode::Function) -> FxHashMap<Atom, usize> {
    let mut slots =
        FxHashMap::with_capacity_and_hasher(function.local_atoms.len(), Default::default());
    for (slot, atom) in function.local_atoms.iter().enumerate() {
        slots.entry(*atom).or_insert(slot);
    }
    slots
}
