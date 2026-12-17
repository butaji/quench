//! The inner crates the stencil rows link as real rlibs (`quench-layout`, `quench-edge`, then `quench-facts`). Each is
//! compiled on input changes by the shards' rustc with the shards' flags, and the rows name it by `--extern`. Its sources are rerun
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
    prefix: cache::Invocation,
    args: Vec<String>,
    files: Vec<(&'static str, cache::ContentHash)>,
}

impl Inputs {
    pub(super) fn args(&self) -> &[String] {
        &self.args
    }

    /// Only the links we generated may move. Their names and exact bytes
    /// specialize the plan while rustc receives the current physical paths.
    pub(super) fn specialize(
        &self,
        source: &Source,
        suffix: &[String],
    ) -> (String, cache::Invocation) {
        let mut body = source.inputs;
        for (name, digest) in &self.files {
            body.field(Path::new(name), digest);
        }
        let invocation = self.prefix.with_args(suffix).with_unit_limit(source.layout.limit());
        (invocation.fingerprint(body), invocation)
    }

    pub(super) fn standalone(flags: Vec<String>) -> Self {
        Self {
            prefix: cache::Invocation::new(&rustc(), &flags),
            args: flags,
            files: Vec::new(),
        }
    }
}

pub(super) struct Linked {
    standalone: Inputs,
    machine: Inputs,
}

impl Linked {
    fn new(
        mut flags: Vec<String>,
        out: &Path,
        crates: Vec<(&'static str, PathBuf)>,
        files: &mut cache::Sources,
    ) -> Self {
        let dir = out.join(DIR);
        let standalone = Inputs::standalone(flags.clone());
        flags.push("--cfg=stencil_js".to_string());
        let mut machine = Inputs::standalone(flags);
        for (name, path) in crates {
            machine.files.push((name, files.content_hash(&path)));
            machine.args.extend(["--extern".to_string(), format!("{name}={}", path.display())]);
        }
        machine.files.push((operations::FILE, files.content_hash(&out.join(operations::FILE))));
        machine.args.extend(["-L".to_string(), format!("dependency={}", dir.display())]);
        Self { standalone, machine }
    }

    /// Wasm and RegExp share no JS machine state. Without externs or a search path, an accidental
    /// dependency on a machine crate fails compilation instead of bypassing the cache key.
    pub(super) fn for_family(&self, family: Family) -> &Inputs {
        match Discovery::of(family) {
            Discovery::Wasm | Discovery::Regexp => &self.standalone,
            Discovery::Machine => &self.machine,
        }
    }
}

#[cfg(test)]
fn check_links(linked: &Linked, flags: &[String], argument: &str) {
    for family in [Family::Regexp, Family::Wasm] {
        let inputs = linked.for_family(family);
        assert_eq!(inputs.args(), flags);
        assert!(inputs.files.is_empty());
    }
    for family in [Family::Fixed, Family::Call, Family::number(super::library::ADD)] {
        let inputs = linked.for_family(family);
        assert!(inputs.args().iter().any(|arg| arg == "--cfg=stencil_js"));
        assert!(inputs.args().iter().any(|arg| arg == argument));
    }
}

#[test]
fn relocated_links_reuse_only_the_same_named_inputs() {
    let root = env::temp_dir().join(format!("quench-links-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = |dir: &str, name, library: &str, operations: &str| {
        let out = root.join(dir);
        fs::create_dir_all(out.join(DIR)).unwrap();
        let path = out.join(DIR).join(format!("lib{name}.rlib"));
        fs::write(&path, library).unwrap();
        fs::write(out.join(operations::FILE), operations).unwrap();
        let flags = vec!["--cfg=stencil_build".to_string()];
        let mut files = cache::Sources::new();
        let linked = Linked::new(flags.clone(), &out, vec![(name, path.clone())], &mut files);
        check_links(&linked, &flags, &format!("{name}={}", path.display()));
        let source = Source { inputs: cache::Inputs::new(), layout: UnitLayout::Original };
        linked.for_family(Family::Fixed).specialize(&source, &Family::Fixed.args())
    };
    let (key, first) = project("a", "layout", "rlib", "ops");
    let (moved, second) = project("b", "layout", "rlib", "ops");
    assert_eq!(key, moved);
    let row = "define void @row() {\n  ret void\n}";
    assert_eq!(first.object(row), second.object(row));
    assert_ne!(first.object(row), second.object(&row.replace("row", "other")));
    assert_ne!(key, project("b", "edge", "rlib", "ops").0);
    assert_ne!(key, project("b", "layout", "edit", "ops").0);
    assert_ne!(key, project("b", "layout", "rlib", "edit").0);
    fs::remove_dir_all(root).unwrap();
}

/// Compiles each of `CRATES` as an rlib with `flags` (the shards' flags, without their crate type, name or emit)
/// and registers the sources each one read as rerun triggers.
pub(super) fn build(out: &Path, flags: Vec<String>, files: &mut cache::Sources) -> Linked {
    let dir = out.join(DIR);
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create {}: {e}", dir.display()));
    let mut rlibs: Vec<(&'static str, PathBuf)> = Vec::new();
    for (name, crate_dir) in CRATES {
        let rlib = compile(files, &dir, &flags, &rlibs, (name, Path::new(crate_dir)));
        rlibs.push((name, rlib));
    }
    Linked::new(flags, out, rlibs, files)
}

/// Compiles one crate of `CRATES` to `dir/lib<name>.rlib` with the crates before it already in `linked`, and prints its
/// sources as rerun triggers.
fn compile(
    files: &mut cache::Sources,
    dir: &Path,
    flags: &[String],
    linked: &[(&'static str, PathBuf)],
    (name, crate_dir): (&str, &Path),
) -> PathBuf {
    let rlib = dir.join(format!("lib{name}.rlib"));
    let deps = rlib.with_extension("d");
    let mut command = library_command(name, crate_dir, flags, dir, linked);
    command
        .arg(format!("--emit=link,dep-info={}", deps.display()))
        .arg("-o")
        .arg(&rlib)
        .arg(crate_dir.join("src/lib.rs"));
    let sources = Product::Library { linked, output: &rlib }
        .resolve(&deps, files, command)
        .unwrap_or_else(|| panic!("failed to build {name} or read {}", deps.display()));
    watch(&sources);
    println!("cargo::rerun-if-changed={}", crate_dir.join("Cargo.toml").display());
    rlib
}

fn library_command(
    name: &str,
    crate_dir: &Path,
    flags: &[String],
    dir: &Path,
    linked: &[(&'static str, PathBuf)],
) -> Command {
    let manifest_text = fs::read_to_string(crate_dir.join("Cargo.toml"))
        .unwrap_or_else(|e| panic!("read {}: {e}", crate_dir.display()));
    let mut command = Command::new(rustc());
    command
        .args(rlib_flags(flags))
        .args(["--edition", edition(&manifest_text), "--crate-type", "rlib"])
        .args(["--crate-name", name])
        .args(TEST_GATES)
        .args(linked.iter().flat_map(|(dep, path)| {
            ["--extern".to_string(), format!("{dep}={}", path.display())]
        }))
        .args(["-L", &format!("dependency={}", dir.display())]);
    command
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
