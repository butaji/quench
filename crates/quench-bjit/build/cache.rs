//! The key of a shard's object, the name it is kept under in `OUT_DIR/objects/` and in the shared cache: the
//! toolchain (rustc's path and its `-vV`), the target, every argument of the shard's optimized compile (cpu, cfgs, the
//! flags file's flags), and the closure of IR its rows reach (`ir_key`). An object is reused wherever its key is the
//! same, on any rerun, branch or box; the rows' checks still run on every read.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// A file passed to rustc through the environment. The key binds both its name and its bytes.
pub(super) struct EnvFile<'a>(pub(super) &'a str, pub(super) PathBuf);

/// Width of a `\x` escape: the backslash and the byte it escapes.
const ESCAPE_WIDTH: usize = 2;
/// Width of a comment's opening or closing delimiter (`//`, `/*`, `*/`).
const DELIMITER_WIDTH: usize = 2;
/// Width of a character literal's two quotes.
const CHAR_QUOTES_WIDTH: usize = 2;
/// Width of a raw string's opening `r` and quote, before its hashes.
const RAW_OPEN_WIDTH: usize = 2;
/// How far before a literal the byte that could end an identifier lies, past a `b` prefix.
const BYTE_PREFIX_LOOKBEHIND: usize = 2;
/// The first byte of a multi-byte UTF-8 sequence is at or above this value.
const UTF8_LEAD_LIMIT: u8 = 0x80;
/// Leading bytes from which a UTF-8 sequence is four bytes long.
const UTF8_FOUR_BYTE_LEAD: u8 = 0xf0;
/// Leading bytes from which a UTF-8 sequence is three bytes long.
const UTF8_THREE_BYTE_LEAD: u8 = 0xe0;
/// Byte widths of the UTF-8 sequences led by a byte at or above `UTF8_LEAD_LIMIT`.
const UTF8_TWO_BYTES: usize = 2;
const UTF8_THREE_BYTES: usize = 3;
const UTF8_FOUR_BYTES: usize = 4;

/// Hex digits in one FNV-128 digest.
const DIGEST_WIDTH: usize = 32;

/// FNV-1a over 128 bits: a stable hash (the standard library's is not promised across releases), wide enough that
/// two different inputs never share a key in practice.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fnv(u128);

impl Fnv {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

    fn new() -> Self {
        Self(Self::OFFSET)
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u128::from(*byte)).wrapping_mul(Self::PRIME);
        }
    }

    /// `bytes` with its length first, so the concatenation of two fields is not ambiguous.
    fn field(&mut self, bytes: &[u8]) {
        self.fragments(&[bytes]);
    }

    /// The entire sequence is one field, independent of how it was split.
    fn fragments(&mut self, parts: &[impl AsRef<[u8]>]) {
        let length: usize = parts.iter().map(|part| part.as_ref().len()).sum();
        self.bytes(&(length as u64).to_le_bytes());
        for part in parts {
            self.bytes(part.as_ref());
        }
    }
}

/// The key of a shard object built by `rustc` with `args` from rows whose IR closure is `closure`, as hex.
pub fn object_key(rustc: &Path, args: &[String], closure: &[&str]) -> String {
    let mut hash = Fnv::new();
    hash.field(rustc.as_os_str().as_encoded_bytes());
    hash.field(toolchain(rustc));
    hash.field(std::env::var("TARGET").unwrap_or_default().as_bytes());
    for arg in args {
        hash.field(arg.as_bytes());
    }
    hash.fragments(closure);
    format!("{:0DIGEST_WIDTH$x}", hash.0)
}

/// Shared within one build. Source discovery needs exact bytes, while object
/// reuse ignores comments and spacing. Both projections read the same file.
pub(super) struct Sources {
    start: std::time::SystemTime,
    files: BTreeMap<PathBuf, Source>,
}

struct Source {
    raw: Fnv,
    normalized: Vec<u8>,
    // Consecutive families share most of their sorted source prefix.
    transition: Option<(Fnv, Fnv)>,
}

impl Sources {
    pub(super) fn new() -> Self {
        Self {
            start: std::time::SystemTime::now(),
            files: BTreeMap::new(),
        }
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
        use std::collections::btree_map::Entry;
        Ok(match self.files.entry(path.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let bytes = fs::read(path)?;
                let mut raw = Fnv::new();
                raw.field(&bytes);
                entry.insert(Source {
                    raw,
                    normalized: normalize(path, bytes),
                    transition: None,
                })
            }
        })
    }

    pub(super) fn invalidate(&mut self, output: &Path) {
        self.files.remove(output);
    }

    pub(super) fn bind(&mut self, inputs: &mut Inputs, path: &Path) -> Option<()> {
        inputs.field(path, &self.read(path).ok()?.raw.0.to_le_bytes());
        Some(())
    }

    pub(super) fn add(&mut self, inputs: &mut Inputs, path: &Path) {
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
            inputs.0.field(&file.normalized);
            file.transition = Some((prefix, inputs.0));
        }
    }

    /// Bind the dependency rule itself, including the generated files rustc
    /// read. A missing or renamed input invalidates the previous rule.
    pub(super) fn dependencies(
        &mut self,
        rule: &str,
        files: &BTreeSet<PathBuf>,
        generated: &[EnvFile<'_>],
    ) -> Option<Inputs> {
        let mut inputs = Inputs::new();
        inputs.0.field(rule.as_bytes());
        for EnvFile(name, path) in generated {
            inputs.field(path, name.as_bytes());
        }
        for path in files.iter().chain(generated.iter().map(|file| &file.1)) {
            self.bind(&mut inputs, path)?;
        }
        Some(inputs)
    }
}

fn normalize(path: &Path, bytes: Vec<u8>) -> Vec<u8> {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("rs") => tokens(&bytes),
        _ => bytes,
    }
}

/// Copy the family digest before appending a shard's two generated sources.
/// This local fingerprint only decides whether to repeat IR discovery. Object
/// identity still comes from the reachable IR and the actual rustc invocation.
#[derive(Clone, Copy)]
pub(super) struct Inputs(Fnv);

impl Inputs {
    pub(super) fn new() -> Self {
        Self(Fnv::new())
    }

    pub(super) fn field(&mut self, file: &Path, bytes: &[u8]) {
        self.0.field(file.as_os_str().as_encoded_bytes());
        self.0.field(bytes);
    }

    pub(super) fn fingerprint(self, rustc: &Path, args: &[String]) -> String {
        let Self(Fnv(hash)) = self;
        object_key(rustc, args, &[&format!("{hash:0DIGEST_WIDTH$x}")])
    }
}

/// The last two input-to-object mappings cover an experiment and its rollback.
/// Each line stands alone so an interrupted write can only lose cache hits.
pub(super) struct History {
    current: Option<Stamp>,
    previous: Option<Stamp>,
}

struct Stamp {
    inputs: String,
    key: String,
}

impl Stamp {
    fn parse(line: &str) -> Option<Self> {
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

/// A Rust source's tokens as text: its comments and runs of whitespace each one space, its literals as written. A
/// shard's IR depends on its sources only through their tokens (the stencil flags drop panic locations, the one place
/// a line number reaches IR), so an edit that only moves lines or rewrites comments leaves every shard key, and so
/// the digest, as it was, and no shard's IR is emitted again.
pub fn tokens(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(source.len());
    let (mut start, mut at) = (0, 0);
    while at < source.len() {
        let skip = match source[at] {
            b'/' => comment(&source[at..]),
            b'"' | b'\'' | b'r' => {
                at += literal(source, at).unwrap_or(1);
                continue;
            }
            byte => byte.is_ascii_whitespace().then_some(1),
        };
        if let Some(width) = skip {
            append_run(&mut out, &source[start..at]);
            at += width;
            start = at;
        } else {
            at += 1;
        }
    }
    append_run(&mut out, &source[start..]);
    out
}

fn append_run(out: &mut Vec<u8>, run: &[u8]) {
    if !run.is_empty() {
        if !out.is_empty() {
            out.push(b' ');
        }
        out.extend_from_slice(run);
    }
}

/// The width of the comment `text` starts with: a line comment through its line, a block comment through its
/// matching close (block comments nest).
fn comment(text: &[u8]) -> Option<usize> {
    if text.starts_with(b"//") {
        return Some(text.iter().position(|&b| b == b'\n').unwrap_or(text.len()));
    }
    if !text.starts_with(b"/*") {
        return None;
    }
    let (mut depth, mut at) = (0usize, 0);
    while at < text.len() {
        if text[at..].starts_with(b"/*") {
            (depth, at) = (depth + 1, at + DELIMITER_WIDTH);
        } else if text[at..].starts_with(b"*/") {
            (depth, at) = (depth - 1, at + DELIMITER_WIDTH);
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += 1;
        }
    }
    Some(text.len())
}

/// The width of the string, raw string or character literal at `at` of `source`, if one starts there.
fn literal(source: &[u8], at: usize) -> Option<usize> {
    let text = &source[at..];
    let ident = |i: usize| source[i].is_ascii_alphanumeric() || source[i] == b'_';
    let prefix_free = at == 0
        || !ident(at - 1)
        || (source[at - 1] == b'b'
            && (at < BYTE_PREFIX_LOOKBEHIND || !ident(at - BYTE_PREFIX_LOOKBEHIND)));
    match text[0] {
        b'"' => Some(escaped(text, b'"')),
        b'\'' => character(text),
        b'r' if prefix_free => raw(text),
        _ => None,
    }
}

/// The width of the literal `text` starts with, closed by the first unescaped `close` past its opening byte.
fn escaped(text: &[u8], close: u8) -> usize {
    let mut at = 1;
    while at < text.len() {
        match text[at] {
            b'\\' => at += ESCAPE_WIDTH,
            byte if byte == close => return at + 1,
            _ => at += 1,
        }
    }
    text.len()
}

/// The width of the character literal `text` starts with (`'a'`, `'\n'`, `'é'`); `None` for a lifetime (`'a`).
fn character(text: &[u8]) -> Option<usize> {
    if text.get(1) == Some(&b'\\') {
        return Some(escaped(text, b'\''));
    }
    let width = utf8_width(*text.get(1)?);
    (text.get(1 + width) == Some(&b'\'')).then_some(CHAR_QUOTES_WIDTH + width)
}

/// The byte width of the UTF-8 sequence that starts with `lead`.
fn utf8_width(lead: u8) -> usize {
    match lead {
        byte if byte < UTF8_LEAD_LIMIT => 1,
        byte if byte >= UTF8_FOUR_BYTE_LEAD => UTF8_FOUR_BYTES,
        byte if byte >= UTF8_THREE_BYTE_LEAD => UTF8_THREE_BYTES,
        _ => UTF8_TWO_BYTES,
    }
}

/// The width of the raw string `text` starts with (`r"…"`, `r#"…"#`); `None` where `r` starts no raw string.
fn raw(text: &[u8]) -> Option<usize> {
    let hashes = text[1..].iter().take_while(|&&b| b == b'#').count();
    if text.get(1 + hashes) != Some(&b'"') {
        return None;
    }
    let close: Vec<u8> = std::iter::once(b'"')
        .chain(std::iter::repeat_n(b'#', hashes))
        .collect();
    let body = RAW_OPEN_WIDTH + hashes;
    let end = text[body..]
        .windows(close.len())
        .position(|window| window == close.as_slice())?;
    Some(body + end + close.len())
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
mod tests {
    use super::*;

    #[test]
    fn one_field_is_independent_of_fragment_boundaries() {
        let mut whole = Fnv::new();
        whole.field("row λ".as_bytes());
        let mut parts = Fnv::new();
        parts.fragments(&["row", "", " ", "λ"]);
        assert_eq!(whole.0, parts.0);
        let mut separate = Fnv::new();
        separate.field(b"row");
        separate.field(" λ".as_bytes());
        assert_ne!(whole.0, separate.0);
    }

    #[test]
    fn shared_prefixes_match_direct_composition_across_branches() {
        let path = std::env::temp_dir().join(format!("quench-prefix-{}", std::process::id()));
        let body = b"same file";
        fs::write(&path, body).unwrap();
        let mut files = Sources::new();
        for branch in ["a", "a", "b", "b", "a"] {
            let mut direct = Inputs::new();
            direct.field(Path::new(branch), b"prefix");
            let mut cached = direct;
            direct.field(&path, body);
            files.add(&mut cached, &path);
            assert_eq!(direct.0.0, cached.0.0);
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn shard_keys_require_a_complete_matching_stamp() {
        let input = "a".repeat(DIGEST_WIDTH);
        let key = "b".repeat(DIGEST_WIDTH);
        assert_eq!(
            History::read(&format!("{input} {key}")).lookup(&input),
            Some(key.as_str())
        );
        for stamp in [
            key.clone(),
            format!("{input} "),
            format!("{input} 12"),
            format!("{input} {}", "z".repeat(DIGEST_WIDTH)),
            format!("{key} {key}"),
        ] {
            assert_eq!(History::read(&stamp).lookup(&input), None);
        }
    }

    #[test]
    fn rollback_promotes_the_previous_object_and_bounds_retention() {
        let mut text = String::new();
        for (input, hit, retained) in [
            (1, false, None),
            (2, false, Some(1)),
            (2, true, Some(1)),
            (1, true, Some(2)),
            (3, false, Some(1)),
            (2, false, Some(3)),
        ] {
            let history = History::read(&text);
            let inputs = format!("{input:0DIGEST_WIDTH$x}");
            let key = format!("{:0DIGEST_WIDTH$x}", input + 10);
            assert_eq!(history.lookup(&inputs), hit.then_some(key.as_str()));
            let old = history.record(&inputs, &key, |next| text = next);
            assert_eq!(
                old,
                retained
                    .map(|n| format!("{:0DIGEST_WIDTH$x}", n + 10))
                    .as_deref()
            );
            assert!(text.lines().count() <= 2);
        }
    }

    #[test]
    fn discovery_binds_raw_source_and_generated_inputs() {
        let path = std::env::temp_dir().join(format!("quench-input-{}.rs", std::process::id()));
        let digest = |text, rule: &str, name: &str| {
            fs::write(&path, text).unwrap();
            let mut files = Sources::new();
            let mut shard = Inputs::new();
            files.add(&mut shard, &path);
            let deps = files
                .dependencies(rule, &BTreeSet::new(), &[EnvFile(name, path.clone())])
                .unwrap();
            (shard.0.0, deps.0.0)
        };
        let (shard, graph) = digest("a", "rule", "instances");
        let (same, changed) = digest("a // comment", "rule", "instances");
        assert_eq!(shard, same);
        assert_ne!(graph, changed);
        assert_ne!(graph, digest("a", "changed", "instances").1);
        assert_ne!(graph, digest("a", "rule", "calls").1);
        fs::remove_file(&path).unwrap();
        assert!(
            Sources::new()
                .dependencies("rule", &BTreeSet::from([path]), &[])
                .is_none()
        );
    }

    #[test]
    fn generated_inputs_and_flags_distinguish_siblings() {
        let compiler = Path::new("rustc");
        let mut family = Inputs::new();
        let mut files = Sources::new();
        files.add(&mut family, Path::new(file!()));
        let mut left = family;
        files.add(&mut left, Path::new(file!()));
        let key = left.fingerprint(compiler, &[]);
        assert_ne!(key, family.fingerprint(compiler, &[]));
        assert_ne!(
            key,
            left.fingerprint(compiler, &["--cfg=fixed_rows".into()])
        );
        assert_eq!(key, left.fingerprint(compiler, &[]));
    }
}
