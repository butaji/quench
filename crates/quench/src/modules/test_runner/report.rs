//! The completed-test data Node's reporters consume, and the TAP and spec renderings of
//! it. A report is plain data: the in-process harness builds it from the test tree and a
//! `--test` coordinator reads it back from each file's child process.
use serde::{Deserialize, Serialize};

#[path = "report_events.rs"]
mod events;
#[path = "report_junit.rs"]
mod junit;
#[path = "report_spec.rs"]
mod spec;
#[path = "report_tap.rs"]
mod tap;
use spec::{spec_line, spec_test};
use tap::{tap_escape, tap_result, tap_test};

/// Node's `kSubtestsFailed`: a parent failing only through its children.
pub(crate) const SUBTESTS_FAILED: &str = "subtestsFailed";
/// Number::toString switches from integer digits to exponent form from 10^21.
const EXPONENT_FORM_FROM: f64 = 1e21;
const TAP_VERSION: u32 = 13;
const TAP_INDENT: &str = "    ";
const SPEC_INDENT: &str = "  ";
/// The XML prologue Node's junit reporter starts with.
const JUNIT_PROLOGUE: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<testsuites>\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    Test,
    Suite,
}

impl Kind {
    fn reported(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Suite => "suite",
        }
    }
}

/// `skip`/`todo` with the message the option or `t.skip()`/`t.todo()` gave (empty for none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Directive {
    Skip(String),
    Todo(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Location {
    pub(crate) file: String,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

/// A value as Node's TAP `jsToYaml` writes it, already formatted by `util.inspect`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Yaml {
    Null,
    Scalar(String),
    Lines(Vec<String>),
    Map(Vec<(String, Yaml)>),
    Circular,
}

/// A failing test's error: its TAP fields after `location`, and its spec inspection
/// (`util.inspect` of the unwrapped cause, plain and, for a colour terminal, coloured).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Failure {
    pub(crate) failure_type: String,
    /// The error wrapper's own `message` (junit's failure attribute).
    pub(crate) message: String,
    pub(crate) fields: Vec<(String, Yaml)>,
    pub(crate) inspected: String,
    pub(crate) inspected_colored: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TestReport {
    pub(crate) name: String,
    pub(crate) nesting: usize,
    pub(crate) number: usize,
    pub(crate) kind: Kind,
    pub(crate) directive: Option<Directive>,
    pub(crate) passed: bool,
    pub(crate) cancelled: bool,
    pub(crate) duration_ms: f64,
    pub(crate) location: Option<Location>,
    pub(crate) failure: Option<Failure>,
    pub(crate) children: Vec<TestReport>,
    pub(crate) diagnostics: Vec<String>,
}

/// Node's harness counters, derived from reports.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counters {
    pub(crate) tests: usize,
    pub(crate) suites: usize,
    pub(crate) passed: usize,
    pub(crate) failed: usize,
    pub(crate) cancelled: usize,
    pub(crate) skipped: usize,
    pub(crate) todo: usize,
    pub(crate) top_level: usize,
}

impl Counters {
    /// `countCompletedTest` over a report and its subtree.
    pub(crate) fn count(&mut self, report: &TestReport) {
        for child in &report.children {
            self.count(child);
        }
        if report.nesting == 0 {
            self.top_level += 1;
        }
        if report.kind == Kind::Suite {
            self.suites += 1;
            return;
        }
        match (&report.directive, report.cancelled, report.passed) {
            (Some(Directive::Skip(_)), _, _) => self.skipped += 1,
            (Some(Directive::Todo(_)), _, _) => self.todo += 1,
            (None, true, _) => self.cancelled += 1,
            (None, false, false) => self.failed += 1,
            (None, false, true) => self.passed += 1,
        }
        self.tests += 1;
    }

    pub(crate) fn success(&self) -> bool {
        self.failed == 0 && self.cancelled == 0
    }

    fn lines(&self, duration_ms: f64) -> [String; 8] {
        [
            format!("tests {}", self.tests),
            format!("suites {}", self.suites),
            format!("pass {}", self.passed),
            format!("fail {}", self.failed),
            format!("cancelled {}", self.cancelled),
            format!("skipped {}", self.skipped),
            format!("todo {}", self.todo),
            format!("duration_ms {}", number(duration_ms)),
        ]
    }
}

/// The reporter Node selects: `--test-reporter`, else spec on a terminal and TAP otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Tap,
    Spec { colors: bool },
    Dot,
    Junit,
}

impl Style {
    pub(crate) fn select(requested: Option<&str>, terminal: bool) -> Result<Self, String> {
        match requested {
            None if terminal => Ok(Self::Spec { colors: true }),
            None | Some("tap") => Ok(Self::Tap),
            Some("spec") => Ok(Self::Spec { colors: terminal }),
            Some("dot") => Ok(Self::Dot),
            Some("junit") => Ok(Self::Junit),
            Some(other) => Err(other.to_owned()),
        }
    }
}

/// ANSI sequences of `internal/util/colors`, empty without colour.
#[derive(Clone, Copy)]
struct Palette {
    red: &'static str,
    green: &'static str,
    blue: &'static str,
    gray: &'static str,
    white: &'static str,
}

const COLORS: Palette = Palette {
    red: "\x1b[31m",
    green: "\x1b[32m",
    blue: "\x1b[34m",
    gray: "\x1b[90m",
    white: "\x1b[39m",
};
const PLAIN: Palette = Palette {
    red: "",
    green: "",
    blue: "",
    gray: "",
    white: "",
};

const FAIL_SYMBOL: &str = "\u{2716} ";
const PASS_SYMBOL: &str = "\u{2714} ";
const INFO_SYMBOL: &str = "\u{2139} ";
const ARROW_SYMBOL: &str = "\u{25B6} ";
const SKIP_SYMBOL: &str = "\u{FE63} ";

/// Whether the format's header (the TAP version or JUnit prologue) was written.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Banner {
    #[default]
    Unwritten,
    Written,
}

/// One run's output: what each completed top-level test, passthrough line and the final
/// summary print, in Node's order.
pub(crate) struct Reporter {
    style: Style,
    counters: Counters,
    banner: Banner,
    failing: Vec<TestReport>,
    cwd: String,
    /// Results printed on the current dot line.
    dot_column: usize,
    /// junit's tree of suites and cases, serialised when the stream ends.
    junit: junit::Junit,
}

impl Reporter {
    pub(crate) fn new(style: Style, cwd: String) -> Self {
        Self {
            style,
            counters: Counters::default(),
            banner: Banner::Unwritten,
            failing: Vec::new(),
            cwd,
            dot_column: 0,
            junit: junit::Junit::default(),
        }
    }

    pub(crate) fn style(&self) -> Style {
        self.style
    }

    pub(crate) fn counters(&self) -> Counters {
        self.counters
    }

    fn header(&mut self, out: &mut String) {
        if self.banner == Banner::Written {
            return;
        }
        self.banner = Banner::Written;
        match self.style {
            Style::Tap => out.push_str(&format!("TAP version {TAP_VERSION}\n")),
            Style::Junit => out.push_str(JUNIT_PROLOGUE),
            Style::Spec { .. } | Style::Dot => {}
        }
    }

    pub(crate) fn test(&mut self, report: &TestReport) -> String {
        let mut out = String::new();
        self.header(&mut out);
        self.counters.count(report);
        match self.style {
            Style::Tap => tap_test(report, &mut out),
            Style::Spec { colors } => {
                spec_test(report, colors, &mut out);
                collect_failing(report, &mut self.failing);
            }
            Style::Dot | Style::Junit => self.flat_tree(report, &mut out),
        }
        out
    }

    /// A child process's output line that is not a report (Node's `test:stdout`).
    pub(crate) fn output(&mut self, text: &str) -> String {
        let mut out = String::new();
        self.header(&mut out);
        match self.style {
            Style::Tap => {
                for line in text.split('\n').filter(|line| !line.is_empty()) {
                    out.push_str(&format!("# {}\n", tap_escape(line)));
                }
            }
            Style::Spec { .. } | Style::Dot => out.push_str(text),
            Style::Junit => {}
        }
        out
    }

    pub(crate) fn summary(&mut self, diagnostics: &[String], duration_ms: f64) -> String {
        let mut out = String::new();
        self.header(&mut out);
        let counts = self.counters.lines(duration_ms);
        let lines = diagnostics
            .iter()
            .map(String::as_str)
            .chain(counts.iter().map(String::as_str));
        match self.style {
            Style::Tap => {
                out.push_str(&format!("1..{}\n", self.counters.top_level));
                for line in lines {
                    out.push_str(&format!("# {}\n", tap_escape(line)));
                }
            }
            Style::Spec { colors } => {
                let palette = palette(colors);
                for line in lines {
                    out.push_str(&format!(
                        "{}{INFO_SYMBOL}{line}{}\n",
                        palette.blue, palette.white
                    ));
                }
                out.push_str(&self.failing_section(colors));
            }
            Style::Dot | Style::Junit => out.push_str(&self.finish()),
        }
        out
    }

    fn failing_section(&mut self, colors: bool) -> String {
        if self.failing.is_empty() {
            return String::new();
        }
        let palette = palette(colors);
        let mut parts = vec![format!(
            "\n{}{FAIL_SYMBOL}failing tests:{}\n",
            palette.red, palette.white
        )];
        for test in std::mem::take(&mut self.failing) {
            if let Some(location) = &test.location {
                let relative = relative_path(&self.cwd, &location.file);
                parts.push(format!(
                    "test at {relative}:{}:{}",
                    location.line, location.column
                ));
            }
            parts.push(spec_line(&test, colors, "", false, true));
        }
        parts.join("\n")
    }
}

fn palette(colors: bool) -> Palette {
    if colors {
        COLORS
    } else {
        PLAIN
    }
}

/// A JavaScript Number's shortest round-trip text, as Node prints durations.
pub(crate) fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < EXPONENT_FORM_FROM {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The failures Node's spec reporter lists at the end, children before their parent.
fn collect_failing(report: &TestReport, failing: &mut Vec<TestReport>) {
    for child in &report.children {
        collect_failing(child, failing);
    }
    if let Some(failure) = &report.failure {
        if failure.failure_type != SUBTESTS_FAILED {
            let mut leaf = report.clone();
            leaf.children.clear();
            failing.push(leaf);
        }
    }
}

/// `path.relative(from, to)` for absolute POSIX paths.
fn relative_path(from: &str, to: &str) -> String {
    let from = from
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    let target = to
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if !to.starts_with('/') {
        return to.to_owned();
    }
    let common = from
        .iter()
        .zip(&target)
        .take_while(|(left, right)| left == right)
        .count();
    let mut parts = vec![".."; from.len() - common];
    parts.extend(&target[common..]);
    parts.join("/")
}
