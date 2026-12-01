use super::{
    JitMode, Options, Suite, jit_wasm_root_first_error, jit_wasm_root_only_error,
    jit_wasm_selective_error, parse_options_from, quench_engine, QUENCH_DEV,
};

#[test]
fn root_only_cli_switch_parses_with_its_required_root_configuration() {
    let options = parse_options_from(
        [
            "--fixtures",
            "HashSet-wasm",
            "--suite",
            "jetstream3",
            "--jit-wasm-root",
            "19",
            "--jit-wasm-root-only",
        ]
        .map(str::to_string),
    );

    assert_eq!(options.suite, Suite::JetStream3);
    assert_eq!(options.jit_mode, JitMode::Jit);
    assert_eq!(options.jit_wasm_root, Some(19));
    assert!(options.jit_wasm_root_only);
}

#[test]
fn root_first_cli_switch_parses_with_distinct_tiered_mode() {
    let options = parse_options_from(
        [
            "--fixtures",
            "gcc-loops-wasm",
            "--suite",
            "jetstream3",
            "--jit-wasm-root",
            "19",
            "--jit-wasm-root-first",
        ]
        .map(str::to_string),
    );

    assert_eq!(options.suite, Suite::JetStream3);
    assert_eq!(options.jit_mode, JitMode::Jit);
    assert_eq!(options.jit_wasm_root, Some(19));
    assert!(options.jit_wasm_root_first);
    assert!(!options.jit_wasm_root_only);
}

#[test]
fn root_only_requires_the_jetstream_jit_root_configuration() {
    assert!(
        jit_wasm_root_only_error(Suite::JetStream3, JitMode::Jit, Some(19), true).is_none()
    );
    assert!(jit_wasm_root_only_error(Suite::JetStream3, JitMode::Jit, None, true).is_some());
    assert!(jit_wasm_root_only_error(Suite::V8V7, JitMode::Jit, Some(19), true).is_some());
    assert!(
        jit_wasm_root_only_error(Suite::JetStream3, JitMode::NoJit, Some(19), true).is_some()
    );
    assert!(
        jit_wasm_root_only_error(Suite::JetStream3, JitMode::Jit, Some(19), false).is_none()
    );
}

#[test]
fn root_first_requires_a_root_and_is_mutually_exclusive_with_strict_root_only() {
    assert!(
        jit_wasm_root_first_error(Suite::JetStream3, JitMode::Jit, Some(19), true, false)
            .is_none()
    );
    assert!(
        jit_wasm_root_first_error(Suite::JetStream3, JitMode::Jit, None, true, false).is_some()
    );
    assert!(
        jit_wasm_root_first_error(Suite::V8V7, JitMode::Jit, Some(19), true, false).is_some()
    );
    assert!(
        jit_wasm_root_first_error(Suite::JetStream3, JitMode::NoJit, Some(19), true, false)
            .is_some()
    );
    assert!(
        jit_wasm_root_first_error(Suite::JetStream3, JitMode::Jit, Some(19), true, true)
            .is_some()
    );
}

#[test]
fn selective_and_root_only_modes_cannot_be_combined() {
    assert!(
        jit_wasm_selective_error(Suite::JetStream3, JitMode::Jit, Some(19), true, true)
            .is_some()
    );
    assert!(
        jit_wasm_selective_error(Suite::JetStream3, JitMode::Jit, None, false, true).is_none()
    );
}

#[test]
fn root_only_is_injected_and_recorded_as_experimental_provenance() {
    let executable = std::env::current_exe().expect("test executable path");
    let options = Options {
        suite: Suite::JetStream3,
        jit_mode: JitMode::Jit,
        jit_diagnostics: false,
        jit_wasm_root: Some(19),
        jit_wasm_root_only: true,
        jit_wasm_root_first: false,
        jit_wasm_selective: false,
        jit_wasm_selective_ab: false,
        fixture: None,
        fixtures: Some(vec!["HashSet-wasm".into()]),
        all: false,
        preflight_only: false,
        node: executable.clone(),
        bun: executable.clone(),
        qjs: executable.clone(),
        quench: executable,
        quench_peer: None,
        rounds: 1,
        fixed_work: false,
        timeout_ms: 1000,
        output: None,
        checkpoint: None,
        resume: None,
    };
    let engine = quench_engine(&options);

    assert!(engine.env.get(QUENCH_DEV).is_some_and(|dev| dev.split(',').any(|name| name == "wasm-root-only")));
    assert!(engine.jit_proof.contains("single-root compilation"));
    assert!(engine.jit_proof.contains("not qualification mode"));
}

#[test]
fn root_first_is_injected_and_reported_as_tiered_experimental_mode() {
    let executable = std::env::current_exe().expect("test executable path");
    let options = Options {
        suite: Suite::JetStream3,
        jit_mode: JitMode::Jit,
        jit_diagnostics: false,
        jit_wasm_root: Some(19),
        jit_wasm_root_only: false,
        jit_wasm_root_first: true,
        jit_wasm_selective: false,
        jit_wasm_selective_ab: false,
        fixture: None,
        fixtures: Some(vec!["gcc-loops-wasm".into()]),
        all: false,
        preflight_only: false,
        node: executable.clone(),
        bun: executable.clone(),
        qjs: executable.clone(),
        quench: executable,
        quench_peer: None,
        rounds: 1,
        fixed_work: false,
        timeout_ms: 1000,
        output: None,
        checkpoint: None,
        resume: None,
    };
    let engine = quench_engine(&options);

    assert!(engine.env.get(QUENCH_DEV).is_some_and(|dev| dev.split(',').any(|name| name == "wasm-root-first")));
    assert!(engine.jit_proof.contains("root-first tiering"));
    assert!(engine.jit_proof.contains("promotes hot fallback callees"));
    assert!(engine.jit_proof.contains("not qualification mode"));
}
