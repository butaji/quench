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

/// JS module switches are additive. Wasm and RegExp each replace parts of
/// the JS machine, so each needs its own dependency closure and link inputs.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Discovery {
    Machine,
    Wasm,
    Regexp,
}

impl Discovery {
    pub(super) fn of(family: Family) -> Self {
        match family {
            Family::Wasm => Self::Wasm,
            Family::Regexp => Self::Regexp,
            Family::Fixed | Family::Call | Family::Js(_) => Self::Machine,
        }
    }

    fn rule(self) -> (String, Vec<String>) {
        let family = match self {
            Self::Machine => return ("machine".into(), Family::machine_args()),
            Self::Wasm => Family::Wasm,
            Self::Regexp => Family::Regexp,
        };
        (family.name(), family.args())
    }

    /// Empty generated includes are sufficient for discovery. Each real
    /// shard binds its own generated inputs in project_shards.
    pub(super) fn sources(
        self,
        out: &Path,
        base: &deps::Inputs,
        files: &mut cache::Sources,
    ) -> Option<std::collections::BTreeSet<PathBuf>> {
        let (name, flags) = self.rule();
        let deps = out.join(format!("rows_{name}.d"));
        let generated = generated_files(out, FIXED_ROWS_SHARD);
        let mut command = Command::new(rustc());
        command.args(base.args().iter().filter(|arg| !arg.starts_with("--emit")))
            .args(flags)
            .args([SOURCE, "--emit=dep-info", "-o"])
            .arg(&deps)
            .envs(bindings(&generated));
        Product::Discovery(&generated).resolve(&deps, files, command)
    }
}

/// Every rustc rule binds its precise source closure and command. A library also
/// binds its externs and emitted bytes, so deleting or replacing it forces repair.
pub(super) enum Product<'a> {
    Discovery(&'a GeneratedFiles),
    Library { linked: &'a [(&'static str, PathBuf)], output: &'a Path },
}

impl Product<'_> {
    fn snapshot(
        &self,
        deps: &Path,
        files: &mut cache::Sources,
        args: &[String],
    ) -> Option<(std::collections::BTreeSet<PathBuf>, String)> {
        let rule = fs::read_to_string(deps).ok()?;
        let sources = dep_info::sources(manifest_dir(), deps.parent()?, &rule)?;
        let inputs = match self {
            Self::Discovery(generated) => files.dependencies(&rule, &sources, Some(*generated))?,
            Self::Library { linked, output } => {
                let mut inputs = files.dependencies(&rule, &sources, None)?;
                for (_, path) in *linked {
                    files.bind(&mut inputs, path)?;
                }
                // rustc also records env! and option_env! reads in dep-info.
                for name in rule.lines().filter_map(|line| line.strip_prefix("# env-dep:")) {
                    let name = name.split('=').next()?;
                    println!("cargo::rerun-if-env-changed={name}");
                    if let Some(value) = env::var_os(name) {
                        inputs.field(Path::new(name), value.as_encoded_bytes());
                    }
                }
                files.bind(&mut inputs, output)?;
                inputs
            }
        };
        Some((sources, cache::Invocation::new(&rustc(), args).fingerprint(inputs)))
    }

    pub(super) fn resolve(
        self,
        deps: &Path,
        files: &mut cache::Sources,
        mut command: Command,
    ) -> Option<std::collections::BTreeSet<PathBuf>> {
        let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
        let stamp = deps.with_extension("stamp");
        if let Ok(previous) = fs::read_to_string(&stamp)
            && let Some((sources, key)) = self.snapshot(deps, files, &args)
            && previous == key
        {
            return Some(sources);
        }
        if !command.status().ok()?.success() {
            return None;
        }
        if let Self::Library { output, .. } = &self {
            files.invalidate(output);
        }
        let (sources, key) = self.snapshot(deps, files, &args)?;
        if files.stable(&sources) {
            let _ = fs::write(stamp, key);
        }
        Some(sources)
    }
}

#[test]
fn library_reuse_binds_the_output_externs_and_command() {
    let dir = env::temp_dir().join(format!("quench-library-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let deps = dir.join("lib.d");
    let output = dir.join("lib.rlib");
    let linked = [("inner", dir.join("inner.rlib"))];
    fs::write(&deps, "lib: build.rs\n").unwrap();
    fs::write(&linked[0].1, "inner").unwrap();
    let product = Product::Library { linked: &linked, output: &output };
    let key = |arg: &str| product.snapshot(&deps, &mut cache::Sources::new(), &[arg.into()])
        .map(|(_, key)| key);
    fs::write(&output, "original").unwrap();
    let original = key("a").unwrap();
    assert_ne!(key("b").unwrap(), original);
    fs::write(&output, "corrupt").unwrap();
    assert_ne!(key("a").unwrap(), original);
    fs::write(&output, "original").unwrap();
    assert_eq!(key("a").unwrap(), original);
    fs::write(&linked[0].1, "changed").unwrap();
    assert_ne!(key("a").unwrap(), original);
    fs::remove_file(&output).unwrap();
    assert_eq!(key("a"), None);
    fs::remove_dir_all(dir).unwrap();
}
