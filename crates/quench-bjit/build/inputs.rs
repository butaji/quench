//! The inputs of the shard keys: the digest of every input a build's shards share, the watched sources, the built keys
//! the store prunes by, and the rerun triggers.

use super::*;

/// Whether every input of every shard is what the last finished build used (`inputs_key`): then each shard's key
/// file is its key and no shard's IR needs emitting.
pub(super) fn inputs_unchanged() -> bool {
    INPUTS_UNCHANGED.load(Ordering::Relaxed)
}

pub(super) static INPUTS_UNCHANGED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Digest of every input the shard keys are made of at once: the watched sources, the generated instance and
/// call-rows files of every shard, the flags, and the toolchain. Equal digests mean equal shard keys.
pub(super) fn inputs_key(
    out: &Path,
    watched: &std::collections::BTreeSet<PathBuf>,
    shards: usize,
    variants: &[(&str, Option<&str>)],
) -> String {
    let mut files: Vec<PathBuf> = watched.iter().cloned().collect();
    files.extend(EXTRA_WATCHED.iter().map(|extra| manifest_dir().join(extra)));
    files.extend(
        (0..shards).flat_map(|shard| [instance_file(out, shard), call_rows_file(out, shard)]),
    );
    let args: Vec<String> = variants
        .iter()
        .flat_map(|(_, cpu)| {
            let mut args = base_args();
            if let Some(cpu) = cpu {
                args.extend(["-C".to_string(), format!("target-cpu={cpu}")]);
            }
            args
        })
        .collect();
    cache::inputs_key(&rustc(), &args, &files)
}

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

/// Deletes every object of the store that no shard of this build is, so it holds one build's objects. Another
/// branch's objects come back from the shared cache.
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

/// The source files `family`'s shards are made of, as rustc reads them (`--emit=dep-info` under the family's cfgs
/// and the instances of its shard `shard`, about a second: parse and expansion only), less the generated files under
/// `out` (in each shard's key by content): the files whose contents are in the family's keys. The fixed family's
/// set (every module) is the build script's rerun triggers. `None` where rustc cannot read the source, which falls
/// back to the `#[path]` graph.
pub(super) fn stencil_sources(
    out: &Path,
    family: Family,
    shard: usize,
) -> Option<std::collections::BTreeSet<PathBuf>> {
    let deps = out.join(format!("rows_{}.d", family.name()));
    let mut command = Command::new(rustc());
    command
        .args(
            base_args()
                .into_iter()
                .filter(|arg| !arg.starts_with("--emit")),
        )
        .args(family.args());
    command
        .args(["--emit=dep-info", "-o"])
        .arg(&deps)
        .arg(SOURCE);
    let status = command
        .env(INSTANCES_VAR, instance_file(out, shard))
        .env(CALL_ROWS_VAR, call_rows_file(out, shard))
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    read_dep_info(out, &deps)
}

/// The inputs of a shard's `dep-info` file that lie beyond `out`: the first rule names the output
/// and then every input, separated by spaces (a space in a path is `\ `).
fn read_dep_info(out: &Path, deps: &Path) -> Option<std::collections::BTreeSet<PathBuf>> {
    let text = fs::read_to_string(deps).ok()?;
    let (_, inputs) = text.lines().next()?.split_once(": ")?;
    let manifest = manifest_dir();
    let files = inputs
        .replace("\\ ", "\0")
        .split_whitespace()
        .map(|path| manifest.join(path.replace('\0', " ")))
        .filter(|path| !path.starts_with(out))
        .collect();
    Some(files)
}
