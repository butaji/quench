//! The supernode list, generated from `supernodes.txt` (`stencils/supernodes.rs` includes the
//! generated `FAMILIES` and `SUPERNODES`). Each line is read and validated here: every opcode name
//! a label or a family line names must be an opcode of the runtime's table (the `opcodes!` entries
//! of `quench-runtime/src/bytecode/opcode_rows.rs`), every pattern must be one the rules build, and its
//! feeds, place sets and evidence must be named. Each entry's record must be a pair of
//! `quench-runtime/src/staged/fused_pairs.rs` (`with_fused_rows!`), and each label of its pattern must
//! be an instance of that pair's row. A bad line is a build error, with the line in the message.
//! The rules (`stencils/supernode_rules.rs`) decide what a pattern means; this file only reads the
//! data and writes the list's Rust text.

use super::supernode_rules::{
    self as rules, Family, LABEL_SEPARATOR, LINKS_OPEN, MAX_SUPERNODES, MAX_VARIANTS, NODES, Node,
    Operand, Shape, Supernode,
};

// Project names from the same macro invocations that define Op and FUSED_ROWS.
// Only the column boundaries matter here. The runtime owns the column semantics.
macro_rules! representative {
    ($($tokens:tt)*) => {};
}
macro_rules! opcodes {
    ($d:tt; $($name:ident $(; $column:ident $($value:ident)+)+, @ $result:ident, @ fields $fields:tt),+ $(,)?) => {
        pub(super) const NAMES: &[&str] = &[$(stringify!($name)),+];
    };
}
#[allow(unused_imports)]
#[path = "../../quench-runtime/src/bytecode/opcode_rows.rs"]
mod opcode_rows;

#[macro_use]
#[path = "../../quench-runtime/src/staged/fused_pairs.rs"]
mod fused_pairs;

macro_rules! pair_names {
    ($(($left:ident::bytecode::Op::$a:ident, $right:ident::bytecode::Op::$b:ident)),+ $(,)?) => {
        &[$((stringify!($a), stringify!($b))),+]
    };
}
const RECORDS: &[(&str, &str)] = with_fused_rows!(pair_names);

/// The checked-in list.
pub const LIST: &str = "supernodes.txt";
/// The prefix of a family line, and the separator of an entry's fields.
const FAMILY_PREFIX: &str = "opcode ";
const FIELD_SEPARATOR: char = '|';
/// The separator of an entry's record: the two rows of a `FUSED_ROWS` pair.
const RECORD_SEPARATOR: char = ';';

pub type Variant = [Node; NODES];

/// Reads and validates the list against the runtime catalog.
pub fn load(manifest: &std::path::Path) -> (Vec<Variant>, String) {
    let list = std::fs::read_to_string(manifest.join(LIST)).expect("read supernodes.txt");
    let mut families = Vec::new();
    let mut rows = Vec::new();
    let mut entries = Vec::new();
    for line in list
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        match line.strip_prefix(FAMILY_PREFIX) {
            Some(rest) => {
                let (name, kind, row) = family(line, rest);
                families.push((name, kind));
                rows.push((name, row));
            }
            None => entries.push(line),
        }
    }
    let (supernodes, lines): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .map(|line| entry(line, &families, &rows))
        .unzip();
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
    (variants, render(&families, &lines) + &matcher(&supernodes))
}

/// Keep file order for alternatives with the same row kinds.
fn matcher(entries: &[(Supernode<'_, Vec<Operand>>, Shape)]) -> String {
    let mut groups = std::collections::BTreeMap::new();
    for (index, (_, shape)) in entries.iter().enumerate() {
        groups.entry(shape).or_insert_with(Vec::new).push(index);
    }
    let mut text =
        String::from("pub fn candidates(shape: Shape) -> &'static [usize] { match shape {\n");
    for (shape, indices) in groups {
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
    assert!(
        opcode_rows::NAMES.contains(&name),
        "supernodes.txt: `{name}` is no opcode of the table"
    );
    assert!(
        opcode_rows::NAMES.contains(&row),
        "supernodes.txt: `{row}` is no opcode of the table"
    );
    let family = Family::parse(text)
        .unwrap_or_else(|| panic!("supernodes.txt: `{line}` names no row family"));
    (name, family, row)
}

/// An entry line, `pattern | record | feeds | first places | second places | evidence`, as the supernode it
/// names and its line of the generated list.
fn entry<'a>(
    line: &'a str,
    families: &[(&str, Family)],
    rows: &[(&str, &str)],
) -> ((Supernode<'a, Vec<Operand>>, Shape), String) {
    let fields: Vec<&str> = line.split(FIELD_SEPARATOR).map(str::trim).collect();
    let &[pattern, record, feeds, first, second, evidence] = fields.as_slice() else {
        panic!(
            "supernodes.txt: `{line}` is not `pattern | record | feeds | first places | second places | evidence`"
        )
    };
    let shape = check_pattern(pattern, families);
    check_record(pattern, record, rows);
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
    let text = supernode_line(pattern, &supernode.feeds, first, second, evidence);
    ((supernode, shape), text)
}

/// The labels of a pattern text, before its links.
fn labels_of(pattern: &str) -> &str {
    pattern
        .rsplit_once(LINKS_OPEN)
        .map_or(pattern, |(labels, _)| labels)
}

/// Checks that every label of `pattern` names an opcode of the table, and that the library builds
/// the pattern.
fn check_pattern(pattern: &str, families: &[(&str, Family)]) -> Shape {
    for label in labels_of(pattern).split(LABEL_SEPARATOR) {
        let name = rules::opcode_of_label(label);
        assert!(
            opcode_rows::NAMES.contains(&name),
            "supernodes.txt: `{name}` in `{pattern}` is no opcode of the table"
        );
    }
    rules::parse(pattern, families).unwrap_or_else(|| {
        panic!("supernodes.txt: `{pattern}` is not a pattern the library builds")
    })
}

/// Checks that `record`, `A;B`, is a `FUSED_ROWS` pair, and that each label of `pattern` is an instance of its row:
/// the label's opcode has that row in the family lines (`rows`).
fn check_record(pattern: &str, record: &str, rows: &[(&str, &str)]) {
    let names: Vec<&str> = record.split(RECORD_SEPARATOR).map(str::trim).collect();
    let &[first, second] = names.as_slice() else {
        panic!("supernodes.txt: `{record}` of `{pattern}` is not `Row;Row`")
    };
    assert!(
        RECORDS.contains(&(first, second)),
        "supernodes.txt: `{pattern}` names `{record}`, which is no FUSED_ROWS record"
    );
    for (label, row) in labels_of(pattern)
        .split(LABEL_SEPARATOR)
        .zip([first, second])
    {
        let opcode = rules::opcode_of_label(label);
        let instance = rows
            .iter()
            .find(|(name, _)| *name == opcode)
            .map(|(_, row)| *row);
        assert!(
            instance == Some(row),
            "supernodes.txt: `{label}` is no instance of `{row}`, the row of `{record}` in `{pattern}`"
        );
    }
}

/// The generated list's line of one supernode: its pattern, feeds, places and evidence.
fn supernode_line(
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
        "    Supernode {{ pattern: {pattern:?}, feeds: &[{}], places: [{first}, {second}], evidence: {evidence:?} }},\n",
        feed_text.join(", ")
    )
}

/// The generated file: `FAMILIES`, then `SUPERNODES` with the entries' lines.
fn render(families: &[(&str, Family)], lines: &[String]) -> String {
    let mut text = String::from("pub static FAMILIES: &[(&str, Family)] = &[\n");
    for (name, family) in families {
        text += &format!("    ({name:?}, Family::{family:?}),\n");
    }
    text += "];\n\npub static SUPERNODES: &[Supernode] = &[\n";
    for line in lines {
        text += line;
    }
    text += "];\n";
    text
}
