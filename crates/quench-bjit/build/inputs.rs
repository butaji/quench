//! Stencil source dependencies and the local object store.

use super::*;

/// The object of key `key` in this build's store.
pub(super) fn object(out: &Path, key: &str) -> PathBuf {
    out.join("objects").join(format!("{key}.o"))
}

/// The keys of every shard object this run used (`Shard::key`): the objects `prune_objects` keeps.
pub(super) static BUILT_KEYS: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

pub(super) fn built_keys() -> std::collections::BTreeSet<String> {
    BUILT_KEYS.lock().unwrap().clone()
}

/// Retain at most two objects per active shard. Older builds can use the shared cache.
pub(super) fn prune_objects(out: &Path, keep: &std::collections::BTreeSet<String>) {
    let Ok(entries) = fs::read_dir(out.join("objects")) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_none_or(|stem| !keep.contains(stem))
        {
            let _ = fs::remove_file(path);
        }
    }
}

/// Prints the rerun triggers: `watched` and `EXTRA_WATCHED`.
pub(super) fn watch(watched: &std::collections::BTreeSet<PathBuf>) {
    for source in watched {
        println!("cargo::rerun-if-changed={}", source.display());
    }
}

/// A family's cfg selects its source modules. Generated rows only invoke macros
/// in those modules, so discover dependencies with the fixed shard's empty
/// includes. Each real shard binds its own generated inputs in `shard_inputs`.
pub(super) struct Discovery {
    deps: PathBuf,
    args: Vec<String>,
    generated: [(&'static str, PathBuf); 2],
}

impl Discovery {
    pub(super) fn new(out: &Path, family: Family, base: &[String]) -> Self {
        let args = base
            .iter()
            .filter(|arg| !arg.starts_with("--emit"))
            .cloned()
            .chain(family.args())
            .chain([SOURCE.to_owned()])
            .collect();
        Self {
            deps: out.join(format!("rows_{}.d", family.name())),
            args,
            generated: generated_files(out, FIXED_ROWS_SHARD),
        }
    }

    fn snapshot(
        &self,
        files: &mut cache::Sources,
    ) -> Option<(std::collections::BTreeSet<PathBuf>, String)> {
        let rule = fs::read_to_string(&self.deps).ok()?;
        let sources = dep_info::sources(manifest_dir(), self.deps.parent()?, &rule)?;
        let inputs = files.dependencies(&rule, &sources, &self.generated)?;
        Some((sources, inputs.fingerprint(&rustc(), &self.args)))
    }

    /// Reuse only a validated graph. On discovery failure the caller watches
    /// the conservative source graph and never stamps that approximation.
    pub(super) fn sources(
        &self,
        files: &mut cache::Sources,
    ) -> Option<std::collections::BTreeSet<PathBuf>> {
        let stamp = self.deps.with_extension("stamp");
        if let Ok(previous) = fs::read_to_string(&stamp)
            && let Some((sources, key)) = self.snapshot(files)
            && previous == key
        {
            return Some(sources);
        }
        let status = Command::new(rustc())
            .args(&self.args)
            .args(["--emit=dep-info", "-o"])
            .arg(&self.deps)
            .envs(self.generated.iter().map(|(name, path)| (name, path)))
            .status()
            .ok()?;
        if !status.success() {
            return None;
        }
        let (sources, key) = self.snapshot(files)?;
        if files.stable(&sources) {
            let _ = fs::write(stamp, key);
        }
        Some(sources)
    }
}
