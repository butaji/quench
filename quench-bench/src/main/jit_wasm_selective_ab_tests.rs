use super::{
    JitMode, SELECTIVE_HANDOFF_CONFIG, Suite, jit_wasm_selective_ab_error, parse_options_from,
    quench_selective_ab_pair,
};

fn gcc_selective_options() -> super::Options {
    parse_options_from(
        [
            "gcc-loops-wasm",
            "--suite",
            "jetstream3",
            "--jit-wasm-selective-ab",
            "--runs",
            "3",
        ]
        .map(str::to_string),
    )
}

#[test]
fn diagnostic_mode_is_pinned_to_gcc_and_allows_three_rounds() {
    let options = gcc_selective_options();
    assert_eq!(options.suite, Suite::JetStream3);
    assert_eq!(options.jit_mode, JitMode::Jit);
    assert!(options.jit_wasm_selective_ab);
    assert_eq!(options.rounds, 3);
    assert_eq!(options.fixture.as_deref(), Some("gcc-loops-wasm"));
    assert!(jit_wasm_selective_ab_error(&options).is_none());

    let mut wrong_fixture = options;
    wrong_fixture.fixture = Some("quicksort-wasm".into());
    assert!(jit_wasm_selective_ab_error(&wrong_fixture).is_some());

    let mut too_few_rounds = gcc_selective_options();
    too_few_rounds.rounds = 2;
    assert!(jit_wasm_selective_ab_error(&too_few_rounds).is_some());

    let mut no_jit = gcc_selective_options();
    no_jit.jit_mode = JitMode::NoJit;
    assert!(jit_wasm_selective_ab_error(&no_jit).is_some());
}

#[test]
fn quench_arms_share_binary_and_differ_only_by_selective_handoff_switch() {
    let mut options = gcc_selective_options();
    options.quench = std::env::current_exe().expect("test executable path");
    let [selective_off, selective_on] = quench_selective_ab_pair(&options);

    assert_eq!(selective_off.name, "quench_selective_handoff_off");
    assert_eq!(selective_on.name, "quench_selective_handoff_on");
    assert_eq!(selective_off.argv, Vec::<String>::new());
    assert_eq!(selective_on.argv, selective_off.argv);
    assert_eq!(selective_off.executable, selective_on.executable);
    assert_eq!(
        selective_off.executable_sha256,
        selective_on.executable_sha256
    );
    let mut off_environment = selective_off.env.clone();
    let mut on_environment = selective_on.env.clone();
    assert_eq!(
        off_environment
            .remove(SELECTIVE_HANDOFF_CONFIG.switch_env)
            .as_deref(),
        Some(SELECTIVE_HANDOFF_CONFIG.off_value)
    );
    assert_eq!(
        on_environment
            .remove(SELECTIVE_HANDOFF_CONFIG.switch_env)
            .as_deref(),
        Some(SELECTIVE_HANDOFF_CONFIG.on_value)
    );
    assert_eq!(off_environment, on_environment);
    assert!(
        selective_off
            .jit_proof
            .contains("selective CallKnown handoff A/B arm")
    );
    assert!(selective_on.jit_proof.contains("not for qualification"));
}
