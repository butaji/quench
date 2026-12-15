//! `MockTracker` and `MockFunctionContext`: mock functions record each call and run the
//! current implementation; method mocks replace a property and restore its descriptor.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::{NodeId, accessor, function, with_state};
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, get, node_state};
use crate::modules::private_slots;
use quench_runtime::{RootId, RootedError};

/// `mock.method(object, name, implementation)`: the position of the implementation.
const IMPLEMENTATION_ARGUMENT: usize = 2;
const MOCKS: &str = "\0quench:test:mocks";
const CALLS: &str = "\0quench:mock:calls";
const IMPLEMENTATION: &str = "\0quench:mock:implementation";
const ONCE: &str = "\0quench:mock:once";
/// `[object, key, descriptor]` a method mock restores.
const RESTORE: &str = "\0quench:mock:restore";

const TRACKER_METHODS: [(&str, MarkedOperation); 4] = [
    ("fn", marked_operation!("nodeTestMockFn")),
    ("method", marked_operation!("nodeTestMockMethod")),
    ("reset", marked_operation!("nodeTestMockReset")),
    ("restoreAll", marked_operation!("nodeTestMockRestoreAll")),
];
const CONTEXT_METHODS: [(&str, MarkedOperation); 5] = [
    ("callCount", marked_operation!("nodeTestMockCallCount")),
    (
        "mockImplementation",
        marked_operation!("nodeTestMockImplementation"),
    ),
    (
        "mockImplementationOnce",
        marked_operation!("nodeTestMockImplementationOnce"),
    ),
    ("resetCalls", marked_operation!("nodeTestMockResetCalls")),
    ("restore", marked_operation!("nodeTestMockRestore")),
];

fn slot(c: &mut Context<'_>, object: RootId, name: &str) -> Result<RootId, RootedError> {
    match private_slots::read(c, object, name)? {
        Some(value) => Ok(value),
        None => {
            let error = c.type_error_rooted("Illegal invocation")?;
            crate::modules::node_errors_shared_vm::decorate_type_error(
                c,
                error,
                crate::modules::codes::INVALID_THIS,
            )?;
            Err(c.throw(error))
        }
    }
}

fn prototype(
    c: &mut Context<'_>,
    methods: &[(&str, MarkedOperation)],
    getter: Option<(&str, MarkedOperation)>,
) -> Result<RootId, RootedError> {
    let prototype = c.object_rooted()?;
    let undefined = c.undefined();
    for (name, operation) in methods {
        let method = function(c, operation.id(), name, undefined)?;
        let key = c.string_rooted(name);
        install_members(
            c,
            prototype,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::HIDDEN,
            &[method],
        )?;
    }
    if let Some((name, operation)) = getter {
        let getter = function(c, operation.id(), &format!("get {name}"), undefined)?;
        accessor(c, prototype, name, getter)?;
    }
    c.retain(prototype)
}

/// A new MockTracker.
pub(super) fn tracker(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let prototype = match with_state(c, |state| state.tracker_prototype) {
        Some(prototype) => prototype,
        None => {
            let prototype = prototype(c, &TRACKER_METHODS, None)?;
            with_state(c, |state| state.tracker_prototype = Some(prototype));
            prototype
        }
    };
    let tracker = c.object_rooted()?;
    c.set_prototype_rooted(tracker, prototype)?;
    let mocks = c.array_rooted(&[])?;
    private_slots::write(c, tracker, MOCKS, mocks)?;
    c.retain(tracker)
}

/// `t.mock`: the test's tracker, reset when the test finishes.
pub(super) fn test_tracker(c: &mut Context<'_>, id: NodeId) -> Result<RootId, RootedError> {
    if let Some(tracker) = with_state(c, |state| state.tree[id].mock) {
        return Ok(tracker);
    }
    let tracker = tracker(c)?;
    with_state(c, |state| state.tree[id].mock = Some(tracker));
    Ok(tracker)
}

fn context_prototype(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    const CACHE: &str = "\0quench:test:mockContextPrototype";
    if let Some(prototype) = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(CACHE)
        .copied()
    {
        return Ok(prototype);
    }
    let prototype = prototype(
        c,
        &CONTEXT_METHODS,
        Some(("calls", marked_operation!("nodeTestMockCalls"))),
    )?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE.to_owned(), prototype);
    Ok(prototype)
}

/// A mock function over `original` running `implementation`, tracked by `tracker`.
fn create(
    c: &mut Context<'_>,
    tracker: RootId,
    original: RootId,
    implementation: RootId,
) -> Result<RootId, RootedError> {
    let mocks = slot(c, tracker, MOCKS)?;
    let prototype = context_prototype(c)?;
    let context = c.object_rooted()?;
    c.set_prototype_rooted(context, prototype)?;
    let calls = c.array_rooted(&[])?;
    private_slots::write(c, context, CALLS, calls)?;
    private_slots::write(c, context, IMPLEMENTATION, implementation)?;
    let once = c.null_object_rooted()?;
    private_slots::write(c, context, ONCE, once)?;
    let undefined = c.undefined();
    private_slots::write(c, context, RESTORE, undefined)?;
    let name = if c.is_callable_rooted(original)? {
        let name = get(c, original, "name")?;
        c.string_text(name)?.unwrap_or_default()
    } else {
        String::new()
    };
    let mock = function(
        c,
        crate::host::shared_vm::operation!("nodeTestMockCall"),
        &name,
        context,
    )?;
    let key = c.string_rooted("mock");
    install_members(
        c,
        mock,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[context],
    )?;
    let push = get(c, mocks, "push")?;
    c.call_rooted(push, mocks, &[context])?;
    Ok(mock)
}

fn callable_or(
    c: &mut Context<'_>,
    value: Option<RootId>,
    fallback: RootId,
) -> Result<RootId, RootedError> {
    match value {
        Some(value) if c.is_callable_rooted(value)? => Ok(value),
        _ => Ok(fallback),
    }
}

/// `mock.fn([original[, implementation]][, options])`.
pub(crate) fn fn_mock(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let noop = function(
        c,
        crate::host::shared_vm::operation!("nodeTestMockNoop"),
        "",
        undefined,
    )?;
    let original = callable_or(c, args.first().copied(), noop)?;
    let implementation = callable_or(c, args.get(1).copied(), original)?;
    create(c, this, original, implementation)
}

pub(crate) fn noop(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// `mock.method(object, methodName[, implementation][, options])`.
pub(crate) fn method_mock(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let object = args.first().copied().unwrap_or(undefined);
    if !c.is_object_rooted(object)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, object, "object", "object",
        )?);
    }
    let key = args.get(1).copied().unwrap_or(undefined);
    let descriptor = property_descriptor(c, object, key, undefined)?;
    let original = if c.is_object_rooted(descriptor)? {
        get(c, descriptor, "value")?
    } else {
        undefined
    };
    if !c.is_callable_rooted(original)? {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            key,
            "methodName",
            "must be a method",
        )?);
    }
    let implementation = callable_or(c, args.get(IMPLEMENTATION_ARGUMENT).copied(), original)?;
    let mock = create(c, this, original, implementation)?;
    let replacement = replacement_descriptor(c, descriptor, mock)?;
    c.define_property_descriptor_rooted(object, key, replacement)?;
    let context = get(c, mock, "mock")?;
    let restore = c.array_rooted(&[object, key, descriptor])?;
    private_slots::write(c, context, RESTORE, restore)?;
    Ok(mock)
}

/// The own descriptor of `key` on `object` or the nearest prototype that has one; `undefined`
/// when none does.
fn property_descriptor(
    c: &mut Context<'_>,
    object: RootId,
    key: RootId,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let mut descriptor = undefined;
    let mut holder = object;
    while c.is_object_rooted(holder)? {
        descriptor = c.own_property_descriptor_rooted(holder, key)?;
        if !c
            .rooted_value(descriptor)
            .is_some_and(|value| value.is_undefined())
        {
            break;
        }
        holder = c.prototype_rooted(holder)?;
    }
    Ok(descriptor)
}

/// `{ value: mock, writable, enumerable, configurable }` with the flags of `descriptor`.
fn replacement_descriptor(
    c: &mut Context<'_>,
    descriptor: RootId,
    mock: RootId,
) -> Result<RootId, RootedError> {
    let replacement = c.object_rooted()?;
    install_members(
        c,
        replacement,
        &[Member::Data(Key::Name("value"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[mock],
    )?;
    for flag in ["writable", "enumerable", "configurable"] {
        let value = get(c, descriptor, flag)?;
        let install_key = c.string_rooted(flag);
        install_members(
            c,
            replacement,
            &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(replacement)
}

fn each_mock(c: &mut Context<'_>, tracker: RootId) -> Result<Vec<RootId>, RootedError> {
    let mocks = slot(c, tracker, MOCKS)?;
    c.array_like_values_rooted(mocks)
}

pub(crate) fn tracker_reset(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    for context in each_mock(c, this)? {
        restore(c, context)?;
    }
    let mocks = c.array_rooted(&[])?;
    private_slots::write(c, this, MOCKS, mocks)?;
    Ok(c.undefined())
}

pub(crate) fn tracker_restore_all(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    for context in each_mock(c, this)? {
        restore(c, context)?;
    }
    Ok(c.undefined())
}

fn restore(c: &mut Context<'_>, context: RootId) -> Result<(), RootedError> {
    let record = slot(c, context, RESTORE)?;
    if !c.is_object_rooted(record)? {
        return Ok(());
    }
    let object = get(c, record, "0")?;
    let key = get(c, record, "1")?;
    let descriptor = get(c, record, "2")?;
    c.define_property_descriptor_rooted(object, key, descriptor)?;
    let undefined = c.undefined();
    private_slots::write(c, context, RESTORE, undefined)?;
    Ok(())
}

/// A call of a mock function: the next once-implementation or the current one, recorded.
pub(crate) fn mock_call(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let context = c.host_function_data()?;
    let calls = slot(c, context, CALLS)?;
    let implementation = next_implementation(c, context, calls)?;
    let arguments = c.array_rooted(args)?;
    let stack = c.error_rooted("")?;
    let result = c.call_rooted(implementation, this, args);
    let undefined = c.undefined();
    let (error, value) = call_outcome(&result, undefined);
    let call = c.object_rooted()?;
    for (name, value) in [
        ("arguments", arguments),
        ("error", error),
        ("result", value),
        ("stack", stack),
        ("target", undefined),
        ("this", this),
    ] {
        let install_key = c.string_rooted(name);
        install_members(
            c,
            call,
            &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    let push = get(c, calls, "push")?;
    c.call_rooted(push, calls, &[call])?;
    result
}

/// The once-implementation queued for this call (consumed), or the current implementation.
fn next_implementation(
    c: &mut Context<'_>,
    context: RootId,
    calls: RootId,
) -> Result<RootId, RootedError> {
    let count = get(c, calls, "length")?;
    let once = slot(c, context, ONCE)?;
    let pending = c.get_property_rooted(once, count)?;
    if c.is_callable_rooted(pending)? {
        c.delete_property_rooted(once, count)?;
        return Ok(pending);
    }
    slot(c, context, IMPLEMENTATION)
}

/// The `(error, result)` a call record holds: the thrown value or the returned one, the
/// other being `undefined`.
fn call_outcome(result: &Result<RootId, RootedError>, undefined: RootId) -> (RootId, RootId) {
    match result {
        Ok(value) => (undefined, *value),
        Err(RootedError {
            exception: Some(error),
            ..
        }) => (*error, undefined),
        Err(_) => (undefined, undefined),
    }
}

pub(crate) fn mock_calls(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let calls = slot(c, this, CALLS)?;
    let values = c.array_like_values_rooted(calls)?;
    c.array_rooted(&values)
}

pub(crate) fn mock_call_count(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let calls = slot(c, this, CALLS)?;
    get(c, calls, "length")
}

pub(crate) fn mock_implementation(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    slot(c, this, CALLS)?;
    let undefined = c.undefined();
    let implementation = args.first().copied().unwrap_or(undefined);
    if !c.is_callable_rooted(implementation)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            implementation,
            "implementation",
            "function",
        )?);
    }
    private_slots::write(c, this, IMPLEMENTATION, implementation)?;
    Ok(undefined)
}

pub(crate) fn mock_implementation_once(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let calls = slot(c, this, CALLS)?;
    let undefined = c.undefined();
    let implementation = args.first().copied().unwrap_or(undefined);
    if !c.is_callable_rooted(implementation)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            implementation,
            "implementation",
            "function",
        )?);
    }
    let call = match args.get(1).copied().filter(|call| {
        !c.rooted_value(*call)
            .is_some_and(|value| value.is_undefined())
    }) {
        Some(call) => call,
        None => get(c, calls, "length")?,
    };
    let once = slot(c, this, ONCE)?;
    c.set_property_rooted(once, call, implementation, once)?;
    Ok(undefined)
}

pub(crate) fn mock_reset_calls(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    slot(c, this, CALLS)?;
    let calls = c.array_rooted(&[])?;
    private_slots::write(c, this, CALLS, calls)?;
    Ok(c.undefined())
}

pub(crate) fn mock_restore(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    restore(c, this)?;
    Ok(c.undefined())
}
