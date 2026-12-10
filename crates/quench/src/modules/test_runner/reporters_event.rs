//! The test events `node:test/reporters` consumes: each `test:*` event's data read into an
//! [`Event`], and the event fed to the reporter that formats it.
use super::*;

/// One test event, as the reporter consumes it.
pub(super) enum Event {
    Report(Box<TestReport>),
    Subtest { nesting: usize, name: String },
    Plan { nesting: usize, count: f64 },
    Diagnostic { nesting: usize, message: String },
    Output(String),
    Ignored,
}

pub(super) fn parse(c: &mut Context<'_>, event: RootId) -> Result<Event, RootedError> {
    if !c.is_object_rooted(event)? {
        return Ok(Event::Ignored);
    }
    let kind = text_of(c, event, "type")?.unwrap_or_default();
    let data = get(c, event, "data")?;
    if !c.is_object_rooted(data)? {
        return Ok(Event::Ignored);
    }
    let nesting = number_of(c, data, "nesting")?.unwrap_or(0.0) as usize;
    Ok(match kind.as_str() {
        "test:pass" => Event::Report(Box::new(report(c, data, true, nesting)?)),
        "test:fail" => Event::Report(Box::new(report(c, data, false, nesting)?)),
        "test:start" => Event::Subtest {
            nesting,
            name: text_of(c, data, "name")?.unwrap_or_default(),
        },
        "test:plan" => Event::Plan {
            nesting,
            count: number_of(c, data, "count")?.unwrap_or(0.0),
        },
        "test:diagnostic" => Event::Diagnostic {
            nesting,
            message: text_of(c, data, "message")?.unwrap_or_default(),
        },
        "test:stdout" | "test:stderr" => {
            Event::Output(text_of(c, data, "message")?.unwrap_or_default())
        }
        _ => Event::Ignored,
    })
}

/// A `test:pass` or `test:fail` event's data as a completed report.
fn report(
    c: &mut Context<'_>,
    data: RootId,
    passed: bool,
    nesting: usize,
) -> Result<TestReport, RootedError> {
    let details = get(c, data, "details")?;
    let has_details = c.is_object_rooted(details)?;
    let duration_ms = if has_details {
        number_of(c, details, "duration_ms")?.unwrap_or(0.0)
    } else {
        0.0
    };
    let suite = has_details && text_of(c, details, "type")?.as_deref() == Some("suite");
    let error = if has_details {
        get(c, details, "error")?
    } else {
        c.undefined()
    };
    let failure = if !passed && c.is_object_rooted(error)? {
        Some(failure_text::failure(c, error)?)
    } else {
        None
    };
    Ok(TestReport {
        name: text_of(c, data, "name")?.unwrap_or_default(),
        nesting,
        number: number_of(c, data, "testNumber")?.unwrap_or(0.0) as usize,
        kind: if suite { Kind::Suite } else { Kind::Test },
        directive: directive(c, data)?,
        passed,
        cancelled: false,
        duration_ms,
        location: None,
        failure,
        children: Vec::new(),
        diagnostics: Vec::new(),
    })
}

/// The `skip` or `todo` option: its message, or empty for `true`.
fn directive(c: &mut Context<'_>, data: RootId) -> Result<Option<Directive>, RootedError> {
    for name in ["skip", "todo"] {
        let value = get(c, data, name)?;
        if !c.truthy_rooted(value)? {
            continue;
        }
        let message = c.string_text(value)?.unwrap_or_default();
        return Ok(Some(if name == "skip" {
            Directive::Skip(message)
        } else {
            Directive::Todo(message)
        }));
    }
    Ok(None)
}

/// Routes an event to the reporter's formatting for it.
pub(super) fn feed(reporter: &mut Reporter, event: Event) -> String {
    match event {
        Event::Report(report) => reporter.event(&report),
        Event::Subtest { nesting, name } => reporter.subtest(nesting, &name),
        Event::Plan { nesting, count } => reporter.plan(nesting, count),
        Event::Diagnostic { nesting, message } => reporter.diagnostic(nesting, &message),
        Event::Output(text) => reporter.output(&text),
        Event::Ignored => String::new(),
    }
}
