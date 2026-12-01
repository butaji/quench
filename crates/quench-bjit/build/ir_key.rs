//! The key of a shard's object: its rows' unoptimized LLVM IR (`--emit=llvm-ir -C opt-level=0 -C
//! no-prepopulate-passes`, where every source function a row runs is still its own `define` and every use a
//! `@name`), walked from the rows to every definition they reach, each with the attribute groups and metadata it
//! names written out in place of their module-wide numbers. A row has no call (`checks`), so the optimized object's
//! rows are made of exactly these definitions and the shard's arguments: two builds whose closures are the same text
//! make the same rows, whatever else of the staged source changed, and an edit changes the key of exactly the shards
//! whose rows reach what it changed.

use std::collections::{BTreeSet, HashMap};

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
    fn expand(&self, text: &str, open: &mut Vec<&'a str>, into: &mut String) {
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
            into.push_str(&text[at..next]);
            at = next;
        }
    }

    /// The reference (`#N` or `!N`) at `at` of `text`, written out, and its width in bytes; `None` where none starts.
    fn expand_reference(
        &self,
        text: &str,
        at: usize,
        open: &mut Vec<&'a str>,
        into: &mut String,
    ) -> Option<usize> {
        let b = text.as_bytes();
        let c = b[at];
        let digits = b[at + 1..]
            .iter()
            .take_while(|x| x.is_ascii_digit())
            .count();
        let follows_name = at > 0 && is_name_byte(b[at - 1]);
        if !((c == b'#' || c == b'!') && digits > 0 && !follows_name) {
            return None;
        }
        let number = &text[at + 1..at + 1 + digits];
        let table = if c == b'#' {
            &self.attributes
        } else {
            &self.metadata
        };
        let (&key, &body) = table.get_key_value(number)?;
        self.write_body(c, key, body, open, into);
        Some(1 + digits)
    }

    /// Writes a referenced group or node `body` (`key` in the table `c` names) in braces; a node already open is `!^`.
    fn write_body(
        &self,
        c: u8,
        key: &'a str,
        body: &'a str,
        open: &mut Vec<&'a str>,
        into: &mut String,
    ) {
        if c == b'!' && open.contains(&key) {
            into.push_str("!^");
            return;
        }
        into.push(c as char);
        into.push('{');
        if c == b'!' {
            open.push(key);
        }
        self.expand(body, open, into);
        if c == b'!' {
            open.pop();
        }
        into.push('}');
    }
}

/// The definitions the rows (`is_row`) of the module `ll` reach through uses, by name, each written out
/// (`Module::expand`), as one text: what the key hashes. Two modules give the same text exactly when the rows and
/// everything they reach are the same IR.
pub fn closure(ll: &str, is_row: impl Fn(&str) -> bool) -> String {
    let module = Module::read(ll);
    let mut seen: BTreeSet<&str> = module
        .items
        .keys()
        .copied()
        .filter(|name| is_row(name) && module.items[name].starts_with("define "))
        .collect();
    let mut queue: Vec<&str> = seen.iter().copied().collect();
    while let Some(name) = queue.pop() {
        for used in uses(module.items[name]) {
            if module.items.contains_key(used) && seen.insert(used) {
                queue.push(used);
            }
        }
    }
    let mut text = String::new();
    for name in seen {
        text.push_str(name);
        text.push('\n');
        module.expand(module.items[name], &mut Vec::new(), &mut text);
        text.push('\n');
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
        let text = closure(ll, ROW);
        assert!(
            text.contains("@n_1") && text.contains("4step") && text.contains("#{{ nounwind }}")
        );
        assert!(!text.contains("identity"));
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
