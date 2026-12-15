//! The closed world of a module graph: the order its files initialize in, as the engine evaluates
//! them (`Vm::evaluate_module_requests`), and the gap that keeps the graph from one residual program.

use super::{DependencyGraph, ModuleAssets};
use crate::host::shared_vm::{commonjs::is_builtin_specifier, referrer_location};
use quench_runtime::bytecode::ModuleRequestPhase;
use quench_edge::id::{Id, ImageFile};
use quench_runtime::SourceKind;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// What the closed world of a graph lacks before it is one residual program.
pub(super) enum Gap {
    TooManyFiles,
    /// An evaluated request names no resolved file, so the graph does not close over it.
    UnresolvedEvaluation { from: PathBuf, specifier: String },
    /// A CommonJS file loads files: its `require` calls run in execution order, which the graph
    /// does not record.
    RequireOrder { from: PathBuf },
    /// Initialization reaches a file that is still in progress. `files` lists the cycle in request order,
    /// starting at the file reached again. The engine cuts a cycle at the module in progress, and no
    /// residual program records where, so the closed world refuses the cycle rather than guess the cut.
    Cycle { files: Vec<PathBuf> },
}

impl std::fmt::Display for Gap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyFiles => formatter.write_str("image exceeds its file index space"),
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

/// An image file is sealed when all its dependencies already have indices.
pub(super) struct FileSpec {
    path: PathBuf,
    targets: BTreeMap<String, Id<ImageFile>>,
}

impl FileSpec {
    pub(super) fn alone(path: &Path) -> Self {
        Self { path: path.to_owned(), targets: BTreeMap::new() }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn target(&self, source: &str) -> Option<Id<ImageFile>> {
        self.targets.get(source).copied()
    }
}

/// The files `entry` initializes, in the order the engine evaluates them: each file's evaluation
/// requests in source order, then the file itself. A file that is already complete is not entered
/// again; a file reached while still in progress is a `Gap::Cycle`.
pub(super) fn initialization_order(
    entry: &Path,
    graph: &DependencyGraph,
    assets: &ModuleAssets,
) -> Result<Vec<FileSpec>, Gap> {
    if graph.module_requests.get(entry).is_none_or(Vec::is_empty) {
        return if loads_files(entry, graph) {
            Err(Gap::RequireOrder { from: entry.to_owned() })
        } else {
            Ok(vec![FileSpec::alone(entry)])
        };
    }
    let mut walk = Walk::default();
    let name = url::Url::from_file_path(entry).ok().and_then(|url| {
        assets.imports.get(&(super::compiler::NATIVE_ENTRY_NAME.into(), url.into()))
    });
    initialize(entry, name.map(String::as_str), graph, assets, &mut walk)?;
    Ok(walk.order)
}

/// The initialization walk: the files in progress, outermost first, the files complete, and the order.
#[derive(Default)]
struct Walk<'a> {
    in_progress: Vec<&'a Path>,
    completed: BTreeMap<&'a Path, Id<ImageFile>>,
    order: Vec<FileSpec>,
}

/// The cycle `file` closes when it is entered again while in progress, from its first entry on.
fn cycle_gap(walk: &Walk<'_>, file: &Path) -> Option<Gap> {
    let start = walk.in_progress.iter().position(|&entered| entered == file)?;
    Some(Gap::Cycle {
        files: walk.in_progress[start..]
            .iter()
            .map(|path| path.to_path_buf())
            .collect(),
    })
}

/// Appends `file` to the walk's order after the files its evaluation requests initialize.
fn initialize<'a>(
    file: &'a Path,
    name: Option<&str>,
    graph: &'a DependencyGraph,
    assets: &'a ModuleAssets,
    walk: &mut Walk<'a>,
) -> Result<Id<ImageFile>, Gap> {
    if let Some(&id) = walk.completed.get(file) {
        return Ok(id);
    }
    if let Some(gap) = cycle_gap(walk, file) {
        return Err(gap);
    }
    if loads_files(file, graph) {
        return Err(Gap::RequireOrder { from: file.to_path_buf() });
    }
    walk.in_progress.push(file);
    let mut spec = FileSpec::alone(file);
    for request in graph.module_requests.get(file).into_iter().flatten() {
        let source = &request.source;
        if request.phase != ModuleRequestPhase::Evaluation || is_builtin_specifier(source) {
            continue;
        }
        let (target, resolved) = evaluation_target(graph, assets, file, name, source)?;
        let id = initialize(target, Some(resolved), graph, assets, walk)?;
        spec.targets.insert(source.clone(), id);
    }
    walk.in_progress.pop();
    let id = next_file_id(walk)?;
    walk.completed.insert(file, id);
    walk.order.push(spec);
    Ok(id)
}

/// The file that a module's evaluation request for `source` loads, with the resolved specifier
/// that names it. The ES loader can choose a different package export than require for the same
/// spelling, so the request resolves through the module's own imports.
fn evaluation_target<'a>(
    graph: &'a DependencyGraph,
    assets: &'a ModuleAssets,
    file: &Path,
    name: Option<&str>,
    source: &str,
) -> Result<(&'a Path, &'a str), Gap> {
    name.and_then(|name| assets.imports.get(&(name.to_owned(), source.to_owned())))
        .and_then(|resolved| {
            evaluation_file(graph, resolved).map(|path| (path, resolved.as_str()))
        })
        .ok_or_else(|| Gap::UnresolvedEvaluation {
            from: file.to_owned(),
            specifier: source.to_owned(),
        })
}

/// The id of the next file in the walk's order.
fn next_file_id(walk: &Walk<'_>) -> Result<Id<ImageFile>, Gap> {
    let index = u32::try_from(walk.order.len()).map_err(|_| Gap::TooManyFiles)?;
    if index == u32::MAX {
        return Err(Gap::TooManyFiles);
    }
    Ok(Id::from_raw(index))
}

/// A path-only image cannot distinguish multiple URL instances of the same file.
fn evaluation_file<'a>(graph: &'a DependencyGraph, name: &str) -> Option<&'a Path> {
    let (url, path) = referrer_location(name).ok()?;
    if url.is_some_and(|url| url.query().is_some() || url.fragment().is_some()) {
        return None;
    }
    graph.module_requests.get_key_value(&path).map(|(file, _)| file.as_path())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aot::SourceManifest;
    use std::fs;

    #[test]
    fn evaluation_and_linking_share_the_loaders_source_order() {
        let dir = std::env::temp_dir().join(format!("quench-evaluation-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let entry = dir.join("entry.mjs");
        fs::write(&entry, "import './z.mjs'; import './a.mjs';").unwrap();
        fs::write(dir.join("z.mjs"), "import './shared.mjs';").unwrap();
        fs::write(dir.join("a.mjs"), "import './shared.mjs';").unwrap();
        fs::write(dir.join("shared.mjs"), "export const answer = 42;").unwrap();
        let mut manifest = SourceManifest::default();
        let mut graph = manifest.add_module_graph(&entry).unwrap();
        // A require of the same spelling may have a different target.
        graph.resolutions.insert((entry.clone(), "./z.mjs".into()), dir.join("a.mjs"));
        let plan = initialization_order(&entry, &graph, manifest.assets()).unwrap_or_else(|gap| panic!("{gap}"));
        assert_eq!(plan.len(), 4);
        for (file, name) in plan.iter().zip(["shared", "z", "a", "entry"]) {
            assert_eq!(file.path(), dir.join(format!("{name}.mjs")));
        }
        assert_eq!(plan[1].target("./shared.mjs").unwrap().index(), 0);
        assert_eq!(plan[2].target("./shared.mjs"), plan[1].target("./shared.mjs"));
        assert_eq!(plan[3].target("./z.mjs").unwrap().index(), 1);
        assert_eq!(plan[3].target("./a.mjs").unwrap().index(), 2);
        fs::write(&entry, "import './shared.mjs?instance';").unwrap();
        let mut manifest = SourceManifest::default();
        let graph = manifest.add_module_graph(&entry).unwrap();
        assert!(matches!(
            initialization_order(&entry, &graph, manifest.assets()),
            Err(Gap::UnresolvedEvaluation { .. })
        ));
        fs::remove_dir_all(dir).unwrap();
    }
}
