use super::*;

fn rows() -> Vec<(String, Twin)> {
    parse_rows(
        "# header\nOperation::GetField field_read\nheap::add_row int_add\nOperation::Move - register copy: none\nOperation::Call call_direct\nnumber::Odd no_c\n",
    )
}

fn map(entries: &[(&str, f64)]) -> BTreeMap<String, f64> {
    entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect()
}

fn c() -> BTreeMap<String, f64> {
    map(&[("field_read", 3.0), ("int_add", 4.0), ("call_direct", 8.0)])
}

#[test]
fn rows_parse_kernels_and_reasons() {
    let rows = rows();
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows[0],
        (
            "Operation::GetField".to_owned(),
            Twin::Kernel("field_read".to_owned())
        )
    );
    assert_eq!(
        rows[2],
        (
            "Operation::Move".to_owned(),
            Twin::None("register copy: none".to_owned())
        )
    );
}

#[test]
fn rows_within_the_bound_pass_and_unmeasured_rows_are_listed() {
    let judgement = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &map(&[("field_read", 15.0), ("int_add", 18.4)]),
        &BTreeMap::new(),
        LedgerMode::Hold,
    );
    assert!(judgement.failures.is_empty(), "{:?}", judgement.failures);
    assert_eq!(judgement.checked.len(), 2);
    let unmeasured: Vec<&str> = judgement
        .unmeasured
        .iter()
        .map(|(row, _)| row.as_str())
        .collect();
    assert_eq!(
        unmeasured,
        ["Operation::Move", "Operation::Call", "number::Odd"]
    );
    assert!(
        judgement.unmeasured[1].1.contains("not measured")
            && judgement.unmeasured[2].1.contains("no C count")
    );
}

#[test]
fn a_new_violation_fails() {
    let judgement = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &map(&[("field_read", 30.0), ("int_add", 9.0)]),
        &BTreeMap::new(),
        LedgerMode::Hold,
    );
    assert_eq!(judgement.failures.len(), 1);
    assert!(
        judgement.failures[0].starts_with("Operation::GetField: 30.0"),
        "{:?}",
        judgement.failures
    );
}

#[test]
fn a_held_row_passes_at_its_allowance_and_fails_past_it() {
    let allowed = map(&[("Operation::GetField", 30.0)]);
    let held = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &map(&[("field_read", 30.2)]),
        &allowed,
        LedgerMode::Hold,
    );
    assert!(
        held.failures.is_empty() && held.shrinks.is_empty(),
        "{held:?}"
    );
    let grown = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &map(&[("field_read", 31.0)]),
        &allowed,
        LedgerMode::Hold,
    );
    assert_eq!(grown.failures.len(), 1);
    assert!(grown.failures[0].contains("past its allowance 30.0"));
    assert_eq!(grown.kept[&"Operation::GetField".to_owned()].0, 30.0);
}

#[test]
fn an_improved_row_prints_shrink_and_write_lowers_it() {
    let allowed = map(&[("Operation::GetField", 30.0), ("heap::add_row", 40.0)]);
    let measured = map(&[("field_read", 20.0), ("int_add", 10.0)]);
    let plain = judge(&rows(), &c(), &BTreeMap::new(), &measured, &allowed, LedgerMode::Hold);
    assert!(plain.failures.is_empty());
    assert_eq!(plain.shrinks.len(), 2);
    assert!(plain.shrinks.iter().all(|line| line.starts_with("shrink ")));
    // Without write the allowance stays as listed.
    assert_eq!(plain.kept[&"Operation::GetField".to_owned()], (30.0, 15.0));
    assert_eq!(plain.kept[&"heap::add_row".to_owned()], (40.0, 18.0));
    let written = judge(&rows(), &c(), &BTreeMap::new(), &measured, &allowed, LedgerMode::Record);
    // GetField is still over its bound (15) and lowered to 20; add_row is within its bound and removed.
    assert_eq!(written.kept.len(), 1);
    assert_eq!(
        written.kept[&"Operation::GetField".to_owned()],
        (20.0, 15.0)
    );
}

#[test]
fn write_seeds_an_empty_allowance_only() {
    let measured = map(&[("field_read", 30.0), ("int_add", 30.0)]);
    let seeded = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &measured,
        &BTreeMap::new(),
        LedgerMode::Record,
    );
    assert!(seeded.failures.is_empty());
    assert_eq!(seeded.kept.len(), 2);
    let not_added = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &measured,
        &map(&[("Operation::GetField", 30.0)]),
        LedgerMode::Record,
    );
    assert_eq!(not_added.failures.len(), 1);
    assert!(not_added.failures[0].starts_with("heap::add_row"));
}

#[test]
fn an_unknown_entry_fails_and_an_unmeasured_entry_is_kept() {
    let allowed = map(&[("Operation::Gone", 50.0), ("Operation::Call", 99.0)]);
    let judgement = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &map(&[("field_read", 1.0)]),
        &allowed,
        LedgerMode::Hold,
    );
    assert_eq!(judgement.failures.len(), 1);
    assert!(judgement.failures[0].starts_with("Operation::Gone: not a staged row"));
    assert_eq!(judgement.kept[&"Operation::Call".to_owned()].0, 99.0);
}

#[test]
fn a_prediction_stands_in_for_an_unmeasured_kernel_only() {
    let predicted = parse_counts(
        "# h\nOperation::GetField 40 int32\nheap::add_row 5 int32\nOperation::Call - unresolved\n",
    );
    assert_eq!(
        predicted,
        map(&[("Operation::GetField", 40.0), ("heap::add_row", 5.0)])
    );
    // GetField's kernel is unmeasured: its prediction is over 15 and fails; add_row's measurement wins.
    let judgement = judge(
        &rows(),
        &c(),
        &predicted,
        &map(&[("int_add", 9.0)]),
        &BTreeMap::new(),
        LedgerMode::Hold,
    );
    assert_eq!(judgement.failures.len(), 1);
    assert!(
        judgement.failures[0].starts_with("Operation::GetField: predicted fast path 40 insns"),
        "{:?}",
        judgement.failures
    );
    let add_row = judgement
        .checked
        .iter()
        .find(|checked| checked.row == "heap::add_row")
        .unwrap();
    assert!(!add_row.predicted && add_row.measured == 9.0);
    listed_rows_are_kept();
    assert!(report(&judgement).starts_with("c-bound: 2 rows checked (1 by static prediction)"));
}

#[test]
fn the_allowance_round_trips() {
    let kept: BTreeMap<String, (f64, f64)> = [("Operation::GetField".to_owned(), (30.0, 15.0))]
        .into_iter()
        .collect();
    let text = render("# h\n", &kept);
    assert_eq!(text, "# h\nOperation::GetField 30.0 15.0\n");
    assert_eq!(parse_counts(&text), map(&[("Operation::GetField", 30.0)]));
}

#[test]
fn the_report_ranks_rows_over_the_bound() {
    let measured = map(&[("field_read", 150.0), ("int_add", 36.0)]);
    let judgement = judge(
        &rows(),
        &c(),
        &BTreeMap::new(),
        &measured,
        &BTreeMap::new(),
        LedgerMode::Hold,
    );
    let report = report(&judgement);
    assert!(report.starts_with("c-bound: 2 rows checked (0 by static prediction), 2 over 3C+6 (default Ir/iter), 3 unmeasured"), "{report}");
    let get_field = report.find("Operation::GetField").unwrap();
    let add_row = report.find("heap::add_row").unwrap();
    assert!(get_field < add_row, "worst first:\n{report}");
    assert!(report.contains("unmeasured Operation::Move: no kernel: register copy: none"));
}

/// The checked-in files parse, every allowance line names a staged row with a kernel and every prediction a staged row.
#[test]
fn the_checked_in_files_agree() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let rows = parse_rows(&fs::read_to_string(format!("{root}/{ROWS}")).unwrap());
    assert!(rows.len() > 100, "{ROWS}: {} rows", rows.len());
    let allowed = parse_counts(&fs::read_to_string(format!("{root}/{ALLOWANCE}")).unwrap());
    for row in allowed.keys() {
        assert!(
            rows.iter()
                .any(|(name, twin)| name == row && matches!(twin, Twin::Kernel(_))),
            "{ALLOWANCE}: {row} is not a row with a kernel"
        );
    }
    let predicted = parse_counts(&fs::read_to_string(format!("{root}/{PREDICTIONS}")).unwrap());
    assert!(!predicted.is_empty(), "{PREDICTIONS} predicts no row");
    for row in predicted.keys() {
        assert!(
            rows.iter().any(|(name, _)| name == row),
            "{PREDICTIONS}: {row} is not a staged row"
        );
    }
}

/// A listed row is kept unjudged, and no prediction writes it.
fn listed_rows_are_kept() {
    let predicted = parse_counts(
        "# h\nOperation::GetField 40 int32\nheap::add_row 5 int32\nOperation::Call - unresolved\n",
    );
    let allowed = map(&[("Operation::GetField", 30.0)]);
    let held = judge(
        &rows(),
        &c(),
        &predicted,
        &map(&[("int_add", 9.0)]),
        &allowed,
        LedgerMode::Record,
    );
    assert!(
        held.failures.is_empty() && held.shrinks.is_empty(),
        "{held:?}"
    );
    assert_eq!(held.kept[&"Operation::GetField".to_owned()], (30.0, 15.0));
}
