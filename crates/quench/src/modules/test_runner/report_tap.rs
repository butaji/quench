//! The TAP rendering of a test report: the subtest blocks, each result line with its YAML
//! failure fields, and the escaping Node's `tapEscape` applies to names and diagnostics.
use super::*;

/// Node's `tapEscape`: its replacements in order, so a backslash an earlier one adds is
/// escaped again.
pub(super) fn tap_escape(input: &str) -> String {
    const REPLACEMENTS: [(&str, &str); 8] = [
        ("\u{8}", "\\b"),
        ("\u{c}", "\\f"),
        ("\t", "\\t"),
        ("\n", "\\n"),
        ("\r", "\\r"),
        ("\u{b}", "\\v"),
        ("\\", "\\\\"),
        ("#", "\\#"),
    ];
    REPLACEMENTS
        .iter()
        .fold(input.to_owned(), |text, (from, to)| text.replace(from, to))
}

pub(super) fn tap_test(report: &TestReport, out: &mut String) {
    let indent = TAP_INDENT.repeat(report.nesting);
    out.push_str(&format!(
        "{indent}# Subtest: {}\n",
        tap_escape(&report.name)
    ));
    for child in &report.children {
        tap_test(child, out);
    }
    if !report.children.is_empty() {
        out.push_str(&format!(
            "{indent}{TAP_INDENT}1..{}\n",
            report.children.len()
        ));
    }
    tap_result(report, out);
    for diagnostic in &report.diagnostics {
        out.push_str(&format!("{indent}# {}\n", tap_escape(diagnostic)));
    }
}

/// One test's result line and YAML block, without its subtest header or diagnostics.
pub(super) fn tap_result(report: &TestReport, out: &mut String) {
    let indent = TAP_INDENT.repeat(report.nesting);
    let status = if report.passed { "ok" } else { "not ok" };
    let mut line = format!(
        "{indent}{status} {} {}",
        report.number,
        tap_escape(&format!("- {}", report.name))
    );
    match &report.directive {
        Some(Directive::Skip(message)) => line.push_str(&directive_suffix("SKIP", message)),
        Some(Directive::Todo(message)) => line.push_str(&directive_suffix("TODO", message)),
        None => {}
    }
    out.push_str(&line);
    out.push('\n');
    out.push_str(&format!("{indent}  ---\n"));
    out.push_str(&format!(
        "{indent}  duration_ms: {}\n",
        number(report.duration_ms)
    ));
    out.push_str(&format!("{indent}  type: '{}'\n", report.kind.reported()));
    if let Some(failure) = &report.failure {
        if let Some(location) = &report.location {
            out.push_str(&format!(
                "{indent}  location: '{}:{}:{}'\n",
                location.file, location.line, location.column
            ));
        }
        for (key, value) in &failure.fields {
            yaml(&indent, key, value, out);
        }
    }
    out.push_str(&format!("{indent}  ...\n"));
}

fn directive_suffix(label: &str, message: &str) -> String {
    if message.is_empty() {
        format!(" # {label}")
    } else {
        format!(" # {label} {}", tap_escape(message))
    }
}

fn yaml(indent: &str, key: &str, value: &Yaml, out: &mut String) {
    match value {
        Yaml::Null => out.push_str(&format!("{indent}  {key}: ~\n")),
        Yaml::Scalar(text) => out.push_str(&format!("{indent}  {key}: {text}\n")),
        Yaml::Circular => out.push_str(&format!("{indent}  {key}: <Circular>\n")),
        Yaml::Lines(lines) => {
            out.push_str(&format!("{indent}  {key}: |-\n"));
            for line in lines {
                out.push_str(&format!("{indent}    {line}\n"));
            }
        }
        Yaml::Map(entries) => {
            out.push_str(&format!("{indent}  {key}:\n"));
            let nested = format!("{indent}  ");
            for (key, value) in entries {
                yaml(&nested, key, value, out);
            }
        }
    }
}
