//! The source files the derivation debt scans: the exemptions from the walk, the peephole files
//! that stay scanned, and the staged files that name opcodes without decoding them.

use super::scan::{code_lines, files_under, ident_char, is_test_file};
use std::path::Path;

/// Directories of this crate's source the scan leaves out: `staged/` holds the rows, `bytecode/` is
/// the catalog that defines the vocabulary, and `compile/` emits opcodes.
const DEBT_EXEMPT_DIRECTORIES: &[&str] = &["staged", "bytecode", "compile"];

/// Files of this crate's source the scan leaves out: the module roots of `staged` and `bytecode`.
const DEBT_EXEMPT_FILES: &[&str] = &["staged.rs", "bytecode.rs"];

/// The files split out of the module root `staged.rs` that hold its tables: the records a lowering
/// emits, the fused pairs and chains a tier generates records for and their settings, and the rows
/// a tier names. The root's tables are the staged home's own, so the parts keep the root's place
/// outside `undecoding_staged_files`, as a split child of a `DEBT_FILES` entry keeps its parent's.
const STAGED_ROOT_PARTS: &[&str] = &[
    "staged/fused_rows.rs",
    "staged/fused_chains.rs",
    "staged/fused_settings.rs",
    "staged/row_consts.rs",
];

/// Files inside the exempt directories that single out opcodes: the peephole rewriters and the
/// validator. They are scanned on their own.
pub(super) const DEBT_FILES: &[&str] = &[
    "compile/rewrite.rs",
    "compile/deferred_rewrite.rs",
    "bytecode/validate.rs",
];

/// Whether `file` is a child module of a `DEBT_FILES` entry (`compile/rewrite/copies.rs` under
/// `compile/rewrite.rs`): a file split moves code into children, and they stay scanned.
pub(super) fn under_debt_file(file: &str) -> bool {
    DEBT_FILES.iter().any(|listed| {
        listed
            .strip_suffix(".rs")
            .is_some_and(|stem| file.starts_with(&format!("{stem}/")))
    })
}

/// Whether `file` (relative to `src`, or `../` for another crate) is left out of the walk.
pub(super) fn debt_exempt(file: &str) -> bool {
    !file.starts_with("../")
        && (DEBT_EXEMPT_FILES.contains(&file)
            || DEBT_EXEMPT_DIRECTORIES
                .iter()
                .any(|directory| file.starts_with(&format!("{directory}/"))))
}

/// Files of `staged/` that name opcodes in code but decode none: no `match` over a record's opcode
/// (`.op()`) and no opcode or class arm (`Op::X =>`, `Class::X |`). A row decodes its records where it names their opcodes;
/// a table-only file that names opcodes without decoding them is a tier's opcode knowledge moved
/// into `staged/`, and counts as debt like any tier file. `wasm_emit/` is the Wasm compiler, which
/// emits opcodes as `compile/` does. The parts of the module root (`STAGED_ROOT_PARTS`) are the root's
/// own tables, as the root `staged.rs` is.
pub(super) fn undecoding_staged_files(root: &Path) -> Vec<String> {
    files_under(root, "staged")
        .into_iter()
        .filter(|file| {
            file.ends_with(".rs")
                && !is_test_file(file)
                && !file.starts_with("staged/wasm_emit/")
                && !STAGED_ROOT_PARTS.contains(&file.as_str())
        })
        .filter(|file| {
            let source = std::fs::read_to_string(root.join(file)).unwrap();
            names_opcodes_without_decoding(&code_lines(&source))
        })
        .collect()
}

/// Whether `code` names the path `path` (`Op::`) as its own, not as the tail of a longer one (`IcOp::`).
fn names_path(code: &str, path: &str) -> bool {
    code.match_indices(path)
        .any(|(at, _)| !code[..at].ends_with(ident_char))
}

/// Whether `code` names an opcode or a class but decodes none: no `.op()` match, no `Op::$`
/// pattern and no `Op::X =>` or `Class::X |` arm. A path ending in `Op::` (`IcOp::`) names no
/// opcode: only the catalog's own `Op::` and `Class::` count.
fn names_opcodes_without_decoding(code: &str) -> bool {
    let names = names_path(code, "Op::") || names_path(code, "Class::");
    let decodes = code.contains(".op()")
        || code.contains("Op::$")
        || starts_arm(code, "Op::")
        || starts_arm(code, "Class::");
    names && !decodes
}

/// Whether `code` has an arm of `prefix` (`Op::X =>`, `Class::X |`).
fn starts_arm(code: &str, prefix: &str) -> bool {
    code.match_indices(prefix).any(|(at, _)| {
        let rest = &code[at + prefix.len()..];
        let name_end = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        let after = rest[name_end..].trim_start();
        after.starts_with("=>") || after.starts_with('|')
    })
}

#[test]
fn debt_staged_root_parts_exist() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for part in STAGED_ROOT_PARTS {
        assert!(
            src.join(part).is_file(),
            "{part} is listed in STAGED_ROOT_PARTS but is not a file under src"
        );
    }
}
