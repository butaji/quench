//! Regression tests for NODE_OPTIONS and invocation option precedence.

#[test]
fn invocation_overrides_environment_and_keeps_repeated_input_order() {
    let arguments = [
        "--warnings",
        "--conditions=invocation",
        "--report-directory=chosen",
        "--test-random-seed=0",
    ]
    .map(str::to_owned);
    let options = super::CliOptions::parse(
        Some("--no-warnings --conditions=environment"),
        &arguments,
        true,
    )
    .unwrap();
    assert!(options.enabled("--warnings"));
    assert!(options.enabled("--pending-deprecation"));
    assert_eq!(options.string_value("--report-dir"), Some("chosen"));
    assert!(options.was_provided("--test-random-seed"));
    let conditions = options
        .repeated_values()
        .find(|(name, _)| *name == "--conditions")
        .unwrap()
        .1;
    assert_eq!(conditions, ["environment", "invocation"]);
    let names: Vec<_> = options.values().map(|(name, _)| name).collect();
    assert!(names.windows(2).all(|names| names[0] < names[1]));
}

#[test]
fn listed_extra_booleans_keep_precedence_and_public_order() {
    let arguments = ["--no-node-snapshot", "--node-snapshot"].map(str::to_owned);
    let options = super::CliOptions::parse(None, &arguments, false).unwrap();
    assert!(options.enabled("--node-snapshot"));
    let values: Vec<_> = options.values().collect();
    assert!(values.windows(2).all(|values| values[0].0 < values[1].0));
    assert_eq!(
        values
            .iter()
            .filter(|(name, _)| *name == "--node-snapshot")
            .count(),
        1
    );
    assert!(
        super::CliOptions::parse(None, &["--no-conditions".into()], false)
            .unwrap_err()
            .contains("not a boolean option")
    );
}

#[test]
fn node_lists_its_negatable_options() {
    assert!(super::arguments::node_listed_flag("--no-node-snapshot").is_some());
    assert!(super::arguments::node_listed_flag("--experimental-websocket").is_some());
    assert!(super::arguments::node_listed_flag("--no-bogus-flag").is_none());
}
