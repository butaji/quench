//! The key of a shard's object, the name it is kept under in `OUT_DIR/objects/` and in the shared cache: the
//! toolchain (rustc's path and its `-vV`), the target, the logical arguments of the shard's optimized compile (cpu, cfgs, the
//! flags file's flags), and the closure of IR its rows reach (`quench_stencil_key`). An object is reused wherever its key is the
//! same, on any rerun, branch or box; the rows' checks still run on every read.

use crate::fnv::Fnv128;
use quench_stack::lazy::{Derive, SharedLazy};
use quench_stencil_key::tokens;

#[path = "leaf.rs"]
mod leaf;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// A file passed to rustc through the environment. The key binds both its name and its bytes.
pub(super) struct EnvFile<'a>(pub(super) &'a str, pub(super) PathBuf);

/// Hex digits in one FNV-128 digest.
const DIGEST_WIDTH: usize = 32;

pub(super) fn digest(hash: Fnv128) -> String {
    format!("{:0DIGEST_WIDTH$x}", hash.0)
}

/// The compiler and semantic flags shared by both stages. Generated link
/// paths belong only to the command that materializes the projection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Invocation(Fnv128);

impl Invocation {
    pub(super) fn new(rustc: &Path, args: &[String]) -> Self {
        let mut hash = Fnv128::new();
        hash.field(rustc.as_os_str().as_encoded_bytes());
        hash.field(toolchain(rustc));
        hash.field(std::env::var("TARGET").unwrap_or_default().as_bytes());
        Self(hash).with_args(args)
    }

    pub(super) fn with_args(mut self, args: &[String]) -> Self {
        for arg in args {
            self.0.field(arg.as_bytes());
        }
        self
    }

    /// Unoptimized IR can be identical across different LLVM partitions.
    /// Keep the partition in both the exact fingerprint and the object key.
    pub(super) fn with_unit_limit(mut self, limit: Option<usize>) -> Self {
        if let Some(rows) = limit {
            self.0.field(b"rows-per-unit");
            self.0.field(&rows.to_le_bytes());
        }
        self
    }

    pub(super) fn fingerprint(self, inputs: Inputs) -> String {
        self.bind(digest(inputs.0).as_bytes())
    }

    pub(super) fn object(self, ir: &str) -> String {
        self.bind(&quench_stencil_key::closure(ir))
    }

    pub(super) fn normalized_object(self, ir: &str) -> Option<String> {
        Some(self.pair_domain(quench_stencil_key::closure_in_pair_domain(ir)?))
    }

    pub(super) fn paired_objects(
        self,
        other: Self,
        ir: &str,
        left: &[&str],
        right: &[&str],
    ) -> Option<(String, String)> {
        let (left, right) = quench_stencil_key::paired_closures(ir, left, right)?;
        Some((self.pair_domain(left), other.pair_domain(right)))
    }

    fn pair_domain(self, closure: [u8; 16]) -> String {
        let mut hash = self.0;
        hash.field(b"private-guid-closure-v1");
        hash.field(&closure);
        digest(hash)
    }

    fn bind(mut self, bytes: &[u8]) -> String {
        self.0.field(bytes);
        digest(self.0)
    }
}

/// One read supplies the exact library input, the discovery dependency
/// and the normalized shard input.
pub(super) struct Sources {
    proofs: leaf::Proofs,
    root: PathBuf,
    start: std::time::SystemTime,
    files: rustc_hash::FxHashMap<PathBuf, Source>,
}

/// Partial application of both ordered folds to the unconditional inputs.
pub(super) struct Prefix {
    paths: BTreeSet<PathBuf>,
    fold: Fold,
}

/// An exact source sequence and its token projection advance together.
#[derive(Clone, Copy)]
struct Fold {
    raw: Inputs,
    normalized: Inputs,
}

impl Prefix {
    pub(super) fn into_paths(self) -> BTreeSet<PathBuf> {
        self.paths
    }
}

pub(super) type ContentHash = [u8; size_of::<u128>()];

struct Source {
    raw: ContentHash,
    dependency: ContentHash,
    body: Body,
    // Consecutive families share most of their sorted source prefix.
    transition: Option<(Fnv128, Fnv128)>,
}

impl Sources {
    pub(super) fn new() -> Self {
        Self {
            proofs: leaf::Proofs::default(),
            root: super::manifest_dir().join("stencils"),
            start: std::time::SystemTime::now(),
            files: rustc_hash::FxHashMap::default(),
        }
    }

    pub(super) fn load(out: &Path) -> Self {
        Self {
            proofs: leaf::Proofs::load(out),
            ..Self::new()
        }
    }

    pub(super) fn save(&self, out: &Path) {
        self.proofs.save(out);
    }

    /// Never persist a dependency graph for a moving source tree.
    pub(super) fn stable(&self, sources: &BTreeSet<PathBuf>) -> bool {
        sources.iter().all(|path| {
            path.metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|time| time < self.start)
        })
    }

    fn read(&mut self, path: &Path) -> std::io::Result<&mut Source> {
        use std::collections::hash_map::Entry;
        Ok(match self.files.entry(path.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let bytes = fs::read(path)?;
                let mut raw = Fnv128::new();
                raw.field(&bytes);
                entry.insert(Source {
                    raw: raw.0.to_le_bytes(),
                    dependency: self
                        .proofs
                        .dependency(&self.root, path, &bytes, raw.0)
                        .to_le_bytes(),
                    body: Body::new(path, bytes),
                    transition: None,
                })
            }
        })
    }

    pub(super) fn content_hash(&mut self, path: &Path) -> ContentHash {
        self.read(path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
            .raw
    }

    pub(super) fn source(&mut self, path: &Path) -> Option<&str> {
        std::str::from_utf8(self.read(path).ok()?.body.get()).ok()
    }

    /// Reuse an expansion only while its rule, exact input and generated bytes agree.
    /// Reading the output here also supplies the source later bound by each shard.
    pub(super) fn generate(
        &mut self,
        output: &Path,
        mut key: Fnv128,
        source: &str,
        expand: fn(&str) -> String,
    ) -> std::io::Result<()> {
        key.field(toolchain(&super::rustc()));
        key.field(source.as_bytes());
        let expected = self.proofs.lookup(key.0);
        if let Some(hash) = expected
            && self.read(output).is_ok_and(|file| file.raw == hash.to_le_bytes())
        {
            self.proofs.record(key.0, hash);
            return Ok(());
        }
        let generated = expand(source);
        super::build_write::write_if_changed(output, &generated)?;
        self.invalidate(output);
        // Certify the expansion itself, never bytes read back after a concurrent edit.
        let mut hash = Fnv128::new();
        hash.field(generated.as_bytes());
        self.proofs.record(key.0, hash.0);
        Ok(())
    }

    pub(super) fn invalidate(&mut self, output: &Path) {
        self.files.remove(output);
    }

    pub(super) fn bind(&mut self, inputs: &mut Inputs, path: &Path) -> Option<()> {
        inputs.field(path, &self.read(path).ok()?.raw);
        Some(())
    }

    pub(super) fn prefix(&mut self, paths: BTreeSet<PathBuf>) -> Prefix {
        let seed = Fold {
            raw: Inputs(Fnv128(quench_stencil_key::TOKEN_RULE)),
            normalized: Inputs::new(),
        };
        let fold = self.project(seed, paths.iter());
        Prefix { paths, fold }
    }

    pub(super) fn family<'a>(
        &mut self,
        prefix: &Prefix,
        paths: impl Iterator<Item = &'a PathBuf> + Clone,
    ) -> Inputs {
        self.project(prefix.fold, paths).normalized
    }

    /// A prefix is itself a complete projection. Persist the same proof at
    /// both boundaries so a changed tail only normalizes its own inputs.
    fn project<'a>(
        &mut self,
        mut fold: Fold,
        paths: impl Iterator<Item = &'a PathBuf> + Clone,
    ) -> Fold {
        for path in paths.clone() {
            self.bind(&mut fold.raw, path)
                .unwrap_or_else(|| panic!("read family input {}", path.display()));
        }
        let Inputs(Fnv128(key)) = fold.raw;
        if let Some(value) = self.proofs.lookup(key) {
            fold.normalized = Inputs(Fnv128(value));
        } else {
            for path in paths {
                self.add(&mut fold.normalized, path);
            }
        }
        let Inputs(Fnv128(value)) = fold.normalized;
        self.proofs.record(key, value);
        fold
    }

    fn add(&mut self, inputs: &mut Inputs, path: &Path) {
        let file = self
            .read(path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        inputs.0.field(path.as_os_str().as_encoded_bytes());
        let prefix = inputs.0;
        if let Some((from, to)) = file.transition
            && from == prefix
        {
            inputs.0 = to;
        } else {
            inputs.0.field(file.body.get());
            file.transition = Some((prefix, inputs.0));
        }
    }

    /// Bind the dependency rule itself, including the generated files rustc
    /// read. A missing or renamed input invalidates the previous rule.
    pub(super) fn dependencies(
        &mut self,
        rule: &str,
        files: &BTreeSet<PathBuf>,
        generated: Option<&[EnvFile<'_>]>,
    ) -> Option<Inputs> {
        let mut inputs = Inputs::new();
        inputs.0.field(rule.as_bytes());
        for EnvFile(name, path) in generated.unwrap_or_default() {
            inputs.field(path, name.as_bytes());
        }
        for path in files {
            let source = self.read(path).ok()?;
            inputs.field(
                path,
                if generated.is_some() {
                    &source.dependency
                } else {
                    &source.raw
                },
            );
        }
        for EnvFile(_, path) in generated.unwrap_or_default() {
            self.bind(&mut inputs, path)?;
        }
        Some(inputs)
    }
}

enum Body {
    Rust(Vec<u8>),
    Ready(Vec<u8>),
}

impl Body {
    fn new(path: &Path, bytes: Vec<u8>) -> Self {
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("rs") => Self::Rust(bytes),
            _ => Self::Ready(bytes),
        }
    }

    fn get(&mut self) -> &[u8] {
        if let Self::Rust(bytes) = self {
            *self = Self::Ready(tokens(bytes));
        }
        let Self::Ready(bytes) = self else {
            unreachable!()
        };
        bytes
    }
}

/// Copy the family digest before appending a shard's two generated sources.
/// This local fingerprint only decides whether to repeat IR discovery. Object
/// identity still comes from the reachable IR and the actual rustc invocation.
#[derive(Clone, Copy)]
pub(super) struct Inputs(Fnv128);

impl Inputs {
    pub(super) fn new() -> Self {
        Self(Fnv128::new())
    }

    pub(super) fn field(&mut self, file: &Path, bytes: &[u8]) {
        self.0.field(file.as_os_str().as_encoded_bytes());
        self.0.field(bytes);
    }
}

/// The last two input-to-object mappings cover an experiment and its rollback.
/// Each line stands alone so an interrupted write can only lose cache hits.
pub(super) struct History {
    current: Option<Stamp>,
    previous: Option<Stamp>,
}

#[derive(Clone)]
pub(super) struct Stamp {
    inputs: String,
    key: String,
}

impl Stamp {
    pub(super) fn parse(line: &str) -> Option<Self> {
        let (inputs, key) = line.split_once(' ')?;
        let digest = |s: &str| s.len() == DIGEST_WIDTH && s.bytes().all(|b| b.is_ascii_hexdigit());
        (digest(inputs) && digest(key)).then(|| Self {
            inputs: inputs.into(),
            key: key.into(),
        })
    }
}

/// Shard numbers locate files, but only the complete input digest identifies a job.
/// Build this index before moving any stamp so swaps cannot overwrite a later hit.
pub(super) struct Stamps<'a>(rustc_hash::FxHashMap<&'a str, &'a Stamp>);

impl<'a> Stamps<'a> {
    pub(super) fn index(stamps: impl Iterator<Item = &'a Stamp>) -> Self {
        Self(stamps.map(|stamp| (stamp.inputs.as_str(), stamp)).collect())
    }

    /// A published plan must bind each fingerprint exactly once.
    pub(super) fn plan(stamps: &'a [Stamp]) -> Option<Self> {
        let index = Self::index(stamps.iter());
        (index.0.len() == stamps.len()).then_some(index)
    }

    pub(super) fn matching(&self, inputs: &str) -> Option<Stamp> {
        self.0.get(inputs).copied().cloned()
    }
}

impl History {
    pub(super) fn read(text: &str) -> Self {
        let mut lines = text.lines().filter_map(Stamp::parse);
        Self {
            current: lines.next(),
            previous: lines.next(),
        }
    }

    pub(super) fn stamps(&self) -> impl Iterator<Item = &Stamp> {
        self.current.iter().chain(&self.previous)
    }

    pub(super) fn lookup(&self, inputs: &str) -> Option<&str> {
        self.stamps()
            .find(|stamp| stamp.inputs == inputs)
            .map(|stamp| stamp.key.as_str())
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.current.is_none() && self.previous.is_none()
    }

    /// A relocated or shared hit behaves like a rollback. Recording it still writes the
    /// local stamp and keeps the displaced object alive for the next edit.
    pub(super) fn seed(&mut self, inputs: &str, stamp: Stamp) -> bool {
        if stamp.inputs != inputs {
            return false;
        }
        if let Some(key) = self.lookup(inputs) {
            return key == stamp.key;
        }
        self.previous = Some(stamp);
        true
    }

    /// Keep the displaced object live even on a warm build. A hit on the
    /// previous version promotes it, so the next edit evicts the older one.
    pub(super) fn record(
        &self,
        inputs: &str,
        key: &str,
        write: impl FnOnce(String),
    ) -> Option<&str> {
        if self
            .current
            .as_ref()
            .is_some_and(|stamp| stamp.inputs == inputs)
        {
            return self.previous.as_ref().map(|stamp| stamp.key.as_str());
        }
        let mut text = format!("{inputs} {key}");
        if let Some(old) = &self.current {
            text.push_str(&format!("\n{} {}", old.inputs, old.key));
        }
        write(text);
        self.current.as_ref().map(|stamp| stamp.key.as_str())
    }
}

/// `rustc -vV`, read once.
fn rustc_version(rustc: &Path) -> Vec<u8> {
    Command::new(rustc)
        .arg("-vV")
        .output()
        .map(|output| output.stdout)
        .unwrap_or_default()
}

fn toolchain(rustc: &Path) -> &'static [u8] {
    static VERSION: SharedLazy<Derive<Path, Vec<u8>>> = SharedLazy::derived(rustc_version);
    VERSION.get(rustc).as_slice()
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
