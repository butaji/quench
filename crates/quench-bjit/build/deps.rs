//! The inner crates the stencil rows link as real rlibs (`quench-layout`, `quench-edge`, then `quench-facts`). Each is
//! compiled once per build by the shards' rustc with the shards' flags, and the rows name it by `--extern`. Its sources are rerun
//! triggers, and only the families that link these crates include their bytes in the input digest.

use super::*;

/// The linked crates in dependency order: each crate name and its directory relative to this crate.
const CRATES: [(&str, &str); 3] = [
    ("quench_layout", "../quench-layout"),
    ("quench_edge", "../quench-edge"),
    ("quench_facts", "../quench-facts"),
];

/// The directory the rlibs are written to, under `OUT_DIR`.
const DIR: &str = "stencil_deps";

/// Discovery, cache keys and compilation all read the same link inputs.
pub(super) struct Inputs {
    pub(super) args: Vec<String>,
    pub(super) rlibs: Vec<PathBuf>,
}

pub(super) struct Linked {
    standalone: Inputs,
    machine: Inputs,
}

impl Linked {
    fn new(flags: Vec<String>, dir: &Path, crates: Vec<(&'static str, PathBuf)>) -> Self {
        let mut args = flags.clone();
        let rlibs = crates.into_iter().map(|(name, path)| {
            args.extend(["--extern".to_string(), format!("{name}={}", path.display())]);
            path
        }).collect();
        args.extend(["-L".to_string(), format!("dependency={}", dir.display())]);
        Self {
            standalone: Inputs { args: flags, rlibs: Vec::new() },
            machine: Inputs { args, rlibs },
        }
    }

    /// The matcher uses only the row ABI. Without externs or a search path, an accidental
    /// dependency on a machine crate fails compilation instead of bypassing the cache key.
    pub(super) fn for_family(&self, family: Family) -> &Inputs {
        match family {
            Family::Regexp => &self.standalone,
            _ => &self.machine,
        }
    }
}

#[test]
fn only_machine_rows_link_and_track_the_machine_crates() {
    let flags = vec!["--cfg".to_string(), "stencil_build".to_string()];
    let path = PathBuf::from("deps/libquench_layout.rlib");
    let linked = Linked::new(flags.clone(), Path::new("deps"), vec![("quench_layout", path.clone())]);
    let regexp = linked.for_family(Family::Regexp);
    assert_eq!(regexp.args, flags);
    assert!(regexp.rlibs.is_empty());
    for family in [Family::Fixed, Family::Call, Family::Wasm, Family::number(super::library::ADD)] {
        let inputs = linked.for_family(family);
        assert_eq!(inputs.rlibs, std::slice::from_ref(&path));
        assert!(inputs.args.contains(&format!("quench_layout={}", path.display())));
    }
}

/// Compiles each of `CRATES` as an rlib with `flags` (the shards' flags, without their crate type, name or emit)
/// and registers the sources each one read as rerun triggers.
pub(super) fn build(out: &Path, flags: Vec<String>) -> Linked {
    let dir = out.join(DIR);
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create {}: {e}", dir.display()));
    let mut rlibs: Vec<(&'static str, PathBuf)> = Vec::new();
    for (name, crate_dir) in CRATES {
        let rlib = compile(out, &dir, &flags, &rlibs, (name, Path::new(crate_dir)));
        rlibs.push((name, rlib));
    }
    Linked::new(flags, &dir, rlibs)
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
