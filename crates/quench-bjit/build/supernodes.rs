//! The supernode list, generated from `supernodes.txt` (`stencils/supernodes.rs` includes the
//! generated `FAMILIES` and `SUPERNODES`). The library checks opcode and fused pair membership
//! when it compiles the generated table. The generator resolves the pattern, feeds and place sets
//! and verifies the evidence field and stencil budgets.
//! The rules (`stencils/supernode_rules.rs`) decide what a pattern means; this file only reads the
//! data and writes the list's Rust text.

#[path = "supernodes/groups.rs"]
mod groups;
pub(crate) use groups::Groups;

use super::supernode_rules::{
    self as rules, Family, MAX_SUPERNODES, MAX_VARIANTS, NODES, Node, Operand, Shape, Supernode,
};

/// The checked-in list.
pub const LIST: &str = "supernodes.txt";
/// The prefix of a family line, and the separator of an entry's fields.
const FAMILY_PREFIX: &str = "opcode ";
const FIELD_SEPARATOR: char = '|';
pub type Variant = [Node; NODES];

/// Reads and validates the list against the runtime catalog.
pub fn load(manifest: &std::path::Path) -> (Vec<Variant>, String) {
    let list = std::fs::read_to_string(manifest.join(LIST)).expect("read supernodes.txt");
    let mut text = String::from("pub static FAMILIES: &[(&str, Family)] = &[\n");
    let mut families = Vec::new();
    let mut entries = Vec::new();
    for line in list
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        match line.strip_prefix(FAMILY_PREFIX) {
            Some(rest) => {
                let (name, kind, row) = family(line, rest);
                text += &format!("    family!({name}, {row}, {kind:?}),\n");
                families.push((name, kind, row));
            }
            None => entries.push(line),
        }
    }
    text += "];\n\npub static SUPERNODES: &[Supernode] = &[\n";
    let mut supernodes = Vec::with_capacity(entries.len());
    for line in entries {
        let (node, source) = entry(line, &families);
        supernodes.push(node);
        text += &source;
    }
    text += "];\n";
    assert!(
        supernodes.len() <= MAX_SUPERNODES,
        "supernodes.txt holds {} entries, over the budget of {MAX_SUPERNODES}",
        supernodes.len()
    );
    let variants = rules::instances(&supernodes);
    assert!(
        variants.len() <= MAX_VARIANTS,
        "supernodes.txt builds {} variants, over the budget of {MAX_VARIANTS}",
        variants.len()
    );
    (variants, text + &matcher(&supernodes))
}

/// Keep file order for alternatives with the same row kinds.
fn matcher(entries: &[(Supernode<'_, Vec<Operand>>, Shape)]) -> String {
    let mut groups: Groups<Shape, Vec<usize>> = Groups::with_capacity(entries.len());
    for (index, (_, shape)) in entries.iter().enumerate() {
        groups.get_or_default(*shape).push(index);
    }
    let mut text =
        String::from("pub fn candidates(shape: Shape) -> &'static [usize] { match shape {\n");
    for (shape, indices) in groups.into_entries() {
        let keys = shape.map(|key| format!("Key::{key:?}"));
        text += &format!("    [{}] => &{indices:?},\n", keys.join(", "));
    }
    text + "    _ => &[],\n} }\n"
}

/// A family line's `<name> <family> <row>`: the name must be an opcode of the table, and `row` the `FUSED_ROWS` op
/// it is an instance of (its own name where it is one).
fn family<'a>(line: &str, rest: &'a str) -> (&'a str, Family, &'a str) {
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let &[name, text, row] = fields.as_slice() else {
        panic!("supernodes.txt: `{line}` is not `opcode <name> <family> <row>`")
    };
    // These fields become Rust identifiers in the generated family table.
    for op in [name, row] {
        assert!(
            op.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && op.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
            "supernodes.txt: `{op}` is not an opcode identifier"
        );
    }
    let family = Family::parse(text)
        .unwrap_or_else(|| panic!("supernodes.txt: `{line}` names no row family"));
    (name, family, row)
}

/// An entry line, `pattern | feeds | first places | second places | evidence`, as the supernode it
/// names and its line of the generated list.
fn entry<'a>(
    line: &'a str,
    families: &[(&str, Family, &str)],
) -> ((Supernode<'a, Vec<Operand>>, Shape), String) {
    let fields: Vec<&str> = line.split(FIELD_SEPARATOR).map(str::trim).collect();
    let &[pattern, feeds, first, second, evidence] = fields.as_slice() else {
        panic!(
            "supernodes.txt: `{line}` is not `pattern | feeds | first places | second places | evidence`"
        )
    };
    let (shape, pair) = rules::parse_with(pattern, |name| {
        families
            .iter()
            .find(|(opcode, _, _)| *opcode == name)
            .map(|&(_, family, row)| (family, row))
    })
    .unwrap_or_else(|| panic!("supernodes.txt: `{pattern}` is not a pattern the library builds"));
    let feeds = rules::feeds_of(feeds)
        .unwrap_or_else(|| panic!("supernodes.txt: `{line}` names no feeds of A or B"));
    let place = |name: &str| {
        rules::place_class(name)
            .unwrap_or_else(|| panic!("supernodes.txt: `{name}` is no place set"))
    };
    assert!(
        !evidence.is_empty(),
        "supernodes.txt: `{pattern}` has no evidence"
    );
    let supernode = Supernode {
        pattern,
        feeds,
        places: [place(first), place(second)],
        evidence,
    };
    let text = supernode_line(pair, pattern, &supernode.feeds, first, second, evidence);
    ((supernode, shape), text)
}

/// The generated list's line of one supernode: its pattern, feeds, places and evidence.
fn supernode_line(
    [a, b]: [&str; NODES],
    pattern: &str,
    feeds: &[impl std::fmt::Debug],
    first: &str,
    second: &str,
    evidence: &str,
) -> String {
    let feed_text: Vec<String> = feeds
        .iter()
        .map(|feed| format!("Operand::{feed:?}"))
        .collect();
    format!(
        "    fused!({a}, {b}, Supernode {{ pattern: {pattern:?}, feeds: &[{}], places: [{first}, {second}], evidence: {evidence:?} }}),\n",
        feed_text.join(", ")
    )
}
