use super::*;

fn outcome(code: i32, stdout: &str) -> Outcome {
    Outcome {
        code: Some(code),
        stdout: stdout.into(),
        stderr: String::new(),
        declared_refusal: false,
        engaged: None,
    }
}

fn leg(label: &str, outcome: Outcome) -> Run {
    Run {
        label: label.into(),
        checked: true,
        outcome,
    }
}

#[test]
fn modes_agree_on_exit_and_stdout_only() {
    let reference = outcome(0, "digest 5\n");
    assert!(
        Outcome {
            stderr: "noise".into(),
            engaged: Some(false),
            ..outcome(0, "digest 5\n")
        }
        .agrees_with(&reference)
    );
    assert!(!outcome(0, "digest 6\n").agrees_with(&reference));
    assert!(!outcome(1, "digest 5\n").agrees_with(&reference));
}

#[test]
fn the_reference_mode_is_first() {
    assert_eq!(MODES[0].0, REFERENCE);
}

#[test]
fn own_flags_parse() {
    let args = [FLAG, "--seed", "9", "--count", "3", "--quench", "bin"].map(String::from);
    let config = parse(&args);
    assert_eq!(
        (config.seed, config.count, config.quench),
        (9, 3, PathBuf::from("bin"))
    );
}

#[test]
fn fixtures_flag_parses() {
    let args = [FLAG, "--quench", "bin", "--fixtures", "d"].map(String::from);
    assert_eq!(parse(&args).fixtures, Some(PathBuf::from("d")));
}

#[test]
fn stress_flags_parse() {
    let args = [
        FLAG,
        "--quench",
        "bin",
        "--stress-bin",
        "x",
        "--force-guards",
        "3",
    ]
    .map(String::from);
    let config = parse(&args);
    assert_eq!(
        (config.stress_bin, config.force_guards),
        (Some(PathBuf::from("x")), 3)
    );
}

#[test]
fn tier_events_line_reports_engagement() {
    let line = |entered: u32| {
        format!(
            "noise\nQUENCH_TIER_EVENTS {{\"entered\":{entered},\"osr_entered\":0,\"osr_left\":0}}\n"
        )
    };
    assert_eq!(parse_engaged(&line(0)), Some(false));
    assert_eq!(parse_engaged(&line(2)), Some(true));
    assert_eq!(parse_engaged("no trace here\n"), None);
}

#[test]
fn mismatching_modes_are_named() {
    let runs = vec![
        leg(REFERENCE, outcome(0, "a")),
        leg("b-jit", outcome(0, "b")),
        leg("default", outcome(0, "a")),
    ];
    assert_eq!(mismatches(&runs), ["b-jit"]);
}

#[test]
fn engagement_covers_every_vm_in_one_process() {
    let idle = r#"QUENCH_TIER_EVENTS {"entered":0,"osr_entered":0,"osr_left":0}"#;
    let loop_entry = r#"QUENCH_TIER_EVENTS {"entered":0,"osr_entered":292,"osr_left":100}"#;
    let residual = r#"QUENCH_TIER_EVENTS {"residual":1}"#;
    for active in [loop_entry, residual] {
        assert_eq!(parse_engaged(&format!("{idle}\n{active}")), Some(true));
        assert_eq!(parse_engaged(&format!("{active}\n{idle}")), Some(true));
    }
    assert_eq!(parse_engaged(&format!("{idle}\n{idle}")), Some(false));
    assert_eq!(parse_engaged(&format!("diagnostic {residual}")), None);
    assert_eq!(parse_engaged("QUENCH_TIER_EVENTS {}"), None);
}

#[test]
fn only_a_confirmed_standalone_image_counts_as_aot() {
    assert!(aot::standalone(
        br#"{"execution_mode":"residual","engine_linked":false}"#
    ));
    for report in [
        r#"{"execution_mode":"residual","engine_linked":true}"#,
        r#"{"execution_mode":"engine","engine_linked":false}"#,
        r#"{"execution_mode":"residual"}"#,
        r#"{"engine_linked":false}"#,
        "invalid",
    ] {
        assert!(!aot::standalone(report.as_bytes()));
    }
}

#[test]
fn both_fixture_languages_reach_the_same_runner() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tier-fixtures");
    let files = fixture_files(&dir);
    for name in ["store_input.lua", "prototype_capture.js"] {
        assert!(files.contains(&dir.join(name)));
    }
}
