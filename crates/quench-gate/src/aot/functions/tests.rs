use super::*;

fn costs(entries: &[(&str, u64)]) -> Costs {
    entries
        .iter()
        .map(|(name, count)| ((*name).to_owned(), Ir(*count)))
        .collect()
}

#[test]
fn the_js_name_is_everything_after_the_index() {
    assert_eq!(
        js_name("quench_residual_function_12_Richards_schedule"),
        Some("Richards_schedule")
    );
    assert_eq!(js_name("quench_residual_function_0_f"), Some("f"));
    assert_eq!(js_name("quench_residual_function_x_f"), None);
    assert_eq!(js_name("quench_residual_function_12_"), None);
    assert_eq!(js_name("malloc"), None);
}

#[test]
fn a_name_pairs_exactly_or_ignoring_case_and_underscores() {
    let c = costs(&[("richards_schedule", 1), ("Other", 2)]);
    assert_eq!(partner("richards_schedule", &c), Some("richards_schedule"));
    assert_eq!(partner("RichardsSchedule", &c), Some("richards_schedule"));
    assert_eq!(partner("Richards_Schedule", &c), Some("richards_schedule"));
    assert_eq!(partner("other", &c), Some("Other"));
    assert_eq!(partner("missing", &c), None);
}

#[test]
fn residuals_are_keyed_by_js_name_and_others_are_dropped() {
    let aot = costs(&[
        ("quench_residual_function_1_f", 10),
        ("quench_residual_function_2_f", 5),
        ("memcpy", 99),
    ]);
    assert_eq!(residuals(&aot), costs(&[("f", 15)]));
}

#[test]
fn paired_rows_rank_by_excess_and_unpaired_by_count() {
    let residuals = costs(&[("a", 100), ("b", 50), ("c", 300), ("d", 40), ("e", 90)]);
    let c = costs(&[("a", 90), ("b", 10), ("c", 200)]);
    let (paired, unpaired) = split(&residuals, &c);
    let order: Vec<&str> = paired.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(order, ["c", "b", "a"]);
    assert_eq!(paired[0].excess(), 100);
    assert_eq!(paired[2].excess(), 10);
    assert_eq!(unpaired, [("e".to_owned(), 90), ("d".to_owned(), 40)]);
}

#[test]
fn the_c_total_counts_each_partner_once() {
    let residuals = costs(&[("f", 10), ("F", 20)]);
    let c = costs(&[("f", 7), ("g", 1)]);
    let (paired, _) = split(&residuals, &c);
    assert_eq!(paired.len(), 2);
    assert_eq!(c_paired_total(&paired, &c), 7);
}

#[test]
fn the_table_lists_rows_then_the_total() {
    let residuals = costs(&[("a", 30), ("b", 4)]);
    let c = costs(&[("a", 10)]);
    let (paired, unpaired) = split(&residuals, &c);
    let lines = render(&paired, &unpaired, &c);
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains("a aot 30 c 10 3.00x excess +20"));
    assert!(lines[1].contains("b aot 4 (no C function)"));
    assert!(lines[2].contains("residual functions 34 Ir vs C paired functions 10 Ir"));
}

#[test]
fn a_zero_c_count_has_no_ratio() {
    assert_eq!(ratio(5, 0), "-");
}
