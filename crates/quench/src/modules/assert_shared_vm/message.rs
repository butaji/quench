//! Assertion messages: inspected values, the operators' readable lines, and the line diffs
//! of `createErrDiff` and `printMyersDiff`.
use super::is_object_like;
use crate::modules::console_format_shared_vm::{self as format, Layout, Options};
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError, ValueType};

/// `getSimpleDiff`'s bound on the inspected values' combined length.
const MAX_SHORT_LENGTH: usize = 12;
/// A `notStrictEqual` value inspected longer than this goes on its own line.
const MAX_INLINE_UNEQUAL: usize = 5;
/// The loose messages truncate each inspected value to this length, with `...`.
const MAX_LOOSE_LENGTH: usize = 512;
const MAX_LOOSE_SAME_LENGTH: usize = 1024;
const TRUNCATION: &str = "...";
const DIFF_HEADER: &str = "+ actual - expected";
/// `inspectValue`'s depth.
const INSPECT_DEPTH: f64 = 1000.0;
const SKIPPED_HEADER: &str = "\n... Skipped lines";
/// `printMyersDiff`'s run of common lines written before the rest collapse.
const COMMON_LINES_SHOWN: usize = 5;
/// A common run longer than `COMMON_LINES_SHOWN` by at most this many lines is shown whole.
const MAX_SHOWN_HIDDEN: usize = 2;
/// The two quote marks `inspect` puts around a string.
const QUOTE_MARKS: usize = 2;

/// `kReadableOperator`.
const READABLE: [(&str, &str); 11] = [
    (
        "deepStrictEqual",
        "Expected values to be strictly deep-equal:",
    ),
    (
        "partialDeepStrictEqual",
        "Expected values to be partially and strictly deep-equal:",
    ),
    ("strictEqual", "Expected values to be strictly equal:"),
    (
        "strictEqualObject",
        "Expected \"actual\" to be reference-equal to \"expected\":",
    ),
    ("deepEqual", "Expected values to be loosely deep-equal:"),
    (
        "notDeepStrictEqual",
        "Expected \"actual\" not to be strictly deep-equal to:",
    ),
    (
        "notStrictEqual",
        "Expected \"actual\" to be strictly unequal to:",
    ),
    (
        "notStrictEqualObject",
        "Expected \"actual\" not to be reference-equal to \"expected\":",
    ),
    (
        "notDeepEqual",
        "Expected \"actual\" not to be loosely deep-equal to:",
    ),
    (
        "notIdentical",
        "Values have same structure but are not reference-equal:",
    ),
    (
        "notDeepEqualUnequal",
        "Expected values not to be loosely deep-equal:",
    ),
];

/// A diff line: common, only in the actual value, only in the expected one.
enum DiffLine<'a> {
    Common(&'a str),
    Actual(&'a str),
    Expected(&'a str),
}

fn readable(operator: &str) -> Option<&'static str> {
    READABLE
        .iter()
        .find(|(name, _)| *name == operator)
        .map(|&(_, text)| text)
}

/// `inspectValue`: every container one entry per line, keys sorted, no custom inspection.
fn inspect_value(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let options = Options {
        depth: Some(INSPECT_DEPTH),
        max_array_length: usize::MAX,
        layout: Layout::Expanded,
        custom_inspect: false,
        show_hidden: false,
        sorted: true,
    };
    format::inspect(c, value, options)
}

/// The generated message of `operator`'s failure, or `custom`'s with the diff.
pub(super) fn generated_message(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    operator: &str,
    custom: Option<String>,
) -> Result<String, RootedError> {
    match operator {
        "deepStrictEqual" | "strictEqual" | "partialDeepStrictEqual" => {
            difference(c, actual, expected, operator, custom)
        }
        "notDeepStrictEqual" | "notStrictEqual" => unequal_message(c, actual, operator),
        _ => loose_message(c, actual, expected, operator),
    }
}

/// `notDeepStrictEqual`/`notStrictEqual`: the readable line over the inspected actual value.
fn unequal_message(
    c: &mut Context<'_>,
    actual: RootId,
    operator: &str,
) -> Result<String, RootedError> {
    let base = if operator == "notStrictEqual" && is_object_like(c, actual) {
        "notStrictEqualObject"
    } else {
        operator
    };
    let base = readable(base).unwrap_or_default();
    let inspected = inspect_value(c, actual)?;
    Ok(match inspected.lines().count() {
        0 | 1 => format!(
            "{base}{}{inspected}",
            if inspected.len() > MAX_INLINE_UNEQUAL {
                "\n\n"
            } else {
                " "
            }
        ),
        _ => format!("{base}\n\n{inspected}\n"),
    })
}

/// The loose operators' messages: the inspected values, truncated, with the operator's
/// relation between them.
fn loose_message(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    operator: &str,
) -> Result<String, RootedError> {
    let mut actual_text = inspect_value(c, actual)?;
    let mut expected_text = inspect_value(c, expected)?;
    let known = readable(operator);
    if operator == "notDeepEqual" && actual_text == expected_text {
        let mut text = format!("{}\n\n{actual_text}", known.unwrap_or_default());
        truncate(&mut text, MAX_LOOSE_SAME_LENGTH);
        return Ok(text);
    }
    truncate(&mut actual_text, MAX_LOOSE_LENGTH);
    truncate(&mut expected_text, MAX_LOOSE_LENGTH);
    if operator == "deepEqual" {
        actual_text = format!(
            "{}\n\n{actual_text}\n\nshould loosely deep-equal\n\n",
            known.unwrap_or_default()
        );
    } else if let Some(unequal) = readable(&format!("{operator}Unequal")) {
        actual_text = format!("{unequal}\n\n{actual_text}\n\nshould not loosely deep-equal\n\n");
    } else {
        expected_text = format!(" {operator} {expected_text}");
    }
    Ok(format!("{actual_text}{expected_text}"))
}

fn truncate(text: &mut String, limit: usize) {
    if text.len() > limit {
        let cut = (0..=limit - TRUNCATION.len())
            .rev()
            .find(|&index| text.is_char_boundary(index))
            .unwrap_or_default();
        text.truncate(cut);
        text.push_str(TRUNCATION);
    }
}

/// `createErrDiff`: a short `actual !== expected` line, or the line diff of the inspected
/// values under a `+ actual - expected` header.
fn difference(
    c: &mut Context<'_>,
    actual: RootId,
    expected: RootId,
    operator: &str,
    custom: Option<String>,
) -> Result<String, RootedError> {
    let operator =
        if operator == "strictEqual" && is_object_like(c, actual) && is_object_like(c, expected) {
            "strictEqualObject"
        } else {
            operator
        };
    let actual_text = inspect_value(c, actual)?;
    let expected_text = inspect_value(c, expected)?;
    let head = custom.unwrap_or_else(|| readable(operator).unwrap_or_default().to_owned());
    if actual_text == expected_text {
        let head = readable("notIdentical").unwrap_or_default();
        return Ok(format!("{head}\n\n{actual_text}\n"));
    }
    Ok(mismatch_difference(
        c,
        (actual, expected),
        &head,
        (actual_text.as_str(), expected_text.as_str()),
    ))
}

/// The difference of two inspected values that differ: the one-line form when both are short
/// scalars, else the line diff.
fn mismatch_difference(
    c: &mut Context<'_>,
    (actual, expected): (RootId, RootId),
    head: &str,
    (actual_text, expected_text): (&str, &str),
) -> String {
    let actual_lines = actual_text.split('\n').collect::<Vec<_>>();
    let expected_lines = expected_text.split('\n').collect::<Vec<_>>();
    let simple = actual_lines.len() == 1
        && expected_lines.len() == 1
        && (!is_object_like(c, actual) || !is_object_like(c, expected));
    if simple {
        return single_line_difference(c, (actual, expected), head, (actual_text, expected_text));
    }
    // Object lines that differ only by a trailing comma are the same entry.
    let comma_blind = is_object_like(c, actual);
    let (lines, skipped) = print_diff(&line_diff(&actual_lines, &expected_lines, comma_blind));
    let skipped = if skipped { SKIPPED_HEADER } else { "" };
    format!("{head}\n{DIFF_HEADER}{skipped}\n\n{lines}\n")
}

/// The one-line form of a difference: `actual !== expected` when short, else both under the
/// diff header.
fn single_line_difference(
    c: &mut Context<'_>,
    (actual, expected): (RootId, RootId),
    head: &str,
    (actual_text, expected_text): (&str, &str),
) -> String {
    let mut length = actual_text.len() + expected_text.len();
    for value in [actual, expected] {
        if c.value_type_rooted(value) == Some(ValueType::String) {
            length -= QUOTE_MARKS;
        }
    }
    let both_zero = [actual, expected]
        .iter()
        .all(|&value| c.rooted_value(value).and_then(|value| value.as_number()) == Some(0.0));
    if length <= MAX_SHORT_LENGTH && !both_zero {
        return format!("{head}\n\n{actual_text} !== {expected_text}\n");
    }
    format!("{head}\n{DIFF_HEADER}\n\n+ {actual_text}\n- {expected_text}\n")
}

fn same_line(actual: &str, expected: &str, comma_blind: bool) -> bool {
    actual == expected
        || (comma_blind
            && (actual.strip_suffix(',') == Some(expected)
                || expected.strip_suffix(',') == Some(actual)))
}

/// The longest-common-subsequence lengths of each suffix pair of `actual` and `expected`, as a
/// table with one extra zero row and column.
fn common_lengths(actual: &[&str], expected: &[&str], comma_blind: bool) -> Vec<Vec<usize>> {
    let (rows, columns) = (actual.len(), expected.len());
    let mut common = vec![vec![0_usize; columns + 1]; rows + 1];
    for row in (0..rows).rev() {
        for column in (0..columns).rev() {
            common[row][column] = if same_line(actual[row], expected[column], comma_blind) {
                common[row + 1][column + 1] + 1
            } else {
                common[row + 1][column].max(common[row][column + 1])
            };
        }
    }
    common
}

/// Whether the diff from `(row, column)` takes an actual line rather than an expected one: the
/// actual side has lines left, and the expected side is spent or the table favours it.
fn takes_actual(
    common: &[Vec<usize>],
    (row, column): (usize, usize),
    (rows, columns): (usize, usize),
) -> bool {
    row < rows && (column == columns || common[row + 1][column] >= common[row][column + 1])
}

/// A longest-common-subsequence diff of `actual` against `expected`, actual lines first in
/// a change. A common line differing by a comma is written with it.
fn line_diff<'a>(actual: &[&'a str], expected: &[&'a str], comma_blind: bool) -> Vec<DiffLine<'a>> {
    let (rows, columns) = (actual.len(), expected.len());
    let common = common_lengths(actual, expected, comma_blind);
    let (mut row, mut column) = (0, 0);
    let mut lines = Vec::with_capacity(rows + columns);
    while row < rows || column < columns {
        let matched =
            row < rows && column < columns && same_line(actual[row], expected[column], comma_blind);
        if matched {
            let line = if expected[column].len() > actual[row].len() {
                expected[column]
            } else {
                actual[row]
            };
            lines.push(DiffLine::Common(line));
            row += 1;
            column += 1;
        } else if takes_actual(&common, (row, column), (rows, columns)) {
            lines.push(DiffLine::Actual(actual[row]));
            row += 1;
        } else {
            lines.push(DiffLine::Expected(expected[column]));
            column += 1;
        }
    }
    lines
}

/// `printMyersDiff`: each run of common lines shows its first `COMMON_LINES_SHOWN`. Returns
/// the text and whether lines were skipped.
fn print_diff(lines: &[DiffLine<'_>]) -> (String, bool) {
    let mut output = Vec::new();
    let mut skipped = false;
    let mut run: Vec<&str> = Vec::new();
    for line in lines {
        match line {
            DiffLine::Common(text) => {
                if run.len() < COMMON_LINES_SHOWN {
                    output.push(format!("  {text}"));
                }
                run.push(text);
            }
            DiffLine::Actual(text) | DiffLine::Expected(text) => {
                skipped |= close_run(&run, &mut output);
                run.clear();
                let sign = if matches!(line, DiffLine::Actual(_)) {
                    '+'
                } else {
                    '-'
                };
                output.push(format!("{sign} {text}"));
            }
        }
    }
    (output.join("\n").trim_end().to_owned(), skipped)
}

/// Before a change, a common run longer than `COMMON_LINES_SHOWN` shows the lines just before
/// it, or `...` and its last line. Returns whether lines were skipped.
fn close_run(run: &[&str], output: &mut Vec<String>) -> bool {
    let hidden = run.len().saturating_sub(COMMON_LINES_SHOWN);
    match hidden {
        0 => false,
        1..=MAX_SHOWN_HIDDEN => {
            output.extend(
                run[run.len() - hidden..]
                    .iter()
                    .map(|line| format!("  {line}")),
            );
            false
        }
        _ => {
            output.push(TRUNCATION.to_owned());
            output.push(format!("  {}", run[run.len() - 1]));
            true
        }
    }
}
