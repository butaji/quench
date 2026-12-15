//! `node:test`'s module exports: the `test` function carrying its variants, hooks and `mock`,
//! the bootstrap of the root test, and `run({ files })`, which streams `--test` reports.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The registration function of each `FACTORIES` tag, created as `node:test` names it.
fn registration_factories(c: &mut Context<'_>) -> Result<Vec<(&'static str, RootId)>, RootedError> {
    let mut factories = Vec::with_capacity(FACTORIES.len());
    for (tag, kind, _) in FACTORIES {
        let data = c.string_rooted(tag);
        let name = match (kind, tag.split_once('.')) {
            (_, Some((_, variant))) => variant.to_owned(),
            (Kind::Suite, None) => "suite".to_owned(),
            _ => "test".to_owned(),
        };
        factories.push((
            tag,
            function(
                c,
                crate::host::shared_vm::operation!("nodeTestRegister"),
                &name,
                data,
            )?,
        ));
    }
    Ok(factories)
}

fn factory_named(factories: &[(&str, RootId)], tag: &str) -> Result<RootId, RootedError> {
    factories
        .iter()
        .find(|(name, _)| *name == tag)
        .map(|(_, factory)| *factory)
        .ok_or_else(|| RootedError::host("node:test factory missing"))
}

/// `test.skip`, `test.todo`, `test.only` and the matching `suite` variants.
fn attach_variants(
    c: &mut Context<'_>,
    factories: &[(&str, RootId)],
    test: RootId,
    suite: RootId,
) -> Result<(), RootedError> {
    for base in [test, suite] {
        let prefix = if base == test { "test" } else { "suite" };
        for variant in ["skip", "todo", "only"] {
            let value = factory_named(factories, &format!("{prefix}.{variant}"))?;
            let install_key = c.string_rooted(variant);
            install_members(
                c,
                base,
                &[Member::Data(
                    Key::Rooted(install_key),
                    DataValue::Capture(0),
                )],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
    }
    Ok(())
}

/// The `before`, `after`, `beforeEach` and `afterEach` globals of the `test` export.
fn attach_hooks(c: &mut Context<'_>, test: RootId) -> Result<(), RootedError> {
    for name in ["after", "afterEach", "before", "beforeEach"] {
        let data = c.string_rooted(name);
        let hook = function(
            c,
            crate::host::shared_vm::operation!("nodeTestHook"),
            name,
            data,
        )?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            test,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[hook],
        )?;
    }
    Ok(())
}

/// The `mock` getter of the `test` export: the process-wide MockTracker.
fn attach_mock_getter(
    c: &mut Context<'_>,
    test: RootId,
    undefined: RootId,
) -> Result<(), RootedError> {
    let getter = function(
        c,
        crate::host::shared_vm::operation!("nodeTestRootMock"),
        "get mock",
        undefined,
    )?;
    let descriptor = c.null_object_rooted()?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("get"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[getter],
    )?;
    let yes = c.boolean(true);
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("enumerable"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    install_members(
        c,
        descriptor,
        &[Member::Data(
            Key::Name("configurable"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let key = c.string_rooted("mock");
    c.define_property_descriptor_rooted(test, key, descriptor)?;
    Ok(())
}

/// The exports of `node:test`: the `test` function carrying every other export.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let factories = registration_factories(c)?;
    let test = factory_named(&factories, "test")?;
    let suite = factory_named(&factories, "suite")?;
    attach_variants(c, &factories, test, suite)?;
    attach_hooks(c, test)?;
    let undefined = c.undefined();
    let run = function(
        c,
        crate::host::shared_vm::operation!("nodeTestRun"),
        "run",
        undefined,
    )?;
    for (name, value) in [
        ("describe", suite),
        ("it", test),
        ("run", run),
        ("suite", suite),
        ("test", test),
    ] {
        let install_key = c.string_rooted(name);
        install_members(
            c,
            test,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    attach_mock_getter(c, test, undefined)?;
    Ok(test)
}

/// Node's `lazyBootstrapRoot`: the root test, its reporter and its `beforeExit` finalizer.
pub(super) fn bootstrap(c: &mut Context<'_>) -> Result<(), RootedError> {
    if with_state(c, |state| !state.tree.is_empty()) {
        return Ok(());
    }
    let child =
        std::env::var(cli::CHILD_CONTEXT_VARIABLE).is_ok_and(|value| value == cli::CHILD_CONTEXT);
    let (requested, only_filter) = requested_options(c);
    let output = output_for(child, requested.as_deref())?;
    let mut root = Node::new(None, "<root>".to_owned(), Kind::Root, 0);
    let process = process(c)?;
    root.location = root_location(c, process)?;
    with_state(c, |state| {
        state.tree.push(root);
        state.output = Some(output);
        state.started = Some(Instant::now());
        state.only_filter = only_filter;
        state.tree[ROOT].run_only = only_filter;
    });
    listen_for_process_events(c, process)
}

/// The `--test-reporter` name when given, and whether `--test-only` is on.
fn requested_options(c: &mut Context<'_>) -> (Option<String>, bool) {
    let shared = node_state(c);
    let shared = shared.borrow();
    let options = &shared.config.cli;
    let requested = options.was_provided("--test-reporter").then(|| {
        options
            .string_value("--test-reporter")
            .unwrap_or_default()
            .to_owned()
    });
    (requested, options.enabled("--test-only"))
}

/// A coordinator's child streams its reports; otherwise the reporter style is selected by the
/// `--test-reporter` name, or by whether stdout is a terminal.
fn output_for(child: bool, requested: Option<&str>) -> Result<Output, RootedError> {
    if child {
        return Ok(Output::Stream);
    }
    let style = report::Style::select(requested, crate::modules::tty_state::is_terminal_fd(1))
        .map_err(|name| {
            RootedError::host(format!("node:test reporter '{name}' is not supported"))
        })?;
    Ok(Output::Render(report::Reporter::new(
        style,
        current_directory(),
    )))
}

/// The root's location: the entry script, `process.argv[1]`.
fn root_location(
    c: &mut Context<'_>,
    process: RootId,
) -> Result<Option<report::Location>, RootedError> {
    let argv = get(c, process, "argv")?;
    let entry = get(c, argv, "1")?;
    Ok(c.string_text(entry)?.map(|file| report::Location {
        file,
        line: 1,
        column: 1,
    }))
}

/// Listens for the process events that report uncaught errors and drain the root.
fn listen_for_process_events(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let on = get(c, process, "on")?;
    for (event, operation, data) in [
        (
            "uncaughtException",
            marked_operation!("nodeTestProcessError"),
            "uncaughtException",
        ),
        (
            "unhandledRejection",
            marked_operation!("nodeTestProcessError"),
            "unhandledRejection",
        ),
        ("beforeExit", marked_operation!("nodeTestBeforeExit"), ""),
    ] {
        let event = c.string_rooted(event);
        let data = c.string_rooted(data);
        let handler = function(c, operation.id(), "", data)?;
        c.call_rooted(on, process, &[event, handler])?;
    }
    Ok(())
}

fn current_directory() -> String {
    std::env::current_dir()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn process(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process module is not initialized"))
}

/// The module's `mock` getter: the process-wide MockTracker.
pub(crate) fn root_mock(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(tracker) = with_state(c, |state| state.root_mock) {
        return Ok(tracker);
    }
    let tracker = mock::tracker(c)?;
    with_state(c, |state| state.root_mock = Some(tracker));
    Ok(tracker)
}

/// `run({ files })`: the files' reports, as `--test` collects them, on an object-mode stream.
pub(crate) fn run_files(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let files = requested_files(c, args)?;
    let runs = cli::run_files(&cli::resolve_files(&files));
    let readable = readable_stream(c)?;
    let events = summary_events(c, &runs)?;
    schedule_delivery(c, readable, events)?;
    Ok(readable)
}

/// The `files` list of `run({ files })`; empty when the options or the list are absent.
fn requested_files(c: &mut Context<'_>, args: &[RootId]) -> Result<Vec<String>, RootedError> {
    let mut files = Vec::new();
    if let Some(options) = args
        .first()
        .copied()
        .filter(|options| c.is_object_rooted(*options).unwrap_or(false))
    {
        let list = get(c, options, "files")?;
        if c.is_object_rooted(list)? {
            for file in c.array_like_values_rooted(list)? {
                files.push(c.to_string(file)?);
            }
        }
    }
    Ok(files)
}

/// The object-mode `Readable` that `run` returns; its `read` has nothing to pull.
fn readable_stream(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let stream = crate::host::shared_vm::commonjs::stream_module(c)?;
    let readable = get(c, stream, "Readable")?;
    let options = c.object_rooted()?;
    let yes = c.boolean(true);
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("objectMode"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let undefined = c.undefined();
    let read = function(
        c,
        crate::host::shared_vm::operation!("nodeTestRunRead"),
        "read",
        undefined,
    )?;
    install_members(
        c,
        options,
        &[Member::Data(Key::Name("read"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[read],
    )?;
    c.construct_rooted(readable, readable, &[options])
}

/// The events of every test in `runs`, then the run's summary, as one array.
fn summary_events(c: &mut Context<'_>, runs: &[cli::FileRun]) -> Result<RootId, RootedError> {
    let mut counters = report::Counters::default();
    let mut events = Vec::new();
    for run in runs {
        for test in &run.reports {
            counters.count(test);
            run::events(c, test, &run.file, &mut events)?;
        }
    }
    events.push(run::summary_event(c, &counters)?);
    c.array_rooted(&events)
}

/// Hands the stream and its events to `setImmediate`, which emits and ends them.
fn schedule_delivery(
    c: &mut Context<'_>,
    readable: RootId,
    events: RootId,
) -> Result<(), RootedError> {
    let data = c.array_rooted(&[readable, events])?;
    let deliver = function(
        c,
        crate::host::shared_vm::operation!("nodeTestRunDeliver"),
        "",
        data,
    )?;
    let global = c.global_root()?;
    let set_immediate = get(c, global, "setImmediate")?;
    c.call_rooted(set_immediate, global, &[deliver])?;
    Ok(())
}

pub(crate) fn run_read(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// Emit each event under its type (TestsStream's `#emit`), push it, then end the stream.
pub(crate) fn run_deliver(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let stream = get(c, data, "0")?;
    let events = get(c, data, "1")?;
    let emit = get(c, stream, "emit")?;
    let push = get(c, stream, "push")?;
    for event in c.array_like_values_rooted(events)? {
        let kind = get(c, event, "type")?;
        let payload = get(c, event, "data")?;
        c.call_rooted(emit, stream, &[kind, payload])?;
        c.call_rooted(push, stream, &[event])?;
    }
    let end = c.null();
    c.call_rooted(push, stream, &[end])?;
    Ok(c.undefined())
}
