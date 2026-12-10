//! The coverage tests: which opcodes the staged layer decodes, and that tiers derive from it.
//!
//! Each concern is a child module of `coverage/`: the layout decodes, the derivation debt's scan
//! (its files, its opcode lists, its decisions, its stencil rows), the derivation ledger itself, the
//! fact edges and the core's fact checks, and the staged rows' encoders, row selectors and aliases.

use quench_runtime::staged::Operation;
use std::collections::{BTreeMap, BTreeSet};

#[path = "coverage/aliases.rs"]
mod aliases;
#[path = "coverage/debt_files.rs"]
mod debt_files;
#[path = "coverage/decisions.rs"]
mod decisions;
#[path = "coverage/derivation.rs"]
mod derivation;
#[path = "coverage/encoders.rs"]
mod encoders;
#[path = "coverage/fact_edges.rs"]
mod fact_edges;
#[path = "coverage/layout.rs"]
mod layout;
#[path = "coverage/meaning.rs"]
mod meaning;
#[path = "coverage/opcode_lists.rs"]
mod opcode_lists;
#[path = "coverage/row_selectors.rs"]
mod row_selectors;
#[path = "coverage/scan.rs"]
mod scan;
#[path = "coverage/stencil_rows.rs"]
mod stencil_rows;
#[path = "coverage/vocabulary.rs"]
mod vocabulary;

/// A staged row as the tests decode it: `staged::Operation` with no attachment.
type Row = Operation<u64, ()>;

/// The derivation debt's entries: (file, token) to its count.
type DebtMap = BTreeMap<(String, String), usize>;
