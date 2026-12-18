//! The key of a shard's object: its rows' unoptimized LLVM IR (`--emit=llvm-ir -C opt-level=0 -C
//! no-prepopulate-passes`, where every source function a row runs is still its own `define` and every use a
//! `@name`), walked from the rows to every definition they reach, each with the attribute groups and metadata it
//! names written out in place of their module-wide numbers. Only diagnostic source offsets are discarded.
//! A row has no call (`checks`), so its object depends on these definitions and the shard's arguments.

use rustc_hash::FxHashMap;
use siphasher::sip128::{Hasher128, SipHasher13};
use std::hash::Hasher;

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
struct Module<'a> {
    items: FxHashMap<&'a str, &'a str>,
    nodes: FxHashMap<&'a str, Body<'a>>,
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
        while let Some(line) = ll.lines().next() {
            let item = if line.starts_with("define ") {
                let body = definition(ll);
                if let Some((_, name)) = line.split_once('@') {
                    items.insert(read_name(name), body);
                }
                body
            } else {
                line
            };
            ll = ll[item.len()..].trim_start_matches(['\r', '\n']);
            if let Some(rest) = line.strip_prefix('@') {
                items.insert(read_name(rest), line);
            } else if let Some((key, body)) = numbered_node(line) {
                nodes.insert(key, body);
            }
        }
        Self { items, nodes }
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

fn project<'a>(ll: &'a str, mut emit: impl FnMut(&'a str)) {
    let mut module = Module::read(ll);
    // The map contains only unreached definitions. Taking an entry claims
    // it once even when several paths reach it or the graph contains cycles.
    let mut reached: Vec<_> = module
        .items
        .extract_if(|name, body| is_row_name(name) && body.starts_with("define "))
        .collect();
    let mut next = 0;
    while let Some(&(_, body)) = reached.get(next) {
        for used in uses(body) {
            if let Some(item) = module.items.remove_entry(used) {
                reached.push(item);
            }
        }
        next += 1;
    }
    reached.sort_unstable_by_key(|&(name, _)| name);
    let mut open = Vec::new();
    for (name, body) in reached {
        emit(name);
        emit("\n");
        module.expand(body, &mut open, &mut emit);
        emit("\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expanded(ll: &str) -> String {
        let mut text = String::new();
        project(ll, |fragment| text.push_str(fragment));
        assert_eq!(
            closure(ll),
            SipHasher13::new().hash(text.as_bytes()).as_bytes()
        );
        text
    }

    #[test]
    fn only_a_standalone_brace_ends_a_definition() {
        for newline in ["\n", "\r\n"] {
            let body = "define { i8 } @row() {\n  ; }\n}extra\n  ret { i8 } { i8 1 }\n}"
                .replace('\n', newline);
            let ll = format!("{body}{newline}@unused = constant i8 0");
            assert_eq!(definition(&body), body);
            assert_eq!(expanded(&ll), format!("row\n{body}\n"));
        }
    }

    #[test]
    fn attribute_and_metadata_numbers_have_distinct_meanings() {
        let ll = "define void @row() #12 {\n  ret void, !x !12\n}\n\
                  attributes #12 = { nounwind }\n!12 = !{!13}\n!13 = !{!12}\n";
        let text = expanded(ll);
        assert!(text.contains("@row() #{{ nounwind }}"));
        assert!(text.contains("!x !{!{!{!{!^}}}}"));
    }

    #[test]
    fn mixed_references_preserve_unresolved_and_literal_markers() {
        let ll = "define void @row() #1 {\n  ret void, !x !2 ; a#1 b!2 #9 # ! λ\n}\n\
                  attributes #1 = { nounwind }\n!2 = !{i32 3}\n";
        let text = expanded(ll);
        assert!(text.contains("@row() #{{ nounwind }}"));
        assert!(text.contains("!x !{!{i32 3}} ; a#1 b!2 #9 # ! λ"));
    }

    #[test]
    fn closure_follows_uses_and_leaves_out_the_unreached() {
        let ll = "define void @n_1() #0 {\n  call void @_RNvCs1a_5crate4step()\n  ret void\n}\n\
                  define void @_RNvCs1a_5crate4step() {\n  ret void\n}\n\
                  define void @_RNvCs1a_5crate8identity() {\n  ret void\n}\n\
                  attributes #0 = { nounwind }\n";
        let text = expanded(ll);
        assert!(
            text.contains("@n_1") && text.contains("4step") && text.contains("#{{ nounwind }}")
        );
        assert!(!text.contains("identity"));
    }

    #[test]
    fn cyclic_and_shared_definitions_appear_once_in_name_order() {
        let ll = "define void @z() {\n  call void @_Rhelper()\n}\n\
                  define void @_Rhelper() {\n  call void @z()\n}\n\
                  define void @a() {\n  call void @_Rhelper()\n}\n";
        let text = expanded(ll);
        assert_eq!(text.matches("define void").count(), 3);
        assert!(text.starts_with("_Rhelper\n"));
        assert!(text.find("\na\n").unwrap() < text.find("\nz\n").unwrap());
    }

    #[test]
    fn only_the_diagnostic_use_of_an_asm_location_is_ignored() {
        let ll = "define void @row() {\n  call void asm \"nop\", \"\"(), !srcloc !2\n  ret void\n}\n!2 = !{i64 123}\n";
        let key = closure;
        let moved = ll.replace("123", "456");
        assert_eq!(key(ll), key(&moved));
        assert_ne!(key(ll), key(&ll.replace("nop", "pause")));
        let shared = |s: &str| s.replace("ret void", "ret void, !other !2");
        assert_ne!(key(&shared(ll)), key(&shared(&moved)));
    }

    #[test]
    fn closure_does_not_depend_on_the_module_numbering() {
        let a = "define void @n_1() #0 {\n  ret void, !x !3\n}\nattributes #0 = { nounwind }\n!3 = !{!3, !4}\n!4 = !{i32 1}\n";
        let b = "define void @n_1() #7 {\n  ret void, !x !9\n}\nattributes #7 = { nounwind }\n!9 = !{!9, !1}\n!1 = !{i32 1}\n";
        assert_eq!(closure(a), closure(b));
        let c = "define void @n_1() #7 {\n  ret void, !x !9\n}\nattributes #7 = { nounwind }\n!9 = !{!9, !1}\n!1 = !{i32 2}\n";
        assert_ne!(closure(a), closure(c));
    }
}
