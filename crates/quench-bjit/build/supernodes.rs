//! The supernode list, generated from `supernodes.txt` (`stencils/supernodes.rs` includes the
//! generated `FAMILIES` and `SUPERNODES`). Each line is read and validated here: every opcode name
//! a label or a family line names must be an opcode of the runtime's table (the `opcodes!` entries
//! of `quench-runtime/src/bytecode/opcode_rows.rs`), every pattern must be one the rules build, and its
//! feeds, place sets and evidence must be named. Each entry's record must be a pair of
//! `quench-runtime/src/staged/fused_rows.rs` (`with_fused_rows!`), and each label of its pattern must
//! be an instance of that pair's row. A bad line is a build error, with the line in the message.
//! The rules (`stencils/supernode_rules.rs`) decide what a pattern means; this file only reads the
//! data and writes the list's Rust text.

use super::supernode_rules::{
    self as rules, Family, MAX_SUPERNODES, MAX_VARIANTS, NODES, Node, Shape, Supernode,
};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::{fs, path::Path};
use syn::Item;

/// The checked-in list.
const LIST: &str = include_str!("../supernodes.txt");
/// The runtime's opcode table, relative to the crate directory.
pub(crate) const OPCODE_TABLE: &str = "../quench-runtime/src/bytecode/opcode_rows.rs";
/// The runtime's fused rows, relative to the crate directory: the pairs of the `FUSED_ROWS` records.
pub(crate) const FUSED_ROWS_SOURCE: &str = "../quench-runtime/src/staged/fused_rows.rs";
/// The macro whose invocation lists the pairs, and the name of the callback it passes them to.
const FUSED_LIST_MACRO: &str = "with_fused_rows";
const FUSED_CALLBACK: &str = "callback";
/// The tokens of a `$callback!(...)` call: the `$`, the name, the `!` and the argument group.
const CALLBACK_CALL_TOKENS: usize = 4;
/// The prefix of a family line, and the separator of an entry's fields.
const FAMILY_PREFIX: &str = "opcode ";
const FIELD_SEPARATOR: char = '|';
/// The separator of an entry's record: the two rows of a `FUSED_ROWS` pair.
const RECORD_SEPARATOR: char = ';';
use super::{
    lint_catalog,
    supernode_rules::{LABEL_SEPARATOR, LINKS_OPEN},
};

pub type Variant = [Node; NODES];

/// Reads and validates the list; `manifest` is the crate directory, where the opcode table is.
pub fn load(manifest: &Path) -> (Vec<Variant>, String) {
    let table =
        fs::read_to_string(manifest.join(OPCODE_TABLE)).expect("read the runtime's opcode table");
    let opcodes = opcode_names(&table);
    let records = fused_records(manifest);
    let (families, entries) = split_list(&opcodes);
    let refs: Vec<(&str, Family)> = families
        .iter()
        .map(|(name, family, _)| (name.as_str(), *family))
        .collect();
    let rows: Vec<(&str, &str)> = families
        .iter()
        .map(|(name, _, row)| (name.as_str(), row.as_str()))
        .collect();
    let (supernodes, lines): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .map(|line| entry(line, &opcodes, &refs, &rows, &records))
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
    (variants, render(&refs, &lines) + &matcher(&supernodes))
}

/// The list's family lines, read as families with their rows, and its other lines, as the entries to read.
fn split_list(opcodes: &[String]) -> (Vec<(String, Family, String)>, Vec<&'static str>) {
    let mut families = Vec::new();
    let mut entries = Vec::new();
    for line in LIST
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        match line.strip_prefix(FAMILY_PREFIX) {
            Some(rest) => families.push(family(line, rest, opcodes)),
            None => entries.push(line),
        }
    }
    (families, entries)
}

/// Keep file order for alternatives with the same row kinds.
fn matcher(entries: &[(Supernode, Shape)]) -> String {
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

/// The names of the opcodes of the table, in table order: the rows `lint_catalog::table` reads from its `opcodes!`
/// invocation.
fn opcode_names(table: &str) -> Vec<String> {
    let file = syn::parse_file(table).expect("parse the runtime's opcode table");
    let names: Vec<String> = lint_catalog::table(&file)
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert!(
        !names.is_empty(),
        "no opcode entries found in {OPCODE_TABLE}"
    );
    names
}

/// The op-level pairs `with_fused_rows!` lists in `fused_rows.rs`: one `(A, B)` per `FUSED_ROWS` record.
fn fused_records(manifest: &Path) -> Vec<(String, String)> {
    let source = fs::read_to_string(manifest.join(FUSED_ROWS_SOURCE))
        .expect("read the runtime's fused rows");
    let file = syn::parse_file(&source).expect("parse the runtime's fused rows");
    let body = file
        .items
        .iter()
        .find_map(|item| match item {
            Item::Macro(definition)
                if definition
                    .ident
                    .as_ref()
                    .is_some_and(|name| name == FUSED_LIST_MACRO) =>
            {
                Some(definition.mac.tokens.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no `{FUSED_LIST_MACRO}` in {FUSED_ROWS_SOURCE}"));
    let list = callback_arguments(body)
        .unwrap_or_else(|| panic!("`{FUSED_LIST_MACRO}` passes no `{FUSED_CALLBACK}!` list"));
    list.into_iter()
        .filter_map(|tree| match tree {
            TokenTree::Group(group) if group.delimiter() == Delimiter::Parenthesis => {
                Some(pair_of(group.stream()))
            }
            _ => None,
        })
        .collect()
}

/// The argument tokens of the `$callback!(...)` call in a macro body, found through its groups.
fn callback_arguments(tokens: TokenStream) -> Option<TokenStream> {
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    let call = trees.windows(CALLBACK_CALL_TOKENS).find_map(|window| match window {
        [
            TokenTree::Punct(dollar),
            TokenTree::Ident(name),
            TokenTree::Punct(bang),
            TokenTree::Group(args),
        ] if dollar.as_char() == '$' && name == FUSED_CALLBACK && bang.as_char() == '!' => {
            Some(args.stream())
        }
        _ => None,
    });
    call.or_else(|| {
        trees.iter().find_map(|tree| match tree {
            TokenTree::Group(group) => callback_arguments(group.stream()),
            _ => None,
        })
    })
}

/// The op names of one pair, `$crate::bytecode::Op::A, $crate::bytecode::Op::B`: the last identifier of each path.
fn pair_of(arguments: TokenStream) -> (String, String) {
    let trees: Vec<TokenTree> = arguments.into_iter().collect();
    let names: Vec<String> = trees
        .split(|tree| matches!(tree, TokenTree::Punct(comma) if comma.as_char() == ','))
        .map(|path| match path.last() {
            Some(TokenTree::Ident(name)) => name.to_string(),
            _ => panic!("{FUSED_ROWS_SOURCE}: a fused pair is not two `Op` paths"),
        })
        .collect();
    let Ok([first, second]) = <[String; 2]>::try_from(names) else {
        panic!("{FUSED_ROWS_SOURCE}: a fused pair does not name two rows")
    };
    (first, second)
}

/// A family line's `<name> <family> <row>`: the name must be an opcode of the table, and `row` the `FUSED_ROWS` op
/// it is an instance of (its own name where it is one).
fn family(line: &str, rest: &str, opcodes: &[String]) -> (String, Family, String) {
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let &[name, text, row] = fields.as_slice() else {
        panic!("supernodes.txt: `{line}` is not `opcode <name> <family> <row>`")
    };
    assert!(
        opcodes.iter().any(|opcode| opcode == name),
        "supernodes.txt: `{name}` is no opcode of the table"
    );
    assert!(
        opcodes.iter().any(|opcode| opcode == row),
        "supernodes.txt: `{row}` is no opcode of the table"
    );
    let family = Family::parse(text)
        .unwrap_or_else(|| panic!("supernodes.txt: `{line}` names no row family"));
    (name.to_string(), family, row.to_string())
}

/// An entry line, `pattern | record | feeds | first places | second places | evidence`, as the supernode it
/// names and its line of the generated list.
fn entry(
    line: &'static str,
    opcodes: &[String],
    families: &[(&str, Family)],
    rows: &[(&str, &str)],
    records: &[(String, String)],
) -> ((Supernode, Shape), String) {
    let fields: Vec<&str> = line.split(FIELD_SEPARATOR).map(str::trim).collect();
    let &[pattern, record, feeds, first, second, evidence] = fields.as_slice() else {
        panic!(
            "supernodes.txt: `{line}` is not `pattern | record | feeds | first places | second places | evidence`"
        )
    };
    let shape = check_pattern(pattern, opcodes, families);
    check_record(pattern, record, rows, records);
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
        feeds: feeds.leak(),
        places: [place(first), place(second)],
        evidence,
    };
    let text = supernode_line(pattern, supernode.feeds, first, second, evidence);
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
fn check_pattern(pattern: &str, opcodes: &[String], families: &[(&str, Family)]) -> Shape {
    for label in labels_of(pattern).split(LABEL_SEPARATOR) {
        let name = rules::opcode_of_label(label);
        assert!(
            opcodes.iter().any(|opcode| opcode == name),
            "supernodes.txt: `{name}` in `{pattern}` is no opcode of the table"
        );
    }
    rules::parse(pattern, families).unwrap_or_else(|| {
        panic!("supernodes.txt: `{pattern}` is not a pattern the library builds")
    })
}

/// Checks that `record`, `A;B`, is a `FUSED_ROWS` pair, and that each label of `pattern` is an instance of its row:
/// the label's opcode has that row in the family lines (`rows`).
fn check_record(pattern: &str, record: &str, rows: &[(&str, &str)], records: &[(String, String)]) {
    let names: Vec<&str> = record.split(RECORD_SEPARATOR).map(str::trim).collect();
    let &[first, second] = names.as_slice() else {
        panic!("supernodes.txt: `{record}` of `{pattern}` is not `Row;Row`")
    };
    assert!(
        records
            .iter()
            .any(|(a, b)| a.as_str() == first && b.as_str() == second),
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
