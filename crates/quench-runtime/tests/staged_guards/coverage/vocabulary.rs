//! The vocabulary that names an opcode or an opcode family: the catalog's opcodes, predicates and
//! families, and the staged rows' operations and meanings.

use super::scan::src_root;
use super::*;

/// The vocabulary that names an opcode or an opcode family.
pub(super) struct Vocabulary {
    pub(super) opcodes: BTreeSet<&'static str>,
    pub(super) predicates: BTreeSet<String>,
    pub(super) classes: BTreeSet<String>,
    pub(super) denotations: BTreeSet<String>,
    /// The staged rows' variants (`staged::Operation`) and meanings (`staged::meaning::Meaning`): a
    /// tier that matches one and writes its own code for it is a hand-written arm of that row.
    pub(super) operations: BTreeSet<String>,
    pub(super) meanings: BTreeSet<String>,
}

pub(super) fn vocabulary() -> Vocabulary {
    let root = src_root();
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let mut predicates = BTreeSet::new();
    for file in [
        "bytecode.rs",
        "bytecode/op_classes.rs",
        "bytecode/field_store.rs",
        "bytecode/op_catalog.rs",
    ] {
        op_predicate_methods(&read(file), &mut predicates);
    }
    Vocabulary {
        opcodes: quench_runtime::bytecode::Op::NAMES
            .iter()
            .copied()
            .collect(),
        predicates,
        classes: enum_variants(&read("bytecode/op_catalog.rs"), "Class")
            .into_iter()
            .filter(|v| v != "Other")
            .collect(),
        denotations: enum_variants(&read("bytecode/denotation.rs"), "JsDenotation")
            .into_iter()
            .collect(),
        operations: enum_variants(&read("staged/operation/variants.rs"), "Operation<W, P>")
            .into_iter()
            .collect(),
        meanings: enum_variants(&read("staged/meaning.rs"), "Meaning")
            .into_iter()
            .collect(),
    }
}

/// The `is_*(self)` methods of every `impl Op` block in `source`: opcode predicates.
fn op_predicate_methods(source: &str, into: &mut BTreeSet<String>) {
    for block in source.split("\nimpl Op {").skip(1) {
        let body = block.split("\n}\n").next().unwrap_or(block);
        for (at, _) in body.match_indices("fn is_") {
            let name: String = body[at + 3..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if body[at + 3 + name.len()..].starts_with("(self)") {
                into.insert(name);
            }
        }
    }
    // The catalog's generated predicates: `is_x => X,` lines of `op_predicates!`.
    if let Some(list) = source.split("op_predicates! {").nth(1) {
        for line in list.split("\n}").next().unwrap().lines() {
            let line = line.trim();
            if let Some((name, _)) = line.split_once(" =>") {
                if name.starts_with("is_") {
                    into.insert(name.to_owned());
                }
            }
        }
    }
}

/// The variants of `enum name` declared in `source`.
fn enum_variants(source: &str, name: &str) -> Vec<String> {
    let body = source
        .split(&format!("enum {name} {{"))
        .nth(1)
        .unwrap()
        .split("\n}")
        .next()
        .unwrap();
    body.lines()
        .map(str::trim)
        .filter(|line| line.starts_with(|c: char| c.is_ascii_uppercase()))
        .map(|line| {
            line.chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect()
        })
        .collect()
}
