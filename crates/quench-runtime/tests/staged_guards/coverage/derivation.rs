//! The derivation debt of the tree: each place a tier decides an opcode's meaning outside its staged
//! row, per (file, token), held by the shrink-only ledger `staged/derivation_debt.txt`.

use super::debt_files::{DEBT_FILES, debt_exempt, undecoding_staged_files, under_debt_file};
use super::decisions::count_decisions;
use super::opcode_lists::count_staged_opcode_lists;
use super::scan::{is_test_file, production_code, relative_name, src_root};
use super::stencil_rows::staged_wrappers;
use super::vocabulary::vocabulary;
use super::*;
use quench_runtime::bytecode::Op;
use std::path::{Path, PathBuf};

/// The derivation debt of the tree, per (file, token).
fn derivation_debt() -> DebtMap {
    let root = src_root();
    let words = vocabulary();
    let mut debt = BTreeMap::new();
    for file in debt_source_files(&root) {
        if !file.ends_with(".rs") || is_test_file(&file) {
            continue;
        }
        let source = std::fs::read_to_string(root.join(&file)).unwrap();
        let family = module_family(&root, &file);
        count_decisions(
            (production_code(&source), &family),
            &file,
            &words,
            &mut debt,
        );
    }
    count_staged_opcode_lists(&root, &words, &mut debt);
    unstaged_opcode_debt(&mut debt);
    debt
}

/// The staged step wrappers of `file`'s module family: the module files above it (`a.rs` for `a/b.rs`, up to
/// its crate's `src`) and every file of the module directory below it (`b/` for `b.rs`), the files a
/// split carries its code between.
fn module_family(root: &Path, file: &str) -> Vec<String> {
    let path = root.join(file);
    let mut members = Vec::new();
    for directory in path.ancestors().skip(1) {
        if directory.file_name().is_none_or(|name| name == "src") {
            break;
        }
        members.push(directory.with_extension("rs"));
    }
    let mut pending = vec![path.with_extension("")];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)
            .into_iter()
            .flatten()
            .map(Result::unwrap)
        {
            let entry = entry.path();
            if entry.is_dir() {
                pending.push(entry);
            } else {
                members.push(entry);
            }
        }
    }
    members
        .iter()
        .filter(|member| {
            member
                .extension()
                .is_some_and(|extension| extension == "rs")
                && !is_test_file(&relative_name(root, member))
        })
        .flat_map(|member| module_wrappers(member))
        .collect()
}

/// The staged step wrappers of the module file `member` (`staged_wrappers`), found once per scan: a
/// parent module is in the family of every file split from it.
fn module_wrappers(member: &Path) -> Vec<String> {
    thread_local! {
        static READ: std::cell::RefCell<BTreeMap<PathBuf, Vec<String>>> = const { std::cell::RefCell::new(BTreeMap::new()) };
    }
    READ.with_borrow_mut(|read| {
        read.entry(member.to_path_buf())
            .or_insert_with(|| {
                std::fs::read_to_string(member)
                    .map(|source| staged_wrappers(production_code(&source)))
                    .unwrap_or_default()
            })
            .clone()
    })
}

/// The source files the scan reads: the walk of each debt root, the debt files, and the staged
/// files that name opcodes without decoding them.
pub(super) fn debt_source_files(root: &Path) -> BTreeSet<String> {
    let mut pending: Vec<PathBuf> = crate::debt_scope::debt_roots(root)
        .iter()
        .map(|directory| root.join(directory))
        .collect();
    // Keyed by path relative to `src`, so a file both walked and listed in `DEBT_FILES` counts once.
    let mut files: BTreeSet<String> = DEBT_FILES.iter().map(|file| file.to_string()).collect();
    while let Some(directory) = pending.pop() {
        // A crate's top-level source file (`build.rs`) is a root of its own.
        if directory.is_file() {
            files.insert(relative_name(root, &directory));
            continue;
        }
        // A missing root is a moved tree: the scan must fail there, not read nothing.
        let entries = std::fs::read_dir(&directory).unwrap_or_else(|error| {
            panic!("derivation debt root {}: {error}", directory.display())
        });
        for entry in entries.map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let file = relative_name(root, &path);
            if !debt_exempt(&file) || under_debt_file(&file) {
                files.insert(file);
            }
        }
    }
    files.extend(undecoding_staged_files(root));
    files
}

/// Opcodes with no staged row: a JS opcode the catalog gives no staged decoder, a Wasm opcode no
/// `wasm_step::Step` describes. An op the catalog marks `NO_STEP` has no meaning to derive: the wide
/// prefix (`Wide`) is never dispatched, and `Nop` does nothing.
fn unstaged_opcode_debt(debt: &mut DebtMap) {
    for index in 0..Op::COUNT {
        let op = Op::from_index(index).unwrap();
        if !quench_runtime::staged::op_has_row(op) {
            debt.insert(
                (
                    "<catalog>".to_owned(),
                    format!("unstaged:{}", Op::NAMES[index]),
                ),
                1,
            );
        }
    }
}

/// A shrink-only ledger of debt: where it lives under `src`, its header, and what a grown entry asks for.
pub(super) struct Ledger {
    pub(super) path: &'static str,
    pub(super) header: &'static str,
    pub(super) grown: &'static str,
}

/// The derivation ledger: each place a tier decides an opcode's meaning outside its staged row.
const DERIVATION: Ledger = Ledger {
    path: "staged/derivation_debt.txt",
    header: "# Derivation debt: each place a tier decides an opcode's meaning outside its staged row\n\
        # (`tests/staged_guards/coverage.rs`, `tiers_derive_opcode_meaning_from_the_interpreter`). Lines are\n\
        # `file token count`; counts may only shrink, and a new line fails. Goal: an empty file.\n",
    grown: "new hand-written opcode meaning; derive it from the opcode's staged row instead",
};

/// The ledger text of `debt`: `header`, the total, then one `file token count` line per entry.
fn render_debt(header: &str, debt: &DebtMap) -> String {
    let total: usize = debt.values().sum();
    let mut out = format!("{header}# total {total}\n");
    for ((file, token), count) in debt {
        out.push_str(&format!("{file} {token} {count}\n"));
    }
    out
}

/// The entries of a ledger text: `file token count` lines, with `#` lines as comments.
fn parse_debt(text: &str) -> DebtMap {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut fields = line.split(' ');
            let (file, token, count) = (
                fields.next().unwrap(),
                fields.next().unwrap(),
                fields.next().unwrap(),
            );
            ((file.to_owned(), token.to_owned()), count.parse().unwrap())
        })
        .collect()
}

/// The lines of `found` whose count exceeds its allowance in `allowed`, with both counts.
fn grown_debt_lines(found: &DebtMap, allowed: &DebtMap) -> Vec<String> {
    found
        .iter()
        .filter(|(key, count)| **count > allowed.get(*key).copied().unwrap_or(0))
        .map(|((file, token), count)| {
            format!(
                "{file} {token}: {count} (allowed {})",
                allowed
                    .get(&(file.clone(), token.clone()))
                    .copied()
                    .unwrap_or(0)
            )
        })
        .collect()
}

/// Holds `ledger` to `found`: a grown or new entry fails; a shrunk one is written down under
/// `QUENCH_DEBT_WRITE` and fails otherwise, so the ledger never keeps slack. `QUENCH_DEBT_WRITE=init`
/// records the debt as it stands (a first baseline only).
pub(super) fn hold_ledger(ledger: &Ledger, found: DebtMap) {
    let path = src_root().join(ledger.path);
    let write = || std::fs::write(&path, render_debt(ledger.header, &found)).unwrap();
    if std::env::var("QUENCH_DEBT_WRITE").as_deref() == Ok("init") {
        return write();
    }
    let allowed = parse_debt(&std::fs::read_to_string(&path).unwrap_or_default());
    let grew = grown_debt_lines(&found, &allowed);
    assert!(grew.is_empty(), "{}:\n{}", ledger.grown, grew.join("\n"));
    if found != allowed {
        if std::env::var_os("QUENCH_DEBT_WRITE").is_some() {
            write();
        } else {
            panic!(
                "{} shrank ({} -> {}): rerun with QUENCH_DEBT_WRITE=1 to lower it",
                ledger.path,
                allowed.values().sum::<usize>(),
                found.values().sum::<usize>()
            );
        }
    }
}

/// Futamura's projections, enforced: every tier's meaning of an opcode is its staged row,
/// specialized. The debt of hand-written decisions only shrinks, and a new one fails here.
#[test]
fn tiers_derive_opcode_meaning_from_the_interpreter() {
    hold_ledger(&DERIVATION, derivation_debt());
}
