use super::*;

#[test]
fn directions_decide_regression() {
    assert!(regressed(Direction::Up, 3, 2));
    assert!(!regressed(Direction::Up, 3, 4));
    assert!(regressed(Direction::Down, 3, 4));
    assert!(!regressed(Direction::Down, 3, 3));
    assert!(!regressed(Direction::Informational, 3, 9));
}

#[test]
fn baseline_round_trips_and_names_the_metric() {
    let recorded = parse_baseline("frame_structs 2\nopcodes 10\n");
    let measured = [(
        &METRICS[4],
        Measurement {
            total: 3,
            files: BTreeMap::new(),
        },
    )];
    let failures = regressions(&recorded, &measured);
    assert_eq!(failures.len(), 1);
    assert!(failures[0].contains("frame_structs"));
    assert_eq!(
        parse_baseline(&render_baseline(&measured)).get("frame_structs"),
        Some(&3)
    );
}

#[test]
fn json_nests_per_file_counts_of_multi_file_metrics() {
    let files = BTreeMap::from([("a.rs".to_string(), 2)]);
    let found = Measurement { total: 2, files };
    assert_eq!(
        json_value(&METRICS[3], &found),
        r#"{"total":2,"files":{"a.rs":2}}"#
    );
    assert_eq!(json_value(&METRICS[0], &found), "2");
}
