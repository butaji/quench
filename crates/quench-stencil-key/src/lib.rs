//! The key of a shard's object: its rows' unoptimized LLVM IR (`--emit=llvm-ir -C opt-level=0 -C
//! no-prepopulate-passes`, where every source function a row runs is still its own `define` and every use a
//! `@name`), walked from the rows to every definition they reach, each with the attribute groups and metadata it
//! names written out in place of their module-wide numbers. Only diagnostic source offsets are discarded.
//! A row has no call (`checks`), so its object depends on these definitions and the shard's arguments.

use rustc_hash::FxHashMap;
use siphasher::sip128::{Hasher128, SipHasher13};
use std::hash::Hasher;

mod paired;
mod rows;
mod source;
pub use rows::RowSource;
pub use source::tokens;

#[path = "../../quench-runtime/src/fnv.rs"]
pub mod fnv;

/// Digest exact binary inputs without retaining an entire library or executable.
pub fn file_digest(path: &std::path::Path) -> std::io::Result<[u8; 16]> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hash = SipHasher13::new();
    let mut buffer = [0; 32 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(hash.finish128().as_bytes());
        }
        hash.write(&buffer[..n]);
    }
}

/// A change to the token projection retires saved family folds.
pub const TOKEN_RULE: u128 =
    fnv::fnv128_bytes(fnv::FNV128_OFFSET_BASIS, include_bytes!("source.rs"));

/// Row functions are the global functions that are not Rust-mangled helpers.
pub fn is_row_name(name: &str) -> bool {
    !name.starts_with("_R")
}

/// The unoptimized build script scans every mangled name at each use.
/// Digits also form the numbers in attribute and metadata references.
#[derive(Clone, Copy)]
enum Byte {
    Digit,
    Name,
    Other,
}

static CLASS: [Byte; 256] = {
    let mut table = [Byte::Other; 256];
    let mut i = 0;
    while i < table.len() {
        table[i] = match i as u8 {
            b'0'..=b'9' => Byte::Digit,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'.' | b'$' | b'-' => Byte::Name,
            _ => Byte::Other,
        };
        i += 1;
    }
    table
};

/// The name at the start of `text` (after its `@`): quoted or a run of name bytes.
fn read_name(text: &str) -> &str {
    let b = text.as_bytes();
    if b.first() == Some(&b'"') {
        let close = b[1..]
            .iter()
            .position(|&x| x == b'"')
            .map_or(b.len(), |p| 1 + p);
        return &text[1..close];
    }
    let mut end = 0;
    while end < b.len() && !matches!(CLASS[b[end] as usize], Byte::Other) {
        end += 1;
    }
    &text[..end]
}

/// Every `@name` a definition's text uses.
fn uses(body: &str) -> impl Iterator<Item = &str> {
    body.match_indices('@')
        .map(move |(at, _)| read_name(&body[at + 1..]))
        .filter(|name| !name.is_empty())
}

/// Merge two ordered scans. Single-character searches use the standard
/// library's byte search even in an unoptimized Cargo build script.
fn markers(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut groups = text.match_indices('#').peekable();
    let mut nodes = text.match_indices('!').peekable();
    std::iter::from_fn(move || {
        let next = match (groups.peek(), nodes.peek()) {
            (Some((a, _)), Some((b, _))) if a < b => groups.next(),
            (_, Some(_)) => nodes.next(),
            _ => groups.next(),
        };
        next.map(|(at, _)| at)
    })
}

/// An LLVM IR module's parts by name: each function's text from `define` to its closing brace, each global's line,
/// and the attribute groups (`attributes #N = ...`) and metadata nodes (`!N = ...`) by number.
#[derive(Clone)]
struct Module<'a> {
    items: FxHashMap<&'a str, &'a str>,
    nodes: FxHashMap<&'a str, Body<'a>>,
    duplicate_item: bool,
    duplicate_node: bool,
}

/// Literal nodes can be spliced at every use. Nested nodes must expand
/// against the active metadata path because cycles depend on that path.
#[derive(Clone, Copy)]
enum Body<'a> {
    Literal(&'a str),
    Nested(&'a str),
}

impl<'a> Body<'a> {
    fn read(text: &'a str) -> Self {
        if text.contains('#') || text.contains('!') {
            Self::Nested(text)
        } else {
            Self::Literal(text)
        }
    }
}

/// A definition ends at a standalone closing brace. Skip instructions in
/// bulk, including aggregate types and inline assembly containing braces.
fn definition(text: &str) -> &str {
    for (at, _) in text.match_indices('}') {
        let end = at + 1;
        if text[..at].ends_with('\n') && matches!(text[end..].lines().next(), None | Some("")) {
            return &text[..end];
        }
    }
    text.strip_suffix('\n').unwrap_or(text)
}

/// Keep the sigil in the key so #0 and !0 occupy distinct slots in one table.
fn numbered_node(line: &str) -> Option<(&str, Body<'_>)> {
    let text = if line.starts_with('!') {
        line
    } else {
        line.strip_prefix("attributes ")
            .filter(|s| s.starts_with('#'))?
    };
    let (key, body) = text.split_once(" = ")?;
    key[1..]
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| (key, Body::read(body)))
}

/// LLVM's trailing `!srcloc` attachment holds inline assembly diagnostic offsets.
/// Normalize this use alone. The same node may carry semantic data elsewhere.
fn diagnostic_location(text: &str, start: usize, end: usize) -> bool {
    text.as_bytes()[start] == b'!'
        && text[..start].ends_with(", !srcloc ")
        && text.as_bytes().get(end) == Some(&b'\n')
}

impl<'a> Module<'a> {
    fn read(mut ll: &'a str) -> Self {
        let mut items = FxHashMap::default();
        let mut nodes = FxHashMap::default();
        let mut duplicate_item = false;
        let mut duplicate_node = false;
        while let Some(line) = ll.lines().next() {
            let item = if line.starts_with("define ") {
                let body = definition(ll);
                if let Some((_, name)) = line.split_once('@') {
                    duplicate_item |= items.insert(read_name(name), body).is_some();
                }
                body
            } else {
                line
            };
            ll = ll[item.len()..].trim_start_matches(['\r', '\n']);
            if let Some(rest) = line.strip_prefix('@') {
                duplicate_item |= items.insert(read_name(rest), line).is_some();
            } else if let Some((key, body)) = numbered_node(line) {
                duplicate_node |= nodes.insert(key, body).is_some();
            }
        }
        Self {
            items,
            nodes,
            duplicate_item,
            duplicate_node,
        }
    }

    /// `text` with every `#N` attribute group and `!N` metadata node it names written out (a node inside itself as
    /// `!^`), so the text does not depend on how the rest of the module numbered them.
    fn expand(&self, text: &'a str, open: &mut Vec<&'a str>, into: &mut impl FnMut(&'a str)) {
        let mut start = 0;
        for at in markers(text) {
            let Some((end, key, body)) = self.reference(text, at) else {
                continue;
            };
            if start < at {
                into(&text[start..at]);
            }
            if diagnostic_location(text, at, end) {
                into("!<location>");
            } else {
                self.write_body(key, body, open, into);
            }
            start = end;
        }
        if start < text.len() {
            into(&text[start..]);
        }
    }

    /// Resolve a marker to its end offset, number and definition. Leave
    /// unresolved references and punctuation inside the original text.
    fn reference(&self, text: &'a str, at: usize) -> Option<(usize, &'a str, Body<'a>)> {
        let b = text.as_bytes();
        if at > 0 && !matches!(CLASS[b[at - 1] as usize], Byte::Other) {
            return None;
        }
        let mut end = at + 1;
        while end < b.len() && matches!(CLASS[b[end] as usize], Byte::Digit) {
            end += 1;
        }
        if end == at + 1 {
            return None;
        }
        let key = &text[at..end];
        Some((end, key, *self.nodes.get(key)?))
    }

    /// Only nested metadata can refer back to a node on the expansion path.
    fn write_body(
        &self,
        key: &'a str,
        body: Body<'a>,
        open: &mut Vec<&'a str>,
        into: &mut impl FnMut(&'a str),
    ) {
        let metadata = key.starts_with('!');
        if metadata && open.contains(&key) {
            into("!^");
            return;
        }
        into(if metadata { "!{" } else { "#{" });
        match body {
            Body::Literal(text) => into(text),
            Body::Nested(text) if metadata => {
                open.push(key);
                self.expand(text, open, into);
                open.pop();
            }
            Body::Nested(text) => self.expand(text, open, into),
        }
        into("}");
    }
}

/// A digest of only the definitions reachable from rows, in name order.
/// Stream their canonical bytes without keeping an expanded fragment list.
pub fn closure(ll: &str) -> [u8; 16] {
    let mut hash = SipHasher13::new();
    project(ll, |fragment| hash.write(fragment.as_bytes()));
    hash.finish128().as_bytes()
}

pub use paired::{closure_in_pair_domain, paired_closures};

fn project<'a>(ll: &'a str, emit: impl FnMut(&str)) {
    let module = Module::read(ll);
    let _ = paired::project_module(module, is_row_name, |_| false, None, emit);
}

#[cfg(test)]
mod tests;
