//! Reading the inputs of the suite-budgets steps: a finished sweep's files, the comparators' runs, and the
//! debt list, each checked into the typed form the judge takes.

use super::*;

/// The lines of a sweep file, which must end in `DONE`: a sweep still running is not judged.
pub(super) fn finished<'a>(text: &'a str, file: &str) -> Result<Vec<&'a str>, String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    match lines.split_last() {
        Some((last, body)) if *last == DONE => Ok(body.to_vec()),
        _ => Err(format!(
            "{file} is not finished: its last line is not {DONE}"
        )),
    }
}

pub(super) fn fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

/// A score as a sweep writes it: `FAIL` is `None`.
pub(super) fn score_of(text: &str, what: &str) -> Result<Option<f64>, String> {
    if text == FAIL {
        return Ok(None);
    }
    text.parse()
        .map(Some)
        .map_err(|_| format!("{what}: `{text}` is not a score or {FAIL}"))
}

/// An RSS in KB as a run prints it: `?` is `None`.
pub(super) fn rss_of(text: &str, what: &str) -> Result<Option<f64>, String> {
    if text == UNMEASURED {
        return Ok(None);
    }
    text.parse()
        .map(Some)
        .map_err(|_| format!("{what}: `{text}` is not an RSS in KB or {UNMEASURED}"))
}

pub(super) fn parse_sweep_scores(text: &str) -> Result<Scores, String> {
    let mut scores = BTreeMap::new();
    for line in finished(text, "score.txt")? {
        let what = format!("score.txt: `{line}`");
        let [mode, bench, score, rss] = fields(line)[..] else {
            return Err(format!(
                "{what} is not `<mode> <test> <score|FAIL> <peak_rss_kb>`"
            ));
        };
        if !MODES.contains(&mode) {
            return Err(format!("{what}: unknown mode `{mode}`"));
        }
        let run = Run {
            score: score_of(score, &what)?,
            rss: rss_of(rss, &what)?,
        };
        if scores
            .insert((mode.to_owned(), bench.to_owned()), run)
            .is_some()
        {
            return Err(format!("score.txt: `{mode} {bench}` is listed twice"));
        }
    }
    Ok(scores)
}

/// `ir.txt`: `<test> <instructions>`, where the count is empty when callgrind printed none.
pub(super) fn parse_ir(text: &str) -> Result<IrCounts, String> {
    let mut ir = BTreeMap::new();
    for line in finished(text, "ir.txt")? {
        let (bench, count): (&str, Option<f64>) = match fields(line)[..] {
            [bench] => (bench, None),
            [bench, count] => (bench, count.parse::<f64>().ok()),
            _ => return Err(format!("ir.txt: `{line}` is not `<test> <instructions>`")),
        };
        if ir.insert(bench.to_owned(), count).is_some() {
            return Err(format!("ir.txt: `{bench}` is listed twice"));
        }
    }
    Ok(ir)
}

pub(super) fn parse_comparators(text: &str) -> Result<Comparators, String> {
    let mut runs = BTreeMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != DONE)
    {
        let what = format!("comparators: `{line}`");
        let [engine, bench, score, rss] = fields(line)[..] else {
            return Err(format!(
                "{what} is not `<engine> <test> <score|FAIL> <peak_rss_kb>`"
            ));
        };
        if !ENGINES.contains(&engine) {
            return Err(format!("{what}: unknown engine `{engine}`"));
        }
        let run = Run {
            score: score_of(score, &what)?,
            rss: rss_of(rss, &what)?,
        };
        if runs
            .insert((engine.to_owned(), bench.to_owned()), run)
            .is_some()
        {
            return Err(format!("comparators: `{engine} {bench}` is listed twice"));
        }
    }
    Ok(runs)
}

pub(super) fn parse_debt(suite: &Suite, text: &str) -> Result<Debt, String> {
    let debt_file = suite.debt;
    let mut debt = Debt::default();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        match fields(line)[..] {
            ["ir", bench, ceiling] => {
                let value: f64 = ceiling
                    .parse()
                    .map_err(|_| format!("{debt_file}: `{line}`: the ceiling is not a number"))?;
                if debt.ceilings.insert(bench.to_owned(), value).is_some() {
                    return Err(format!("{debt_file}: `ir {bench}` is listed twice"));
                }
            }
            [bench, mode, metric, value] => {
                insert_miss(&mut debt, debt_file, line, (bench, mode, metric, value))?;
            }
            _ => {
                return Err(format!(
                    "{debt_file}: `{line}` is not `<bench> <mode> <score|rss> <value>` or `ir <bench> <ceiling>`"
                ));
            }
        }
    }
    Ok(debt)
}

/// Records one `<bench> <mode> <score|rss> <value>` line of the debt list, refusing a bad metric,
/// mode or value and a repeated entry.
fn insert_miss(
    debt: &mut Debt,
    debt_file: &str,
    line: &str,
    (bench, mode, metric, value): (&str, &str, &str, &str),
) -> Result<(), String> {
    let Some(metric) = Metric::parse(metric) else {
        return Err(format!(
            "{debt_file}: `{line}`: the metric is not score or rss"
        ));
    };
    if !MODES.contains(&mode) {
        return Err(format!("{debt_file}: `{line}`: unknown mode `{mode}`"));
    }
    let value: f64 = value
        .parse()
        .map_err(|_| format!("{debt_file}: `{line}`: the value is not a number"))?;
    if debt
        .misses
        .insert((bench.to_owned(), mode.to_owned(), metric), value)
        .is_some()
    {
        return Err(format!(
            "{debt_file}: `{bench} {mode} {}` is listed twice",
            metric.name()
        ));
    }
    Ok(())
}

pub(super) fn render_debt(header: &str, debt: &Debt) -> String {
    let misses: String = debt
        .misses
        .iter()
        .map(|((bench, mode, metric), value)| format!("{bench} {mode} {} {value}\n", metric.name()))
        .collect();
    let ceilings: String = debt
        .ceilings
        .iter()
        .map(|(bench, ceiling)| format!("ir {bench} {ceiling}\n"))
        .collect();
    format!("{header}{misses}{ceilings}")
}

pub(super) fn header(text: &str) -> String {
    text.lines()
        .take_while(|line| line.starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect()
}
