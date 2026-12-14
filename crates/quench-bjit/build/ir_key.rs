//! The key of a shard's object: its rows' unoptimized LLVM IR (`--emit=llvm-ir -C opt-level=0 -C
//! no-prepopulate-passes`, where every source function a row runs is still its own `define` and every use a
//! `@name`), walked from the rows to every definition they reach, each with the attribute groups and metadata it
//! names written out in place of their module-wide numbers. Only diagnostic source offsets are discarded.
//! A row has no call (`checks`), so its object depends on these definitions and the shard's arguments.

use std::collections::HashMap;

/// Whether `b` may be part of an unquoted LLVM name.
fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'-')
}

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
    let end = b.iter().take_while(|&&x| is_name_byte(x)).count();
    &text[..end]
}

/// Every `@name` a definition's text uses.
fn uses(body: &str) -> impl Iterator<Item = &str> {
    body.match_indices('@')
        .map(move |(at, _)| read_name(&body[at + 1..]))
        .filter(|name| !name.is_empty())
}

/// An LLVM IR module's parts by name: each function's text from `define` to its closing brace, each global's line,
/// and the attribute groups (`attributes #N = ...`) and metadata nodes (`!N = ...`) by number.
struct Module<'a> {
    items: HashMap<&'a str, &'a str>,
    attributes: HashMap<&'a str, &'a str>,
    metadata: HashMap<&'a str, &'a str>,
}

/// The end offset in `ll` of the `define` whose first line is `line`: through the line that closes it (`}`).
fn define_end(lines: &mut std::str::Lines<'_>, line: &str, base: usize) -> usize {
    let mut end = line.as_ptr() as usize - base + line.len();
    for next in lines.by_ref() {
        end = next.as_ptr() as usize - base + next.len();
        if next == "}" {
            break;
        }
    }
    end
}

/// A metadata line's rest (`N = node`) as its number and node, if the number is all digits.
fn metadata_node(rest: &str) -> Option<(&str, &str)> {
    let (number, node) = rest.split_once(" = ")?;
    number
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then_some((number, node))
}

/// LLVM's trailing `!srcloc` attachment holds inline assembly diagnostic offsets.
/// Normalize this use alone. The same node may carry semantic data elsewhere.
fn diagnostic_location(text: &str, start: usize, end: usize) -> bool {
    text.as_bytes()[start] == b'!'
        && text[..start].ends_with(", !srcloc ")
        && text.as_bytes().get(end) == Some(&b'\n')
}

impl<'a> Module<'a> {
    fn read(ll: &'a str) -> Self {
        let (mut items, mut attributes, mut metadata) =
            (HashMap::new(), HashMap::new(), HashMap::new());
        let base = ll.as_ptr() as usize;
        let mut lines = ll.lines();
        while let Some(line) = lines.next() {
            if line.starts_with("define ") {
                let start = line.as_ptr() as usize - base;
                let end = define_end(&mut lines, line, base);
                if let Some(at) = line.find('@') {
                    items.insert(read_name(&line[at + 1..]), &ll[start..end]);
                }
            } else if let Some(rest) = line.strip_prefix('@') {
                items.insert(read_name(rest), line);
            } else if let Some(rest) = line.strip_prefix("attributes #") {
                if let Some((number, group)) = rest.split_once(" = ") {
                    attributes.insert(number, group);
                }
            } else if let Some((number, node)) = line.strip_prefix('!').and_then(metadata_node) {
                metadata.insert(number, node);
            }
        }
        Self {
            items,
            attributes,
            metadata,
        }
    }

    /// `text` with every `#N` attribute group and `!N` metadata node it names written out (a node inside itself as
    /// `!^`), so the text does not depend on how the rest of the module numbered them.
    fn expand(&self, text: &'a str, open: &mut Vec<&'a str>, into: &mut Vec<&'a str>) {
        let b = text.as_bytes();
        let mut at = 0;
        while at < b.len() {
            if let Some(width) = self.expand_reference(text, at, open, into) {
                at += width;
                continue;
            }
            // Up to the next `#` or `!` (both ASCII, so a char boundary).
            let next = b[at + 1..]
                .iter()
                .position(|&x| x == b'#' || x == b'!')
                .map_or(b.len(), |p| at + 1 + p);
            into.push(&text[at..next]);
            at = next;
        }
    }

    /// The reference (`#N` or `!N`) at `at` of `text`, written out, and its width in bytes; `None` where none starts.
    fn expand_reference(
        &self,
        text: &str,
        at: usize,
        open: &mut Vec<&'a str>,
        into: &mut Vec<&'a str>,
    ) -> Option<usize> {
        let b = text.as_bytes();
        let c = b[at];
        if !matches!(c, b'#' | b'!') || (at > 0 && is_name_byte(b[at - 1])) {
            return None;
        }
        let digits = b[at + 1..]
            .iter()
            .take_while(|x| x.is_ascii_digit())
            .count();
        if digits == 0 {
            return None;
        }
        let end = at + 1 + digits;
        let number = &text[at + 1..end];
        let table = if c == b'#' {
            &self.attributes
        } else {
            &self.metadata
        };
        let (&key, &body) = table.get_key_value(number)?;
        if diagnostic_location(text, at, end) {
            into.push("!<location>");
        } else {
            self.write_body(c, key, body, open, into);
        }
        Some(1 + digits)
    }

    /// Writes a referenced group or node `body` (`key` in the table `c` names) in braces; a node already open is `!^`.
    fn write_body(
        &self,
        c: u8,
        key: &'a str,
        body: &'a str,
        open: &mut Vec<&'a str>,
        into: &mut Vec<&'a str>,
    ) {
        if c == b'!' && open.contains(&key) {
            into.push("!^");
            return;
        }
        into.push(if c == b'!' { "!{" } else { "#{" });
        if c == b'!' {
            open.push(key);
        }
        self.expand(body, open, into);
        if c == b'!' {
            open.pop();
        }
        into.push("}");
    }
}

/// The definitions the rows (`is_row`) of the module `ll` reach through uses, by name, each written out
/// (`Module::expand`), as borrowed fragments. The key hashes their concatenation without copying the IR.
/// Only the rows and their reachable definitions contribute to the key.
pub fn closure(ll: &str, is_row: impl Fn(&str) -> bool) -> Vec<&str> {
    let mut module = Module::read(ll);
    // The map contains only unreached definitions. Taking an entry claims
    // it once even when several paths reach it or the graph contains cycles.
    let mut reached: Vec<_> = module
        .items
        .extract_if(|name, body| is_row(name) && body.starts_with("define "))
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
    let mut text = Vec::new();
    let mut open = Vec::new();
    for (name, body) in reached {
        text.push(name);
        text.push("\n");
        module.expand(body, &mut open, &mut text);
        text.push("\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: fn(&str) -> bool = |name| !name.starts_with("_R");

    #[test]
    fn closure_follows_uses_and_leaves_out_the_unreached() {
        let ll = "define void @n_1() #0 {\n  call void @_RNvCs1a_5crate4step()\n  ret void\n}\n\
                  define void @_RNvCs1a_5crate4step() {\n  ret void\n}\n\
                  define void @_RNvCs1a_5crate8identity() {\n  ret void\n}\n\
                  attributes #0 = { nounwind }\n";
        let text = closure(ll, ROW).concat();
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
        let text = closure(ll, ROW).concat();
        assert_eq!(text.matches("define void").count(), 3);
        assert!(text.starts_with("_Rhelper\n"));
        assert!(text.find("\na\n").unwrap() < text.find("\nz\n").unwrap());
    }

    #[test]
    fn only_the_diagnostic_use_of_an_asm_location_is_ignored() {
        let ll = "define void @row() {\n  call void asm \"nop\", \"\"(), !srcloc !2\n  ret void\n}\n!2 = !{i64 123}\n";
        let key = |s: &str| closure(s, ROW).concat();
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
        assert_eq!(closure(a, ROW), closure(b, ROW));
        let c = "define void @n_1() #7 {\n  ret void, !x !9\n}\nattributes #7 = { nounwind }\n!9 = !{!9, !1}\n!1 = !{i32 2}\n";
        assert_ne!(closure(a, ROW), closure(c, ROW));
    }
}
