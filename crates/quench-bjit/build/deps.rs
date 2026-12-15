//! The inner crates the stencil rows link as real rlibs (`quench-layout`, `quench-edge`, then `quench-facts`). Each is
//! compiled once per build by the shards' rustc with the shards' flags, and the rows name it by `--extern`. Its sources are rerun
//! triggers, and its bytes are part of every shard's input digest (`shard_inputs`), so an edit to either crate
//! recompiles the shards and nothing else does.

use super::*;

/// The linked crates in dependency order: each crate name and its directory relative to this crate.
const CRATES: [(&str, &str); 3] = [
    ("quench_layout", "../quench-layout"),
    ("quench_edge", "../quench-edge"),
    ("quench_facts", "../quench-facts"),
];

/// The directory the rlibs are written to, under `OUT_DIR`.
const DIR: &str = "stencil_deps";

/// The rlibs of `CRATES`, in that order, and the directory that holds them.
pub(super) struct Linked {
    dir: PathBuf,
    rlibs: Vec<(&'static str, PathBuf)>,
}

impl Linked {
    /// The rlibs' bytes are shard inputs: each is added to a family's digest with the family's sources.
    pub(super) fn rlibs(&self) -> impl Iterator<Item = &Path> {
        self.rlibs.iter().map(|(_, rlib)| rlib.as_path())
    }

    /// `flags` with the `--extern` of each rlib and of the `quench_macros` procedural macro, and the directory they are
    /// found in.
    pub(super) fn append_to(&self, mut flags: Vec<String>) -> Vec<String> {
        for (name, rlib) in &self.rlibs {
            flags.extend(["--extern".to_string(), format!("{name}={}", rlib.display())]);
        }
        flags.extend(["--extern".to_string(), proc_macro_extern(&self.dir)]);
        flags.extend([
            "-L".to_string(),
            format!("dependency={}", self.dir.display()),
        ]);
        flags
    }
}

/// Compiles each of `CRATES` as an rlib with `flags` (the shards' flags, without their crate type, name or emit)
/// and registers the sources each one read as rerun triggers.
pub(super) fn build(out: &Path, flags: &[String]) -> Linked {
    let dir = out.join(DIR);
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create {}: {e}", dir.display()));
    let mut rlibs: Vec<(&'static str, PathBuf)> = Vec::new();
    for (name, crate_dir) in CRATES {
        let rlib = compile(out, &dir, flags, &rlibs, (name, Path::new(crate_dir)));
        rlibs.push((name, rlib));
    }
    Linked { dir, rlibs }
}

/// Compiles one crate of `CRATES` to `dir/lib<name>.rlib` with the crates before it already in `linked`, and prints its
/// sources as rerun triggers.
fn compile(
    out: &Path,
    dir: &Path,
    flags: &[String],
    linked: &[(&'static str, PathBuf)],
    (name, crate_dir): (&str, &Path),
) -> PathBuf {
    let rlib = dir.join(format!("lib{name}.rlib"));
    let deps = rlib.with_extension("d");
    let root = crate_dir.join("src/lib.rs");
    let manifest_text = fs::read_to_string(crate_dir.join("Cargo.toml"))
        .unwrap_or_else(|e| panic!("read {}: {e}", crate_dir.display()));
    let status = Command::new(rustc())
        .args(rlib_flags(flags))
        .args(["--edition", edition(&manifest_text), "--crate-type", "rlib"])
        .args(["--crate-name", name])
        .args(["--check-cfg", "cfg(test)", "--check-cfg", "cfg(feature, values(\"test-support\"))"])
        .args(linked.iter().flat_map(|(dep, path)| {
            ["--extern".to_string(), format!("{dep}={}", path.display())]
        }))
        .args(["-L", &format!("dependency={}", dir.display())])
        .arg(format!("--emit=link,dep-info={}", deps.display()))
        .arg("-o")
        .arg(&rlib)
        .arg(&root)
        .status()
        .unwrap_or_else(|e| panic!("run rustc for {name}: {e}"));
    assert!(status.success(), "rustc failed on {name}: {status}");
    let text = fs::read_to_string(&deps).unwrap_or_else(|e| panic!("read {}: {e}", deps.display()));
    let sources = dep_info::sources(manifest_dir(), out, &text)
        .unwrap_or_else(|| panic!("no sources in {}", deps.display()));
    watch(&sources);
    println!("cargo::rerun-if-changed={}", crate_dir.join("Cargo.toml").display());
    rlib
}

/// `quench_macros=<path>` for the procedural macro the build script's build dependency `quench-macros` compiled.
/// Cargo builds it into its profile's `deps` directory: `dir` is `<profile>/build/<package>-<hash>/out/stencil_deps`,
/// so the profile is its fifth ancestor. The newest shared library of that name is the one this build depends on.
fn proc_macro_extern(dir: &Path) -> String {
    let profile = dir.ancestors().nth(4).expect("a cargo profile directory above OUT_DIR");
    let deps = profile.join("deps");
    let prefix = "libquench_macros-";
    let library = fs::read_dir(&deps)
        .unwrap_or_else(|e| panic!("read {}: {e}", deps.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
                name.starts_with(prefix) && name.ends_with(".so")
            })
        })
        .max_by_key(|path| fs::metadata(path).and_then(|m| m.modified()).ok())
        .unwrap_or_else(|| panic!("no {prefix}*.so in {}", deps.display()));
    format!("quench_macros={}", library.display())
}

/// The edition a crate's `Cargo.toml` names.
fn edition(manifest: &str) -> &str {
    manifest
        .lines()
        .find_map(|line| line.strip_prefix("edition = \"")?.strip_suffix('"'))
        .expect("a crate names its edition")
}

/// The shard flags an rlib takes: all of them but the edition (which the crate's own `Cargo.toml` names), the crate
/// type, the crate name and the emit, which the rlib sets itself.
fn rlib_flags(flags: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut skip_value = false;
    for flag in flags {
        if std::mem::take(&mut skip_value) {
            continue;
        }
        if flag == "--edition" {
            skip_value = true;
        } else if !["--crate-type", "--crate-name", "--emit"]
            .iter()
            .any(|own| flag.starts_with(own))
        {
            kept.push(flag.clone());
        }
    }
    kept
}
