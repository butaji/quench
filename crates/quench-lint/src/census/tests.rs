use super::*;

fn metric(name: &str) -> &'static Metric {
    METRICS
        .iter()
        .find(|metric| metric.name == name)
        .expect("census metric by name")
}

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
        metric("frame_structs"),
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
        json_value(metric("tier_opcode_arms"), &found),
        r#"{"total":2,"files":{"a.rs":2}}"#
    );
    assert_eq!(json_value(metric("opcodes"), &found), "2");
}

#[test]
fn a_fall_to_zero_fails_as_a_blind_scanner() {
    let recorded = parse_baseline("frame_structs 4\n");
    let measured = [(
        metric("frame_structs"),
        Measurement {
            total: 0,
            files: BTreeMap::new(),
        },
    )];
    let failures = regressions(&recorded, &measured);
    assert_eq!(failures.len(), 1);
    assert!(failures[0].contains("fell to 0"));
}

#[test]
fn json_totals_read_back_both_shapes() {
    let found = |total| Measurement {
        total,
        files: BTreeMap::from([("a.rs".to_string(), total)]),
    };
    let measured = [
        (metric("opcodes"), found(290)),
        (metric("frame_structs"), found(13)),
    ];
    let totals = parse_json_totals(&render_json(&measured));
    assert_eq!(totals.get("opcodes"), Some(&290));
    assert_eq!(totals.get("frame_structs"), Some(&13));
}

#[test]
fn gaps_name_the_record_without_failing_against_the_tip() {
    let recorded = parse_baseline("frame_structs 8\n");
    let tip = parse_baseline("frame_structs 13\n");
    let measured = [(
        metric("frame_structs"),
        Measurement {
            total: 13,
            files: BTreeMap::new(),
        },
    )];
    assert_eq!(gaps(&recorded, &measured), ["census GAP: frame_structs 13 (record 8)"]);
    assert!(regressions(&tip, &measured).is_empty());
}
