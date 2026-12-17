//! The loaded application graph: which module imports which, under which specifiers, and the
//! name and hot object each ES module holds.

use super::watch::{WatchRole, Watched};
use crate::modules::js::{Context, node_state};
use quench_runtime::RootId;
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The loaded application graph and its watcher. Forward edges (importer to dependency,
/// with the specifiers that requested it) are authoritative; importers are derived when an
/// update needs them.
pub(crate) struct HmrState {
    entry: PathBuf,
    dependencies: FxHashMap<PathBuf, FxHashMap<PathBuf, FxHashSet<String>>>,
    pub(super) watched: FxHashMap<PathBuf, Watched>,
    /// Each ES module file's compiled names; one file under several names restarts.
    source_names: FxHashMap<PathBuf, FxHashSet<String>>,
    /// The live `import.meta.hot` of each ES module.
    esm_hot: FxHashMap<PathBuf, RootId>,
    /// `import.meta.hot.data` waiting for the replacement's `import.meta`.
    carried_data: FxHashMap<PathBuf, RootId>,
    pub(super) last_poll: Option<Instant>,
}

impl HmrState {
    pub(crate) fn new(entry: PathBuf) -> Self {
        let mut state = Self {
            entry: entry.clone(),
            dependencies: FxHashMap::default(),
            watched: FxHashMap::default(),
            source_names: FxHashMap::default(),
            esm_hot: FxHashMap::default(),
            carried_data: FxHashMap::default(),
            last_poll: None,
        };
        state.record_module(&entry);
        state
    }

    pub(crate) fn entry(&self) -> &Path {
        &self.entry
    }

    /// Application files are watched; packages are part of the graph (their importers
    /// still decide acceptance) but are not sources this process edits.
    pub(crate) fn watches(path: &Path) -> bool {
        path.is_absolute()
            && !path
                .components()
                .any(|component| component.as_os_str() == "node_modules")
    }

    pub(crate) fn record_module(&mut self, path: &Path) {
        if !path.is_absolute() || self.dependencies.contains_key(path) {
            return;
        }
        self.dependencies
            .insert(path.to_path_buf(), FxHashMap::default());
        if !Self::watches(path) {
            return;
        }
        self.watch(path, WatchRole::Source);
        for package in crate::host::shared_vm::commonjs::package_scope_files(path) {
            self.watch(&package, WatchRole::Metadata);
        }
    }

    pub(crate) fn record_dependency(
        &mut self,
        importer: &Path,
        dependency: &Path,
        specifier: Option<&str>,
    ) {
        if importer == dependency || !importer.is_absolute() || !dependency.is_absolute() {
            return;
        }
        self.record_module(importer);
        self.record_module(dependency);
        let specifiers = self
            .dependencies
            .get_mut(importer)
            .expect("the importer was just recorded")
            .entry(dependency.to_path_buf())
            .or_default();
        specifiers.extend(specifier.map(str::to_owned));
    }

    pub(crate) fn record_source_name(&mut self, path: &Path, name: &str) {
        if Self::watches(path) {
            self.source_names
                .entry(path.to_path_buf())
                .or_default()
                .insert(name.to_owned());
        }
    }

    /// The one name `path` compiled under as an ES module.
    pub(crate) fn source_name(&self, path: &Path) -> Option<&str> {
        let names = self.source_names.get(path)?;
        (names.len() == 1)
            .then(|| names.iter().next().map(String::as_str))
            .flatten()
    }

    /// The loaded modules that import `dependency`, with the specifiers each used.
    pub(crate) fn importers(&self, dependency: &Path) -> Vec<(PathBuf, Vec<String>)> {
        let mut importers = self
            .dependencies
            .iter()
            .filter_map(|(importer, dependencies)| {
                let mut specifiers = dependencies
                    .get(dependency)?
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>();
                specifiers.sort();
                Some((importer.clone(), specifiers))
            })
            .collect::<Vec<_>>();
        importers.sort();
        importers
    }

    /// A reloading module records its imports afresh; `restore_dependencies` undoes this.
    pub(crate) fn take_dependencies(
        &mut self,
        module: &Path,
    ) -> FxHashMap<PathBuf, FxHashSet<String>> {
        self.dependencies
            .get_mut(module)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub(crate) fn restore_dependencies(
        &mut self,
        module: &Path,
        dependencies: FxHashMap<PathBuf, FxHashSet<String>>,
    ) {
        self.dependencies.insert(module.to_path_buf(), dependencies);
    }

    pub(crate) fn esm_hot(&self, path: &Path) -> Option<RootId> {
        self.esm_hot.get(path).copied()
    }

    /// Install `hot` as `path`'s live `import.meta.hot`, returning the one it replaces.
    pub(crate) fn replace_esm_hot(&mut self, path: &Path, hot: Option<RootId>) -> Option<RootId> {
        match hot {
            Some(hot) => self.esm_hot.insert(path.to_path_buf(), hot),
            None => self.esm_hot.remove(path),
        }
    }

    pub(crate) fn replace_carried_data(
        &mut self,
        path: &Path,
        data: Option<RootId>,
    ) -> Option<RootId> {
        match data {
            Some(data) => self.carried_data.insert(path.to_path_buf(), data),
            None => self.carried_data.remove(path),
        }
    }
}

/// Run `operate` on the HMR state of a host that has one; callers are HMR operations.
pub(crate) fn with_state<R>(
    context: &mut Context<'_>,
    operate: impl FnOnce(&mut HmrState) -> R,
) -> R {
    let shared_state = node_state(context);
    let mut shared_state = shared_state.borrow_mut();
    operate(
        shared_state
            .loader
            .hmr
            .as_mut()
            .expect("HMR operations run only with HMR enabled"),
    )
}
