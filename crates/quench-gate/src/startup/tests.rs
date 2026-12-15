use super::*;

fn rows(entries: &[(&str, &str, &str, u64)]) -> Ceilings {
    entries
        .iter()
        .map(|&(case, mode, metric, value)| (key(case, mode, metric), value))
        .collect()
}

#[test]
fn v8_fixtures_are_what_run_js_loads_after_base() {
    assert_eq!(
        v8_fixtures("// x\nload('base.js');\nload('richards.js');\nload('earley-boyer.js');\n"),
        ["richards", "earley-boyer"]
    );
}

#[test]
fn executed_functions_are_those_with_instructions() {
    let text = "events: Ir\nfl=a.rs\nfn=_RNv1\n3 0\nfn=_RNv2\n4 0\n5 7\nfn=_RNv3\n1 0\n";
    assert_eq!(
        executed_functions(text).into_iter().collect::<Vec<_>>(),
        ["_RNv2"]
    );
}

#[test]
fn budget_rows_parse_and_render_back() {
    let text = "# header line\n\nempty --no-jit rss_kb 1000\nhello --b-jit rss_kb 2048\n";
    let parsed = parse_budgets(text).unwrap();
    assert_eq!(
        parsed,
        rows(&[
            ("empty", "--no-jit", "rss_kb", 1000),
            ("hello", "--b-jit", "rss_kb", 2048)
        ])
    );
    assert_eq!(
        render(&header(text), &parsed),
        "# header line\nempty --no-jit rss_kb 1000\nhello --b-jit rss_kb 2048\n"
    );
}

#[test]
fn malformed_budget_rows_are_errors() {
    assert!(parse_budgets("empty --no-jit rss_kb\n").is_err());
    assert!(parse_budgets("empty --no-jit rss_kb many\n").is_err());
    assert!(parse_budgets("empty --no-jit rss_kb 1\nempty --no-jit rss_kb 2\n").is_err());
}

#[test]
fn the_judge_draws_its_bands_exactly() {
    assert_eq!(judge(1000, None), Judgement::Unrecorded);
    assert_eq!(judge(1000, Some(1000)), Judgement::Within);
    assert_eq!(judge(1020, Some(1000)), Judgement::Within);
    assert_eq!(judge(1021, Some(1000)), Judgement::Over);
    assert_eq!(judge(900, Some(1000)), Judgement::Within);
    assert_eq!(judge(899, Some(1000)), Judgement::Under);
}

#[test]
fn a_run_without_debt_write_fails_on_slack_and_on_missing_rows() {
    let measured = rows(&[
        ("empty", "--no-jit", "rss_kb", 850),
        ("hello", "--no-jit", "rss_kb", 5),
    ]);
    let ceilings = rows(&[
        ("empty", "--no-jit", "rss_kb", 1000),
        ("gone", "--no-jit", "rss_kb", 7),
    ]);
    let settled = settle(&measured, &ceilings, LedgerMode::Hold);
    assert_eq!(settled.failures.len(), 3);
    assert!(settled.failures.iter().any(
        |line| line.contains("empty --no-jit ir") && line.contains("lower the ceiling to 850")
    ));
    assert!(
        settled
            .failures
            .iter()
            .any(|line| line.contains("hello --no-jit ir") && line.contains("no ceiling"))
    );
    assert!(
        settled
            .failures
            .iter()
            .any(|line| line.contains("gone --no-jit ir") && line.contains("remove it"))
    );
}

#[test]
fn debt_write_only_lowers_ceilings_and_fails_only_when_over() {
    let measured = rows(&[
        ("empty", "--no-jit", "rss_kb", 900),
        ("hello", "--no-jit", "rss_kb", 1010),
        ("v8-richards", "--no-jit", "rss_kb", 5),
    ]);
    let ceilings = rows(&[
        ("empty", "--no-jit", "rss_kb", 1000),
        ("hello", "--no-jit", "rss_kb", 1000),
        ("gone", "--no-jit", "rss_kb", 7),
    ]);
    let settled = settle(&measured, &ceilings, LedgerMode::Record);
    assert!(settled.failures.is_empty());
    assert_eq!(
        settled.next,
        rows(&[
            ("empty", "--no-jit", "rss_kb", 900),
            ("hello", "--no-jit", "rss_kb", 1000),
            ("v8-richards", "--no-jit", "rss_kb", 5)
        ])
    );

    let over = rows(&[("hello", "--no-jit", "rss_kb", 1100)]);
    let settled = settle(&over, &ceilings, LedgerMode::Record);
    assert_eq!(settled.failures.len(), 1);
    assert_eq!(settled.next[&key("hello", "--no-jit", "rss_kb")], 1000);
}
