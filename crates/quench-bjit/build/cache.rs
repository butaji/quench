//! The key of a shard's object, the name it is kept under in `OUT_DIR/objects/` and in the shared cache: the
//! toolchain (rustc's path and its `-vV`), the target, every argument of the shard's optimized compile (cpu, cfgs, the
//! flags file's flags), and the closure of IR its rows reach (`ir_key`). An object is reused wherever its key is the
//! same, on any rerun, branch or box; the rows' checks still run on every read.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// FNV-1a over 128 bits: a stable hash (the standard library's is not promised across releases), wide enough that
/// two different inputs never share a key in practice.
#[derive(Clone, Copy)]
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
        self.bytes(&(bytes.len() as u64).to_le_bytes());
        self.bytes(bytes);
    }
}

/// The key of a shard object built by `rustc` with `args` from rows whose IR closure is `closure`, as hex.
pub fn object_key(rustc: &Path, args: &[String], closure: &str) -> String {
    let mut hash = Fnv::new();
    hash.field(rustc.as_os_str().as_encoded_bytes());
    hash.field(&toolchain(rustc));
    hash.field(std::env::var("TARGET").unwrap_or_default().as_bytes());
    for arg in args {
        hash.field(arg.as_bytes());
    }
    hash.field(closure.as_bytes());
    format!("{:032x}", hash.0)
}

/// The digest of the inputs every shard key is made of at once: the toolchain, the target, the arguments of each
/// variant's shard command, and the contents of every file in `files` (`inputs_key` in `build.rs`).
pub fn inputs_key(rustc: &Path, args: &[String], files: &[PathBuf]) -> String {
    let mut hash = Fnv::new();
    hash.field(rustc.as_os_str().as_encoded_bytes());
    hash.field(&toolchain(rustc));
    hash.field(std::env::var("TARGET").unwrap_or_default().as_bytes());
    for arg in args {
        hash.field(arg.as_bytes());
    }
    for file in files {
        hash.field(file.as_os_str().as_encoded_bytes());
        let bytes = fs::read(file).unwrap_or_default();
        match file.extension().and_then(|extension| extension.to_str()) {
            Some("rs") => hash.field(&tokens(&bytes)),
            _ => hash.field(&bytes),
        }
    }
    format!("{:032x}", hash.0)
}

/// A Rust source's tokens as text: its comments and runs of whitespace each one space, its literals as written. A
/// shard's IR depends on its sources only through their tokens (the stencil flags drop panic locations, the one place
/// a line number reaches IR), so an edit that only moves lines or rewrites comments leaves every shard key, and so
/// the digest, as it was, and no shard's IR is emitted again.
pub fn tokens(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(source.len());
    let mut at = 0;
    while at < source.len() {
        let rest = &source[at..];
        let skipped = comment(rest).or_else(|| rest[0].is_ascii_whitespace().then_some(1));
        if let Some(width) = skipped {
            if out.last().is_some_and(|last| *last != b' ') {
                out.push(b' ');
            }
            at += width;
            continue;
        }
        let width = literal(source, at).unwrap_or(1);
        out.extend_from_slice(&source[at..at + width]);
        at += width;
    }
    while out.last() == Some(&b' ') {
        out.pop();
    }
    out
}

/// Bytes in a comment delimiter (`//`, `/*`, `*/`).
const DELIMITER: usize = 2;
/// Bytes in a quote, which opens and closes a string or character literal.
const QUOTE: usize = 1;
/// Bytes in an escape: a backslash and the byte it escapes.
const ESCAPE: usize = 2;
/// Bytes a byte-string prefix looks back over: its `b` and the byte before that.
const BYTE_PREFIX_LOOKBACK: usize = 2;
/// Bytes of a raw string before its hashes: the `r` and the opening quote.
const RAW_PREFIX: usize = 2;
/// The first byte that is not ASCII: a lead byte below it is a one-byte character.
const ASCII_LIMIT: u8 = 0x80;
/// The lead byte from which a UTF-8 character is four bytes long.
const FOUR_BYTE_LEAD: u8 = 0xf0;
/// The lead byte from which a UTF-8 character is three bytes long.
const THREE_BYTE_LEAD: u8 = 0xe0;
/// Bytes in a two-byte UTF-8 character.
const TWO_BYTES: usize = 2;
/// Bytes in a three-byte UTF-8 character.
const THREE_BYTES: usize = 3;
/// Bytes in a four-byte UTF-8 character.
const FOUR_BYTES: usize = 4;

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
            (depth, at) = (depth + 1, at + DELIMITER);
        } else if text[at..].starts_with(b"*/") {
            (depth, at) = (depth - 1, at + DELIMITER);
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
            && (at < BYTE_PREFIX_LOOKBACK || !ident(at - BYTE_PREFIX_LOOKBACK)));
    match text[0] {
        b'"' => Some(escaped(text, b'"')),
        b'\'' => character(text),
        b'r' if prefix_free => raw(text),
        _ => None,
    }
}

/// The width of the literal `text` starts with, closed by the first unescaped `close` past its opening byte.
fn escaped(text: &[u8], close: u8) -> usize {
    let mut at = QUOTE;
    while at < text.len() {
        match text[at] {
            b'\\' => at += ESCAPE,
            byte if byte == close => return at + QUOTE,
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
    let width = match text.get(1)? {
        byte if *byte < ASCII_LIMIT => 1,
        byte if *byte >= FOUR_BYTE_LEAD => FOUR_BYTES,
        byte if *byte >= THREE_BYTE_LEAD => THREE_BYTES,
        _ => TWO_BYTES,
    };
    (text.get(QUOTE + width) == Some(&b'\'')).then_some(QUOTE + width + QUOTE)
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
    let body = RAW_PREFIX + hashes;
    let end = text[body..]
        .windows(close.len())
        .position(|window| window == close.as_slice())?;
    Some(body + end + close.len())
}

/// `rustc -vV`, read once.
fn toolchain(rustc: &Path) -> Vec<u8> {
    static VERSION: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            Command::new(rustc)
                .arg("-vV")
                .output()
                .map(|output| output.stdout)
                .unwrap_or_default()
        })
        .clone()
}
