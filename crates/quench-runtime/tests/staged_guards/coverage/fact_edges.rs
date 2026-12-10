//! Who may test a fact (`staged::FactEdge`): the files that open an edge, per event, are the reviewed
//! list `staged/edge_sites.txt`, and the core rows that still test a fact per run are the shrink-only
//! ledger `staged/core_check_debt.txt`. The type makes a test without a token a compile error; these
//! ledgers make every token a decision someone recorded.

use super::derivation::{Ledger, hold_ledger};
use super::scan::{code_lines, files_under, is_test_file, src_root};
use super::*;

/// The reviewed edge sites.
const EDGE_SITES: Ledger = Ledger {
    path: "staged/edge_sites.txt",
    header: "# Edge sites: each file that opens a fact edge (`FactEdge::at`), per event\n\
        # (`tests/staged_guards/coverage/fact_edges.rs`, `facts_are_tested_only_at_listed_edges`). Lines are\n\
        # `file at:event count`. A new line is a reviewed decision that the file is where the fact is proved\n\
        # once (a load, a link, a call's entry, an installation, an allocation, an invalidation, a miss).\n",
    grown: "new fact edge: prove the fact at an edge already listed, or add the site to staged/edge_sites.txt by review",
};

/// The core check debt.
const CORE_CHECKS: Ledger = Ledger {
    path: "staged/core_check_debt.txt",
    header: "# Core check debt: each place a core row tests a fact per run (`FactEdge::core_check_debt`)\n\
        # (`tests/staged_guards/coverage/fact_edges.rs`, `core_fact_checks_only_shrink`). Lines are\n\
        # `file token count`; counts may only shrink, and a new line fails. Goal: an empty file.\n",
    grown: "new fact test in the core; take the proof from the edge that proves it once instead",
};

/// The constructor that opens an edge, its event the path's last segment.
const OPEN: &str = "FactEdge::at(";
/// The constructor of a core check, which only the debt ledger counts.
const DEBT: &str = "FactEdge::core_check_debt(";

/// The edges `code` opens, per `at:event`, and its core checks, as `core_check_debt`.
fn count_tokens(code: &str, file: &str, edges: &mut DebtMap, debt: &mut DebtMap) {
    for (at, _) in code.match_indices(OPEN) {
        let argument = &code[at + OPEN.len()..];
        let event = argument[..argument.find(')').unwrap()]
            .rsplit("::")
            .next()
            .unwrap();
        *edges
            .entry((file.to_owned(), format!("at:{}", event.trim())))
            .or_default() += 1;
    }
    let checks = code.matches(DEBT).count();
    if checks > 0 {
        debt.insert((file.to_owned(), "core_check_debt".to_owned()), checks);
    }
}

/// The edges and core checks of every production file of the crates that reach the runtime.
fn fact_tokens() -> (DebtMap, DebtMap) {
    let root = src_root();
    let (mut edges, mut debt) = (DebtMap::new(), DebtMap::new());
    for directory in crate::debt_scope::debt_roots(&root) {
        let files = if root.join(&directory).is_file() {
            vec![directory]
        } else {
            files_under(&root, &directory)
        };
        for file in files {
            if !file.ends_with(".rs") || is_test_file(&file) {
                continue;
            }
            let source = std::fs::read_to_string(root.join(&file)).unwrap();
            count_tokens(&code_lines(&source), &file, &mut edges, &mut debt);
        }
    }
    (edges, debt)
}

#[test]
fn an_edge_is_counted_by_its_event_and_a_debt_by_its_file() {
    let code = "let e = FactEdge::at(EdgeEvent::Miss);\nlet f = staged::FactEdge::at(staged::EdgeEvent::Load);\nlet d = FactEdge::core_check_debt();";
    let (mut edges, mut debt) = (DebtMap::new(), DebtMap::new());
    count_tokens(code, "f.rs", &mut edges, &mut debt);
    assert_eq!(edges[&("f.rs".to_owned(), "at:Miss".to_owned())], 1);
    assert_eq!(edges[&("f.rs".to_owned(), "at:Load".to_owned())], 1);
    assert_eq!(debt[&("f.rs".to_owned(), "core_check_debt".to_owned())], 1);
}

/// Facts are tested once, at an edge: a file that opens one is a reviewed site.
#[test]
fn facts_are_tested_only_at_listed_edges() {
    hold_ledger(&EDGE_SITES, fact_tokens().0);
}

/// The functional core only executes: the fact tests still inside it only shrink, and a new one fails here.
#[test]
fn core_fact_checks_only_shrink() {
    hold_ledger(&CORE_CHECKS, fact_tokens().1);
}
