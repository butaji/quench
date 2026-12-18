//! Stencil source dependencies and the local object store.

use super::*;

/// Cargo watches the union. Each family hashes just its dependencies.
pub(super) fn family_inputs<'part, 'instance>(
    out: &Path,
    parts: &'part [Part<'instance>],
    linked: &deps::Linked,
    files: &mut cache::Sources,
) -> Vec<(&'part Part<'instance>, cache::Inputs)> {
    let mut discovered = Discovery::ALL.map(|_| None);
    let selection = selection::Selection::new(files);
    let mut inputs: Vec<(&'part Part<'instance>, cache::Inputs)> = Vec::with_capacity(parts.len());
    for part in parts {
        let family = part.needs.family;
        let input = inputs
            .iter()
            .find_map(|(prior, input)| (prior.needs.family == family).then_some(*input))
            .unwrap_or_else(|| {
                let group = Discovery::of(family);
                let (prefix, tail) = group.slot(&mut discovered).get_or_insert_with(|| {
                    let all = group.sources(out, linked.for_family(family), files)
                        .unwrap_or_else(|| sources::watched(manifest_dir()));
                    let (common, tail) = selection.split(all);
                    (files.prefix(common), tail)
                });
                files.family(prefix, tail.project(family))
            });
        inputs.push((part, input));
    }
    let watched = discovered.into_iter().flatten()
        .flat_map(|(prefix, tail)| prefix.into_paths().into_iter().chain(tail.into_paths()))
        .collect();
    watch(&watched);
    inputs
}


/// The object of key `key` in this build's store.
pub(super) fn object(out: &Path, key: &str) -> PathBuf {
    out.join("objects").join(format!("{key}.o"))
}

/// Current objects and one rollback per shard across all CPU variants.
pub(super) type Retained = std::collections::BTreeSet<String>;

/// Retain at most two objects per active shard. Older builds can use the shared cache.
pub(super) fn prune_objects(out: &Path, keep: &Retained) {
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Discovery {
    Machine,
    Wasm,
    Regexp,
}

impl Discovery {
    pub(super) const ALL: [Self; 3] = [Self::Machine, Self::Wasm, Self::Regexp];

    pub(super) fn slot<T>(self, slots: &mut [Option<T>; Self::ALL.len()]) -> &mut Option<T> {
        let [machine, wasm, regexp] = slots;
        match self {
            Self::Machine => machine,
            Self::Wasm => wasm,
            Self::Regexp => regexp,
        }
    }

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

#[cfg(test)]
mod discovery_slots_tests {
    use super::Discovery;

    #[test]
    fn slots_cover_every_subset_deduplicate_and_keep_discovery_order() {
        for subset in 0..(1 << Discovery::ALL.len()) {
            let mut slots = Discovery::ALL.map(|_| None);
            let mut constructions = [0; Discovery::ALL.len()];

            for (at, &discovery) in Discovery::ALL.iter().enumerate().rev() {
                if subset & (1 << at) != 0 {
                    for _ in 0..2 {
                        let value = discovery.slot(&mut slots).get_or_insert_with(|| {
                            constructions[at] += 1;
                            discovery
                        });
                        assert_eq!(*value, discovery);
                    }
                }
            }

            assert_eq!(
                constructions,
                std::array::from_fn(|at| usize::from(subset & (1 << at) != 0))
            );
            let actual: Vec<_> = slots.into_iter().flatten().collect();
            let expected: Vec<_> = Discovery::ALL
                .into_iter()
                .enumerate()
                .filter_map(|(at, discovery)| (subset & (1 << at) != 0).then_some(discovery))
                .collect();
            assert_eq!(actual, expected);
        }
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
