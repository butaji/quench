//! The spec rendering of a test tree: each test's line with its duration and directive,
//! its children above it, its failure text and its diagnostics.
use super::*;

pub(super) fn spec_test(report: &TestReport, colors: bool, out: &mut String) {
    let palette = palette(colors);
    let indent = SPEC_INDENT.repeat(report.nesting);
    if !report.children.is_empty() {
        out.push_str(&format!("{indent}{ARROW_SYMBOL}{}\n", report.name));
        for child in &report.children {
            spec_test(child, colors, out);
        }
    }
    out.push_str(&spec_line(
        report,
        colors,
        &indent,
        !report.children.is_empty(),
        false,
    ));
    out.push('\n');
    for diagnostic in &report.diagnostics {
        out.push_str(&format!(
            "{}{indent}{INFO_SYMBOL}{diagnostic}{}\n",
            palette.blue, palette.white
        ));
    }
}
/// Node's `formatTestReport`.
pub(super) fn spec_line(
    report: &TestReport,
    colors: bool,
    indent: &str,
    has_children: bool,
    show_error: bool,
) -> String {
    let palette = palette(colors);
    let (color, symbol, title) = spec_head(report, palette);
    let error = spec_error(report, colors, indent, show_error);
    let error = spec_error_below(report, has_children, error);
    format!("{indent}{color}{symbol}{title}{}{error}", palette.white)
}

/// The colour, symbol and title of a spec line: the duration, then the directive.
fn spec_head(report: &TestReport, palette: Palette) -> (&'static str, &'static str, String) {
    let (mut color, mut symbol) = if report.passed {
        (palette.green, PASS_SYMBOL)
    } else {
        (palette.red, FAIL_SYMBOL)
    };
    let mut title = report.name.clone();
    if report.duration_ms != 0.0 {
        title.push_str(&format!(
            " {}({}ms){}",
            palette.gray,
            number(report.duration_ms),
            palette.white
        ));
    }
    match &report.directive {
        Some(Directive::Skip(message)) => {
            title.push_str(&format!(
                " # {}",
                if message.is_empty() { "SKIP" } else { message }
            ));
            color = palette.gray;
            symbol = SKIP_SYMBOL;
        }
        Some(Directive::Todo(message)) => {
            title.push_str(&format!(
                " # {}",
                if message.is_empty() { "TODO" } else { message }
            ));
        }
        None => {}
    }
    (color, symbol, title)
}

/// The inspection of a failing test, indented under its line when the line shows it.
fn spec_error(report: &TestReport, colors: bool, indent: &str, show_error: bool) -> String {
    match (&report.failure, show_error) {
        (Some(failure), true) => {
            let inspected = match &failure.inspected_colored {
                Some(colored) if colors => colored,
                _ => &failure.inspected,
            };
            let message = inspected
                .replace("\r\n", "\n")
                .replace('\n', &format!("\n{indent}  "));
            format!("\n{indent}  {message}\n")
        }
        _ => String::new(),
    }
}

/// A parent's own failure is set off from its children's lines by a newline; any other
/// error on a parent is dropped.
fn spec_error_below(report: &TestReport, has_children: bool, error: String) -> String {
    match &report.failure {
        Some(failure)
            if has_children && !error.is_empty() && failure.failure_type != SUBTESTS_FAILED =>
        {
            format!("\n{error}")
        }
        _ if has_children => String::new(),
        _ => error,
    }
}
