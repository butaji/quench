//! The events a finished run reports: one `test:pass` or `test:fail` per test and a closing
//! `test:summary`.
use super::super::report::{self, Counters, Directive, TestReport};
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::{define_data, define_value};

/// The `test:pass`/`test:fail` events of a report and its subtree, children first.
pub(in crate::modules::test_runner) fn events(
    c: &mut Context<'_>,
    test: &TestReport,
    file: &str,
    events: &mut Vec<RootId>,
) -> Result<(), RootedError> {
    for child in &test.children {
        self::events(c, child, file, events)?;
    }
    let data = test_data(c, test, file)?;
    let event = c.object_rooted()?;
    let kind = c.string_rooted(if test.passed {
        "test:pass"
    } else {
        "test:fail"
    });
    define_data(c, event, &[(Key::Name("type"), kind)], Attrs::ENUMERABLE)?;
    define_data(c, event, &[(Key::Name("data"), data)], Attrs::ENUMERABLE)?;
    events.push(event);
    Ok(())
}

/// The `data` of a test event: its name, nesting, number, details, file and directive.
fn test_data(c: &mut Context<'_>, test: &TestReport, file: &str) -> Result<RootId, RootedError> {
    let data = c.object_rooted()?;
    let name = c.string_rooted(&test.name);
    define_data(c, data, &[(Key::Name("name"), name)], Attrs::ENUMERABLE)?;
    let nesting = c.number(test.nesting as f64);
    define_data(
        c,
        data,
        &[(Key::Name("nesting"), nesting)],
        Attrs::ENUMERABLE,
    )?;
    let number = c.number(test.number as f64);
    define_data(
        c,
        data,
        &[(Key::Name("testNumber"), number)],
        Attrs::ENUMERABLE,
    )?;
    let details = test_details(c, test)?;
    define_data(
        c,
        data,
        &[(Key::Name("details"), details)],
        Attrs::ENUMERABLE,
    )?;
    let path = c.string_rooted(file);
    define_data(c, data, &[(Key::Name("file"), path)], Attrs::ENUMERABLE)?;
    directive_field(c, data, test.directive.as_ref())?;
    Ok(data)
}

/// The `details` of a test event: its duration and whether it is a suite or a test.
fn test_details(c: &mut Context<'_>, test: &TestReport) -> Result<RootId, RootedError> {
    let details = c.object_rooted()?;
    let duration = c.number(test.duration_ms);
    define_data(
        c,
        details,
        &[(Key::Name("duration_ms"), duration)],
        Attrs::ENUMERABLE,
    )?;
    let kind = c.string_rooted(if test.kind == report::Kind::Suite {
        "suite"
    } else {
        "test"
    });
    define_data(c, details, &[(Key::Name("type"), kind)], Attrs::ENUMERABLE)?;
    Ok(details)
}

/// A skipped or todo test's `skip` or `todo` field: its message, or `true` without one.
fn directive_field(
    c: &mut Context<'_>,
    data: RootId,
    directive: Option<&Directive>,
) -> Result<(), RootedError> {
    let (field, message) = match directive {
        Some(Directive::Skip(message)) => ("skip", message),
        Some(Directive::Todo(message)) => ("todo", message),
        None => return Ok(()),
    };
    let value = if message.is_empty() {
        c.boolean(true)
    } else {
        c.string_rooted(message)
    };
    let install_key = c.string_rooted(field);
    define_data(
        c,
        data,
        &[(Key::Rooted(install_key), value)],
        Attrs::ENUMERABLE,
    )
}

pub(in crate::modules::test_runner) fn summary_event(
    c: &mut Context<'_>,
    counters: &Counters,
) -> Result<RootId, RootedError> {
    let totals = c.object_rooted()?;
    for (name, value) in [
        ("tests", counters.tests),
        ("suites", counters.suites),
        ("passed", counters.passed),
        ("failed", counters.failed),
        ("cancelled", counters.cancelled),
        ("skipped", counters.skipped),
        ("todo", counters.todo),
        ("topLevel", counters.top_level),
    ] {
        let value = c.number(value as f64);
        define_value(c, totals, name, value, Attrs::ENUMERABLE)?;
    }
    let data = c.object_rooted()?;
    define_data(c, data, &[(Key::Name("counts"), totals)], Attrs::ENUMERABLE)?;
    let success = c.boolean(counters.success());
    define_data(
        c,
        data,
        &[(Key::Name("success"), success)],
        Attrs::ENUMERABLE,
    )?;
    let event = c.object_rooted()?;
    let kind = c.string_rooted("test:summary");
    define_data(c, event, &[(Key::Name("type"), kind)], Attrs::ENUMERABLE)?;
    define_data(c, event, &[(Key::Name("data"), data)], Attrs::ENUMERABLE)?;
    Ok(event)
}
