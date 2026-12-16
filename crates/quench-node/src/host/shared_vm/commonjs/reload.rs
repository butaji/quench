//! Hot module replacement of CommonJS modules: the HMR graph's edges and the replacement of a module record.

use super::*;
use rustc_hash::{FxHashMap, FxHashSet};

/// Record a CommonJS load in the HMR graph: `filename` as `parent`'s dependency, or as a
/// root module.
pub(super) fn record_hmr_load(
    context: &mut Context<'_>,
    parent: Option<RootId>,
    filename: &Path,
    specifier: Option<&str>,
) -> Result<(), RootedError> {
    if node_state(context).borrow().loader.hmr.is_none() {
        return Ok(());
    }
    let importer = match parent {
        Some(parent) => {
            let importer = get(context, parent, "filename")?;
            context.string_text(importer)?.map(PathBuf::from)
        }
        None => None,
    };
    crate::host::hmr::with_state(context, |state| match importer {
        Some(importer) => state.record_dependency(&importer, filename, specifier),
        None => state.record_module(filename),
    });
    Ok(())
}

/// Whether the CommonJS loader holds `path`'s module record.
pub(crate) fn hmr_loaded(context: &mut Context<'_>, path: &Path) -> Result<bool, RootedError> {
    let cache = commonjs_cache(context)?;
    let module = get(context, cache, &path.to_string_lossy())?;
    context.is_object_rooted(module)
}

/// Replace the CommonJS module at `path` with a new record executed from its file, when
/// it or its importers accept the update; false when it must restart instead. A failure
/// restores the prior record, its graph edges and its importers' children.
pub(crate) fn hmr_replace(context: &mut Context<'_>, path: &Path) -> Result<bool, RootedError> {
    let Some(swap) = plan_hot_swap(context, path)? else {
        return Ok(false);
    };
    let Some(data) = retire_old_record(context, &swap)? else {
        return Ok(false);
    };
    let dependencies = crate::host::hmr::with_state(context, |state| state.take_dependencies(path));
    let parents = replacement_parents(context, &swap)?;
    let mut new_module = None;
    let replaced = swap_in(context, path, &swap, &parents, data, &mut new_module);
    if replaced.is_err() {
        restore_old_record(context, path, &swap, &parents, new_module, dependencies)?;
    }
    replaced
}

/// What a hot replacement of one CommonJS module is planned from, read before anything runs.
struct HotSwap {
    key: String,
    old_module: RootId,
    old_hot: RootId,
    old_main: RootId,
    process: RootId,
    old_parent: RootId,
    declared: Option<quench_runtime::SourceKind>,
    entry: bool,
    importers: Vec<RootId>,
    plan: crate::host::hmr::AcceptPlan,
}

/// Plans the replacement of `path`: `None` when it is not replaceable in place (JSON, an ES
/// module, no hot object, or no accepting update), so it must restart.
fn plan_hot_swap(context: &mut Context<'_>, path: &Path) -> Result<Option<HotSwap>, RootedError> {
    let Some(declared) = replaceable_declared_kind(path)? else {
        return Ok(None);
    };
    let key = path.to_string_lossy().into_owned();
    let cache = commonjs_cache(context)?;
    let old_module = get(context, cache, &key)?;
    let old_hot = get(context, old_module, "hot")?;
    if !context.is_object_rooted(old_hot)? {
        return Ok(None);
    }
    let (entry, importer_paths) = crate::host::hmr::with_state(context, |state| {
        (state.entry() == path, state.importers(path))
    });
    let Some((importers, plan)) = accept_update(context, cache, old_hot, importer_paths)? else {
        return Ok(None);
    };
    let (process, old_main, old_parent) = old_record_links(context, old_module)?;
    Ok(Some(HotSwap {
        key,
        old_module,
        old_hot,
        old_main,
        process,
        old_parent,
        declared,
        entry,
        importers,
        plan,
    }))
}

/// The declared kind of a file that hot replacement may run in place: `None` for JSON and ES
/// modules, which cannot be replaced this way.
fn replaceable_declared_kind(
    path: &Path,
) -> Result<Option<Option<quench_runtime::SourceKind>>, RootedError> {
    if path
        .extension()
        .is_some_and(|extension| extension == "json")
    {
        return Ok(None);
    }
    let declared = declared_source_kind(&real_path_for_kind(path).map_err(RootedError::host)?)
        .map_err(RootedError::host)?;
    if declared == Some(quench_runtime::SourceKind::Module) {
        return Ok(None);
    }
    Ok(Some(declared))
}

/// The accepting plan of an update to the module with hot object `old_hot`, with the importers
/// that hold a record; `None` when no accepting update exists.
fn accept_update(
    context: &mut Context<'_>,
    cache: RootId,
    old_hot: RootId,
    importer_paths: Vec<(PathBuf, Vec<String>)>,
) -> Result<Option<(Vec<RootId>, crate::host::hmr::AcceptPlan)>, RootedError> {
    let (importers, importer_hots) = importer_hot_slots(context, cache, importer_paths)?;
    let system = crate::host::hmr::ModuleSystem::CommonJs;
    let plan = crate::host::hmr::accept_plan(context, system, Some(old_hot), &importer_hots)?;
    Ok(plan.map(|plan| (importers, plan)))
}

/// The importers that hold a record, with each one's hot object (none without the hot API), and
/// the specifiers each imports the module by.
fn importer_hot_slots(
    context: &mut Context<'_>,
    cache: RootId,
    importer_paths: Vec<(PathBuf, Vec<String>)>,
) -> Result<(Vec<RootId>, Vec<(Option<RootId>, Vec<String>)>), RootedError> {
    let mut importers = Vec::with_capacity(importer_paths.len());
    let mut importer_hots = Vec::with_capacity(importer_paths.len());
    for (importer, specifiers) in importer_paths {
        let module = get(context, cache, &importer.to_string_lossy())?;
        let hot = if context.is_object_rooted(module)? {
            importers.push(module);
            let hot = get(context, module, "hot")?;
            context.is_object_rooted(hot)?.then_some(hot)
        } else {
            None
        };
        importer_hots.push((hot, specifiers));
    }
    Ok((importers, importer_hots))
}

/// The process, its `mainModule` and the old record's parent, as they stand before the old
/// record is disposed.
fn old_record_links(
    context: &mut Context<'_>,
    old_module: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("shared process module is not initialized"))?;
    let old_main = get(context, process, "mainModule")?;
    let old_parent = first_module_parent(context, old_module)?;
    Ok((process, old_main, old_parent))
}

/// Disposes the old record's hot object and marks it inactive; `None` when it rejected the update.
fn retire_old_record(
    context: &mut Context<'_>,
    swap: &HotSwap,
) -> Result<Option<RootId>, RootedError> {
    let data = crate::host::hmr::dispose(context, swap.old_hot)?;
    if crate::host::hmr::rejected(context, swap.old_hot)? {
        return Ok(None);
    }
    crate::host::hmr::set_active(context, swap.old_hot, false)?;
    Ok(Some(data))
}

/// The records that must re-link to the replacement: the importers, and the old module's parent.
fn replacement_parents(
    context: &mut Context<'_>,
    swap: &HotSwap,
) -> Result<Vec<RootId>, RootedError> {
    let mut parents = swap.importers.clone();
    if context.is_object_rooted(swap.old_parent)?
        && !parents
            .iter()
            .any(|&parent| context.rooted_value(parent) == context.rooted_value(swap.old_parent))
    {
        parents.push(swap.old_parent);
    }
    Ok(parents)
}

/// Executes the replacement record for `path` and moves the graph links onto it; `new_module`
/// records it so a failure can undo the link.
fn swap_in(
    context: &mut Context<'_>,
    path: &Path,
    swap: &HotSwap,
    parents: &[RootId],
    data: RootId,
    new_module: &mut Option<RootId>,
) -> Result<bool, RootedError> {
    let parent = if swap.entry {
        None
    } else {
        swap.importers.first().copied()
    };
    let module = module_record(context, path, parent, swap.entry)?;
    *new_module = Some(module);
    let hot = get(context, module, "hot")?;
    crate::host::hmr::set_data(context, hot, data)?;
    let cache = commonjs_cache(context)?;
    context.assign_named_property_rooted(cache, &swap.key, module)?;
    let source = ModuleSource {
        key: &swap.key,
        module,
        filename: path,
        parent,
        declared: swap.declared,
    };
    let exports = execute_module(context, source)?;
    for &parent in parents {
        transition_child(context, parent, swap.old_module, ChildTransition::Detach)?;
    }
    for &importer in &swap.importers {
        transition_child(context, importer, module, ChildTransition::Attach)?;
    }
    crate::host::hmr::invoke_accept_callbacks(context, &swap.plan.callbacks, exports)?;
    update_accepted(context, hot, swap)
}

/// Whether the replacement stands: neither its own hot object nor the old one nor the accepting
/// importers' reject it.
fn update_accepted(
    context: &mut Context<'_>,
    hot: RootId,
    swap: &HotSwap,
) -> Result<bool, RootedError> {
    let mut accepted = !crate::host::hmr::rejected(context, hot)?;
    for hot in std::iter::once(swap.old_hot).chain(swap.plan.importer_hots.iter().copied()) {
        accepted &= !crate::host::hmr::rejected(context, hot)?;
    }
    Ok(accepted)
}

/// Undoes a failed replacement: the old record's graph edges, its importers' and parent's links,
/// the process `mainModule` and the cache entry return to the prior record.
fn restore_old_record(
    context: &mut Context<'_>,
    path: &Path,
    swap: &HotSwap,
    parents: &[RootId],
    new_module: Option<RootId>,
    dependencies: FxHashMap<PathBuf, FxHashSet<String>>,
) -> Result<(), RootedError> {
    crate::host::hmr::with_state(context, |state| {
        state.restore_dependencies(path, dependencies)
    });
    if let Some(module) = new_module {
        for &importer in &swap.importers {
            transition_child(context, importer, module, ChildTransition::Detach)?;
        }
    }
    for &parent in parents {
        transition_child(context, parent, swap.old_module, ChildTransition::Attach)?;
    }
    set(context, swap.process, "mainModule", swap.old_main)?;
    let cache = commonjs_cache(context)?;
    context.assign_named_property_rooted(cache, &swap.key, swap.old_module)?;
    crate::host::hmr::set_active(context, swap.old_hot, true)?;
    Ok(())
}
