use super::*;
use quench_emit::types::Kind;

/// Every three-register dense state over a spread of slot kinds, including the conflict fact.
fn sparse_test_states() -> Vec<Vec<Slot>> {
    const FACTS: [Slot; 9] = [
        Slot::DEFAULT,
        Slot::Value(Kind::I64),
        Slot::Memory32Address,
        Slot::Vector,
        Slot::Binding(7),
        Slot::Memory,
        Slot::Import(9),
        Slot::IndirectReference {
            signature: 11,
            table: 13,
        },
        Slot::Conflict,
    ];
    FACTS
        .iter()
        .flat_map(|first| {
            FACTS.iter().flat_map(move |second| {
                FACTS.iter().map(move |third| vec![*first, *second, *third])
            })
        })
        .collect::<Vec<_>>()
}

/// Builds the sparse analysis state holding each dense slot at its register index.
fn sparse_state(dense: &[Slot]) -> AnalysisState {
    let registers = u16::try_from(dense.len()).expect("small test state");
    let mut state = AnalysisState::new();
    for (index, slot) in dense.iter().copied().enumerate() {
        state
            .set(
                u16::try_from(index).expect("small test register"),
                registers,
                slot,
            )
            .expect("register in range");
    }
    state
}

/// Checks that joining two sparse states matches the dense per-register join and reports change.
fn assert_sparse_join_matches_dense(left: &[Slot], right: &[Slot]) {
    let mut expected = left.to_vec();
    let mut changed = false;
    for (slot, incoming) in expected.iter_mut().zip(right) {
        let joined = slot.join(*incoming);
        changed |= joined != *slot;
        *slot = joined;
    }

    let mut actual = sparse_state(left);
    assert_eq!(actual.join_from(&sparse_state(right)), changed);
    for (index, expected) in expected.iter().copied().enumerate() {
        assert_eq!(actual.get(index as u16, 3), Some(expected));
    }
}

/// Checks that a loop backedge's conflict stays sticky across later joins.
fn assert_loop_backedge_conflict_is_sticky() {
    // Once a loop backedge turns a fact into Conflict, later iterations
    // must not make it precise again.
    let mut loop_state = AnalysisState::new();
    let mut incoming = AnalysisState::new();
    incoming
        .set(0, 1, Slot::Value(Kind::I64))
        .expect("register in range");
    assert!(loop_state.join_from(&incoming));
    assert_eq!(loop_state.get(0, 1), Some(Slot::Conflict));
    assert!(!loop_state.join_from(&AnalysisState::new()));
    assert!(!loop_state.join_from(&incoming));
    assert_eq!(loop_state.get(0, 1), Some(Slot::Conflict));
    assert_eq!(loop_state.get(1, 1), None);

    loop_state
        .set(0, 1, Slot::DEFAULT)
        .expect("register in range");
    assert_eq!(loop_state.get(0, 1), Some(Slot::DEFAULT));
}

#[test]
fn sparse_analysis_states_preserve_register_joins() {
    assert_eq!(
        Slot::Memory32Address.join(Slot::Memory32Address),
        Slot::Memory32Address
    );
    assert_eq!(
        Slot::Memory32Address.join(Slot::Value(Kind::I64)),
        Slot::Value(Kind::I64)
    );
    assert_eq!(
        Slot::Value(Kind::I64).join(Slot::Memory32Address),
        Slot::Value(Kind::I64)
    );
    assert_eq!(Slot::Memory32Address.join(Slot::DEFAULT), Slot::Conflict);
    let states = sparse_test_states();
    for left in &states {
        for right in &states {
            assert_sparse_join_matches_dense(left, right);
        }
    }
    assert_loop_backedge_conflict_is_sticky();
}
