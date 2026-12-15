//! The events a finished run reports: one `test:pass` or `test:fail` per test and a closing
//! `test:summary`.
use super::super::report::{self, Counters, Directive, TestReport};
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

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
    install_members(
        c,
        event,
        &[Member::Data(Key::Name("type"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
    install_members(
        c,
        event,
        &[Member::Data(Key::Name("data"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[data],
    )?;
    events.push(event);
    Ok(())
}

/// The `data` of a test event: its name, nesting, number, details, file and directive.
fn test_data(c: &mut Context<'_>, test: &TestReport, file: &str) -> Result<RootId, RootedError> {
    let data = c.object_rooted()?;
    let name = c.string_rooted(&test.name);
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("name"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[name],
    )?;
    let nesting = c.number(test.nesting as f64);
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("nesting"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[nesting],
    )?;
    let number = c.number(test.number as f64);
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("testNumber"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[number],
    )?;
    let details = test_details(c, test)?;
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("details"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[details],
    )?;
    let path = c.string_rooted(file);
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("file"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[path],
    )?;
    directive_field(c, data, test.directive.as_ref())?;
    Ok(data)
}

/// The `details` of a test event: its duration and whether it is a suite or a test.
fn test_details(c: &mut Context<'_>, test: &TestReport) -> Result<RootId, RootedError> {
    let details = c.object_rooted()?;
    let duration = c.number(test.duration_ms);
    install_members(
        c,
        details,
        &[Member::Data(
            Key::Name("duration_ms"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[duration],
    )?;
    let kind = c.string_rooted(if test.kind == report::Kind::Suite {
        "suite"
    } else {
        "test"
    });
    install_members(
        c,
        details,
        &[Member::Data(Key::Name("type"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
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
    install_members(
        c,
        data,
        &[Member::Data(
            Key::Rooted(install_key),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[value],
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
        let install_key = c.string_rooted(name);
        install_members(
            c,
            totals,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let data = c.object_rooted()?;
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("counts"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[totals],
    )?;
    let success = c.boolean(counters.success());
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("success"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[success],
    )?;
    let event = c.object_rooted()?;
    let kind = c.string_rooted("test:summary");
    install_members(
        c,
        event,
        &[Member::Data(Key::Name("type"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
    install_members(
        c,
        event,
        &[Member::Data(Key::Name("data"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[data],
    )?;
    Ok(event)
}
