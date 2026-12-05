//! Guard policy and fixture decision tests.

use super::{
    ChangeKind, Checkpoint, Pair, bootstrap_interval, decide_fixture, fixture_needs_top_up,
    same_corpus_checkout, suite_fixture_names, suite_fixture_names_from_inputs,
};

fn state(change_kind: ChangeKind) -> Checkpoint {
    Checkpoint {
        schema: 1,
        created_unix_ns: 0,
        updated_unix_ns: 0,
        change_kind,
        minimum_clean_pairs: 7,
        top_up_rounds: 7,
        maximum_top_up_batches_per_fixture: 2,
        instruction_aa_band_percent: 0.14,
        maximum_rss_increase_percent: 0.5,
        measurement_runner: super::FileIdentity {
            path: "runner".into(),
            sha256: "runner-sha".into(),
        },
        baseline: super::EngineIdentity {
            path: "baseline".into(),
            sha256: "baseline-sha".into(),
        },
        candidate: super::EngineIdentity {
            path: "candidate".into(),
            sha256: "candidate-sha".into(),
        },
        timeout_ms: 300_000,
        source_revision: "revision".into(),
        source_dirty: true,
        corpus: serde_json::json!({"revision": "corpus"}),
        suite_inputs: serde_json::json!([]),
        initial_report: super::FileIdentity {
            path: "report".into(),
            sha256: "report-sha".into(),
        },
        top_up_batches: Vec::new(),
    }
}

#[test]
fn top_up_fixture_set_is_derived_without_the_full_suite_flag() {
    let report = serde_json::json!({
        "corpus": {"fixture_set_matches": false},
        "suite_inputs": [
            {"path": "v8-v7/base.js"},
            {"path": "v8-v7/deltablue.js"}
        ]
    });

    assert_eq!(
        suite_fixture_names_from_inputs(&report).unwrap(),
        ["deltablue.js".to_string()].into_iter().collect()
    );
    assert!(suite_fixture_names(&report).is_err());
}

#[test]
fn corpus_fixture_subset_is_not_checkout_identity() {
    let expected = serde_json::json!({
        "pinned_revision": "corpus-revision",
        "checkout_revision": "checkout-revision",
        "checkout_clean": true,
        "fixture_set_matches": true
    });
    let subset = serde_json::json!({
        "pinned_revision": "corpus-revision",
        "checkout_revision": "checkout-revision",
        "checkout_clean": true,
        "fixture_set_matches": false
    });
    let changed_checkout = serde_json::json!({
        "pinned_revision": "corpus-revision",
        "checkout_revision": "different-checkout",
        "checkout_clean": true,
        "fixture_set_matches": false
    });

    assert!(same_corpus_checkout(&subset, &expected));
    assert!(!same_corpus_checkout(&changed_checkout, &expected));
}

#[test]
fn semantic_neutral_metadata_can_use_instruction_fallback() {
    let candidate = state(ChangeKind::SemanticNeutralMetadataOrDispatch);
    let pairs = (0..11)
        .map(|_| Pair {
            clean: false,
            cycle_percent: Some(4.0),
            instruction_percent: Some(0.05),
            rss_percent: Some(0.1),
        })
        .collect::<Vec<_>>();
    let decision = decide_fixture(&candidate, &pairs);
    assert_eq!(decision.classification, "instructions_only");
    assert!(!fixture_needs_top_up(&decision));
}

#[test]
fn layout_change_cannot_use_instruction_fallback() {
    let candidate = state(ChangeKind::Layout);
    let pairs = (0..11)
        .map(|_| Pair {
            clean: false,
            cycle_percent: Some(4.0),
            instruction_percent: Some(0.05),
            rss_percent: Some(0.1),
        })
        .collect::<Vec<_>>();
    let decision = decide_fixture(&candidate, &pairs);
    assert_eq!(decision.classification, "inconclusive");
    assert!(fixture_needs_top_up(&decision));
}

#[test]
fn clean_pairs_drive_cycle_intervals_and_noisy_pairs_do_not() {
    let candidate = state(ChangeKind::Layout);
    let mut pairs = (0..7)
        .map(|_| Pair {
            clean: true,
            cycle_percent: Some(-1.0),
            instruction_percent: Some(-1.0),
            rss_percent: Some(0.1),
        })
        .collect::<Vec<_>>();
    pairs.push(Pair {
        clean: false,
        cycle_percent: Some(50.0),
        instruction_percent: Some(50.0),
        rss_percent: Some(50.0),
    });
    let decision = decide_fixture(&candidate, &pairs);
    assert_eq!(decision.cycles.samples, 7);
    assert_eq!(decision.classification, "cycles");
}

#[test]
fn bootstrap_is_deterministic_and_brackets_a_constant_delta() {
    let values = [-1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0];
    assert_eq!(bootstrap_interval(&values), Some([-1.0, -1.0]));
}
