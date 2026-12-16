//! The key of a shard's object, the name it is kept under in `OUT_DIR/objects/` and in the shared cache: the
//! toolchain (rustc's path and its `-vV`), the target, every argument of the shard's optimized compile (cpu, cfgs, the
//! flags file's flags), and the closure of IR its rows reach (`quench_stencil_key`). An object is reused wherever its key is the
//! same, on any rerun, branch or box; the rows' checks still run on every read.

use crate::fnv::Fnv128;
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

/// The key of a shard object built by `rustc` with `args` from rows whose IR closure is `closure`, as hex.
pub fn object_key(rustc: &Path, args: &[String], closure: &[&str]) -> String {
    let mut hash = Fnv128::new();
    hash.field(rustc.as_os_str().as_encoded_bytes());
    hash.field(toolchain(rustc));
    hash.field(std::env::var("TARGET").unwrap_or_default().as_bytes());
    for arg in args {
        hash.field(arg.as_bytes());
    }
    hash.fragments(closure);
    digest(hash)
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
    raw: Inputs,
    normalized: Option<Inputs>,
}

impl Prefix {
    pub(super) fn into_paths(self) -> BTreeSet<PathBuf> {
        self.paths
    }
}

struct Source {
    raw: [u8; size_of::<u128>()],
    dependency: [u8; size_of::<u128>()],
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

    pub(super) fn source(&mut self, path: &Path) -> Option<&str> {
        std::str::from_utf8(self.read(path).ok()?.body.get()).ok()
    }

    pub(super) fn invalidate(&mut self, output: &Path) {
        self.files.remove(output);
    }

    pub(super) fn bind(&mut self, inputs: &mut Inputs, path: &Path) -> Option<()> {
        inputs.field(path, &self.read(path).ok()?.raw);
        Some(())
    }

    pub(super) fn prefix(&mut self, paths: BTreeSet<PathBuf>) -> Prefix {
        let raw = self.extend_key(Inputs(Fnv128(quench_stencil_key::TOKEN_RULE)), paths.iter());
        Prefix {
            paths,
            raw,
            normalized: None,
        }
    }

    fn extend_key<'a>(
        &mut self,
        mut key: Inputs,
        paths: impl Iterator<Item = &'a PathBuf>,
    ) -> Inputs {
        for path in paths {
            self.bind(&mut key, path)
                .unwrap_or_else(|| panic!("read family input {}", path.display()));
        }
        key
    }

    /// Specialize the ordered source fold once per family. The proof binds
    /// raw bytes, paths and the normalization rule. On a miss the normalized
    /// fingerprint still ignores comments and matches existing shard stamps.
    pub(super) fn family<'a>(
        &mut self,
        prefix: &mut Prefix,
        paths: impl Iterator<Item = &'a PathBuf> + Clone,
    ) -> Inputs {
        let Inputs(Fnv128(key)) = self.extend_key(prefix.raw, paths.clone());
        let value = self.proofs.lookup(key).unwrap_or_else(|| {
            let mut inputs = *prefix.normalized.get_or_insert_with(|| {
                let mut common = Inputs::new();
                for path in &prefix.paths {
                    self.add(&mut common, path);
                }
                common
            });
            for path in paths {
                self.add(&mut inputs, path);
            }
            let Inputs(Fnv128(value)) = inputs;
            value
        });
        self.proofs.record(key, value);
        Inputs(Fnv128(value))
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

    pub(super) fn fingerprint(self, rustc: &Path, args: &[String]) -> String {
        object_key(rustc, args, &[&digest(self.0)])
    }
}

/// The last two input-to-object mappings cover an experiment and its rollback.
/// Each line stands alone so an interrupted write can only lose cache hits.
pub(super) struct History {
    current: Option<Stamp>,
    previous: Option<Stamp>,
}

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

impl History {
    pub(super) fn read(text: &str) -> Self {
        let mut lines = text.lines().filter_map(Stamp::parse);
        Self {
            current: lines.next(),
            previous: lines.next(),
        }
    }

    pub(super) fn lookup(&self, inputs: &str) -> Option<&str> {
        self.current
            .iter()
            .chain(&self.previous)
            .find(|stamp| stamp.inputs == inputs)
            .map(|stamp| stamp.key.as_str())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.current.is_none() && self.previous.is_none()
    }

    /// A shared hit behaves like a rollback. Recording it still writes the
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
fn toolchain(rustc: &Path) -> &'static [u8] {
    static VERSION: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            Command::new(rustc)
                .arg("-vV")
                .output()
                .map(|output| output.stdout)
                .unwrap_or_default()
        })
        .as_slice()
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
