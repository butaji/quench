use super::{Suite, fixture_selection_is_valid};

#[test]
fn jetstream_subset_accepts_only_unique_pinned_lane_fixtures() {
    let selected = [
        "HashSet-wasm",
        "gcc-loops-wasm",
        "quicksort-wasm",
        "tsf-wasm",
        "zlib-wasm",
    ]
    .map(|name| Suite::JetStream3.fixture(name))
    .to_vec();
    assert!(fixture_selection_is_valid(Suite::JetStream3, &selected));

    let unknown = [Suite::JetStream3.fixture("unknown-wasm")];
    assert!(!fixture_selection_is_valid(Suite::JetStream3, &unknown));
    let duplicate = [
        Suite::JetStream3.fixture("zlib-wasm"),
        Suite::JetStream3.fixture("zlib-wasm"),
    ];
    assert!(!fixture_selection_is_valid(Suite::JetStream3, &duplicate));
}

#[test]
fn v8_qualification_still_requires_the_complete_fixture_set() {
    let all = Suite::V8V7.fixtures();
    assert!(fixture_selection_is_valid(Suite::V8V7, &all));
    assert!(!fixture_selection_is_valid(Suite::V8V7, &all[..1]));
}
