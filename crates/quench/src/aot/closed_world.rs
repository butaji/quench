//! The closed world of a module graph: the order its files initialize in, as the engine evaluates
//! them (`Vm::evaluate_module_requests`), and the gap that keeps the graph from one residual program.

use super::DependencyGraph;
use crate::host::shared_vm::commonjs::is_builtin_specifier;
use quench_runtime::SourceKind;
use quench_runtime::bytecode::ModuleRequestPhase;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// What the closed world of a graph lacks before it is one residual program.
pub(super) enum Gap {
    /// An evaluated request names no resolved file, so the graph does not close over it.
    UnresolvedEvaluation { from: PathBuf, specifier: String },
    /// A CommonJS file loads files: its `require` calls run in execution order, which the graph
    /// does not record.
    RequireOrder { from: PathBuf },
    /// The graph has `files` source files but a residual program holds one module body and its
    /// link records; the closed world initializes `bodies` bodies in order.
    SeveralBodies { bodies: usize, files: usize },
}

impl std::fmt::Display for Gap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnresolvedEvaluation { from, specifier } => write!(
                formatter,
                "unresolved evaluation: {specifier} from {} resolves to no file of the graph",
                from.display()
            ),
            Self::RequireOrder { from } => write!(
                formatter,
                "require order: {} loads files at run time, in an order the graph does not record",
                from.display()
            ),
            Self::SeveralBodies { bodies, files } => write!(
                formatter,
                "{files} source files: a residual program holds one module body and its link records, \
                 and the closed world initializes {bodies} module bodies in order"
            ),
        }
    }
}

/// The files `entry` initializes, in the order the engine evaluates them: each file's evaluation
/// requests in source order, then the file itself. A file is entered once, so a cycle is cut where the
/// engine cuts it, at the module that is already in progress.
pub(super) fn initialization_order(
    entry: &Path,
    graph: &DependencyGraph,
) -> Result<Vec<PathBuf>, Gap> {
    let mut order = Vec::new();
    let mut entered = BTreeSet::new();
    initialize(entry, graph, &mut entered, &mut order)?;
    Ok(order)
}

/// Appends `file` to `order` after the files its evaluation requests initialize.
fn initialize(
    file: &Path,
    graph: &DependencyGraph,
    entered: &mut BTreeSet<PathBuf>,
    order: &mut Vec<PathBuf>,
) -> Result<(), Gap> {
    if !entered.insert(file.to_path_buf()) {
        return Ok(());
    }
    if loads_files(file, graph) {
        return Err(Gap::RequireOrder { from: file.to_path_buf() });
    }
    for request in graph.module_requests.get(file).into_iter().flatten() {
        // A builtin is a host module, not a file of the graph: it has no body to order.
        if request.phase != ModuleRequestPhase::Evaluation || is_builtin_specifier(&request.source) {
            continue;
        }
        let target = graph
            .resolutions
            .get(&(file.to_path_buf(), request.source.clone()))
            .ok_or_else(|| Gap::UnresolvedEvaluation {
                from: file.to_path_buf(),
                specifier: request.source.clone(),
            })?;
        initialize(target, graph, entered, order)?;
    }
    order.push(file.to_path_buf());
    Ok(())
}

/// Whether `file` is a CommonJS script that resolves a file of the graph: its loads are `require`
/// calls, which run where the script executes them.
fn loads_files(file: &Path, graph: &DependencyGraph) -> bool {
    let script = graph
        .files
        .get(file)
        .is_some_and(|module| module.kind == SourceKind::Script);
    script
        && graph
            .resolutions
            .range((file.to_path_buf(), String::new())..)
            .next()
            .is_some_and(|((from, _), _)| from == file)
}
