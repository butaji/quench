//! The key of a shard's object, the name it is kept under in `OUT_DIR/objects/` and in the shared cache: the
//! toolchain (rustc's path and its `-vV`), the target, every argument of the shard's optimized compile (cpu, cfgs, the
//! flags file's flags), and the closure of IR its rows reach (`ir_key`). An object is reused wherever its key is the
//! same, on any rerun, branch or box; the rows' checks still run on every read.

use crate::fnv::Fnv128;

#[path = "leaf.rs"]
mod leaf;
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
    format!("{:0DIGEST_WIDTH$x}", hash.0)
}

/// One read supplies the exact library input, the discovery dependency
/// and the normalized shard input.
pub(super) struct Sources {
    proofs: leaf::Proofs,
    root: PathBuf,
    start: std::time::SystemTime,
    files: BTreeMap<PathBuf, Source>,
}

struct Source {
    raw: [u8; size_of::<u128>()],
    dependency: [u8; size_of::<u128>()],
    normalized: Vec<u8>,
    // Consecutive families share most of their sorted source prefix.
    transition: Option<(Fnv128, Fnv128)>,
}

impl Sources {
    pub(super) fn new() -> Self {
        Self {
            proofs: leaf::Proofs::default(),
            root: super::manifest_dir().join("stencils"),
            start: std::time::SystemTime::now(),
            files: BTreeMap::new(),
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
        use std::collections::btree_map::Entry;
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
                    normalized: normalize(path, bytes),
                    transition: None,
                })
            }
        })
    }

    pub(super) fn source(&mut self, path: &Path) -> Option<&str> {
        std::str::from_utf8(&self.read(path).ok()?.normalized).ok()
    }

    pub(super) fn invalidate(&mut self, output: &Path) {
        self.files.remove(output);
    }

    pub(super) fn bind(&mut self, inputs: &mut Inputs, path: &Path) -> Option<()> {
        inputs.field(path, &self.read(path).ok()?.raw);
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
        let Self(Fnv128(hash)) = self;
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
    let mut run = source;
    let mut rest = source;
    while let [byte, tail @ ..] = rest {
        let here = rest;
        rest = tail;
        match byte {
            // Keep canonical spaces in the run unless a comment could follow.
            b' ' if here.len() < run.len()
                && matches!(tail, [next, ..] if *next > b' ' && *next != b'/') =>
            {
                continue;
            }
            b'/' => {
                let Some(width) = comment(here) else { continue };
                rest = &here[width..];
            }
            b'r' if !matches!(tail, [b'"' | b'#', ..]) => continue,
            b'"' | b'\'' | b'r' => {
                let at = source.len() - here.len();
                rest = &here[literal(source, at).unwrap_or(1)..];
                continue;
            }
            b' ' | b'\t' | b'\n' | b'\r' | 0x0c => {}
            _ => continue,
        }
        append_run(&mut out, &run[..run.len() - here.len()]);
        while let [b' ', more @ ..] = rest {
            rest = more;
        }
        run = rest;
    }
    append_run(&mut out, run);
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
#[path = "cache_tests.rs"]
mod tests;
