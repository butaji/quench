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
    /// Initialization reaches a file that is still in progress. `files` lists the cycle in request order,
    /// starting at the file reached again. The engine cuts a cycle at the module in progress, and no
    /// residual program records where, so the closed world refuses the cycle rather than guess the cut.
    Cycle { files: Vec<PathBuf> },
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
            Self::Cycle { files } => {
                let cycle = files
                    .iter()
                    .chain(files.first())
                    .map(|file| file.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" -> ");
                write!(formatter, "cycle: {cycle} initializes itself, and the closed world does not cut a cycle")
            }
        }
    }
}

/// The files `entry` initializes, in the order the engine evaluates them: each file's evaluation
/// requests in source order, then the file itself. A file that is already complete is not entered
/// again; a file reached while still in progress is a `Gap::Cycle`.
pub(super) fn initialization_order(
    entry: &Path,
    graph: &DependencyGraph,
) -> Result<Vec<PathBuf>, Gap> {
    let mut walk = Walk::default();
    initialize(entry, graph, &mut walk)?;
    Ok(walk.order)
}

/// The initialization walk: the files in progress, outermost first, the files complete, and the order.
#[derive(Default)]
struct Walk {
    in_progress: Vec<PathBuf>,
    completed: BTreeSet<PathBuf>,
    order: Vec<PathBuf>,
}

/// Appends `file` to the walk's order after the files its evaluation requests initialize.
fn initialize(file: &Path, graph: &DependencyGraph, walk: &mut Walk) -> Result<(), Gap> {
    if walk.completed.contains(file) {
        return Ok(());
    }
    if let Some(start) = walk.in_progress.iter().position(|entered| entered == file) {
        return Err(Gap::Cycle {
            files: walk.in_progress[start..].to_vec(),
        });
    }
    if loads_files(file, graph) {
        return Err(Gap::RequireOrder { from: file.to_path_buf() });
    }
    walk.in_progress.push(file.to_path_buf());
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
        initialize(target, graph, walk)?;
    }
    walk.in_progress.pop();
    walk.completed.insert(file.to_path_buf());
    walk.order.push(file.to_path_buf());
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
