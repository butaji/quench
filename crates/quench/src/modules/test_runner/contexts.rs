//! The test and suite contexts (`t` and `suite`): their prototypes and members, and the
//! methods a test body reaches through them: diagnostics, plan, subtests, hooks and `waitFor`.
use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, Key, Member as TableMember,
};

/// The TestContext (or SuiteContext) of a node, made on first use.
pub(super) fn context(c: &mut Context<'_>, id: NodeId) -> Result<RootId, RootedError> {
    if let Some(context) = with_state(c, |state| state.tree[id].context) {
        return Ok(context);
    }
    let kind = with_state(c, |state| state.tree[id].kind);
    let prototype = if kind == Kind::Suite {
        suite_prototype(c)?
    } else {
        test_prototype(c)?
    };
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let slot = c.number(id as f64);
    crate::modules::private_slots::write(c, object, NODE_SLOT, slot)?;
    let object = c.retain(object)?;
    with_state(c, |state| state.tree[id].context = Some(object));
    Ok(object)
}

/// The operation of a context accessor; every other member is a method.
const GETTER: MarkedOperation = marked_operation!("nodeTestContextGet");
/// A context class member: (name, operation, operation data), in Node's order.
type Member = (&'static str, MarkedOperation, &'static str);
const SUITE_MEMBERS: [Member; 4] = [
    ("signal", GETTER, "signal"),
    ("name", GETTER, "name"),
    ("filePath", GETTER, "filePath"),
    ("fullName", GETTER, "fullName"),
];
const TEST_MEMBERS: [Member; 19] = [
    ("signal", GETTER, "signal"),
    ("name", GETTER, "name"),
    ("filePath", GETTER, "filePath"),
    ("fullName", GETTER, "fullName"),
    ("error", GETTER, "error"),
    ("passed", GETTER, "passed"),
    ("diagnostic", marked_operation!("nodeTestDiagnostic"), ""),
    ("plan", marked_operation!("nodeTestPlan"), ""),
    ("assert", GETTER, "assert"),
    ("mock", GETTER, "mock"),
    ("runOnly", marked_operation!("nodeTestRunOnly"), ""),
    ("skip", marked_operation!("nodeTestDirective"), "skip"),
    ("todo", marked_operation!("nodeTestDirective"), "todo"),
    ("test", marked_operation!("nodeTestSubtest"), ""),
    ("before", marked_operation!("nodeTestContextHook"), "before"),
    ("after", marked_operation!("nodeTestContextHook"), "after"),
    (
        "beforeEach",
        marked_operation!("nodeTestContextHook"),
        "beforeEach",
    ),
    (
        "afterEach",
        marked_operation!("nodeTestContextHook"),
        "afterEach",
    ),
    ("waitFor", marked_operation!("nodeTestWaitFor"), ""),
];

fn class_prototype(
    c: &mut Context<'_>,
    name: &str,
    members: &[Member],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let constructor = function(
        c,
        crate::host::shared_vm::operation!("nodeTestIllegalConstructor"),
        name,
        undefined,
    )?;
    let prototype = c.object_rooted()?;
    let key = c.string_rooted("constructor");
    install_members(
        c,
        prototype,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[constructor],
    )?;
    let key = c.string_rooted("prototype");
    install_members(
        c,
        constructor,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[prototype],
    )?;
    for (name, operation, tag) in members {
        let data = c.string_rooted(tag);
        if operation.id() == GETTER.id() {
            let getter = function(c, operation.id(), &format!("get {name}"), data)?;
            accessor(c, prototype, name, getter)?;
        } else {
            let method = function(c, operation.id(), name, data)?;
            let key = c.string_rooted(name);
            install_members(
                c,
                prototype,
                &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::HIDDEN,
                &[method],
            )?;
        }
    }
    c.retain(prototype)
}

fn test_prototype(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(prototype) = with_state(c, |state| state.test_prototype) {
        return Ok(prototype);
    }
    let prototype = class_prototype(c, "TestContext", &TEST_MEMBERS)?;
    with_state(c, |state| state.test_prototype = Some(prototype));
    Ok(prototype)
}

fn suite_prototype(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(prototype) = with_state(c, |state| state.suite_prototype) {
        return Ok(prototype);
    }
    let prototype = class_prototype(c, "SuiteContext", &SUITE_MEMBERS)?;
    with_state(c, |state| state.suite_prototype = Some(prototype));
    Ok(prototype)
}

pub(crate) fn illegal_constructor(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let error = c.type_error_rooted("Illegal constructor")?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::ILLEGAL_CONSTRUCTOR,
    )?;
    Err(c.throw(error))
}

fn receiver(c: &mut Context<'_>, this: RootId) -> Result<NodeId, RootedError> {
    match node_of(c, this)? {
        Some(id) => Ok(id),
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

fn full_name(state: &State, id: NodeId) -> String {
    let mut names = Vec::new();
    let mut current = Some(id);
    while let Some(node) = current
        .map(|id| &state.tree[id])
        .filter(|node| node.kind != Kind::Root)
    {
        names.push(node.name.as_str());
        current = node.parent;
    }
    names.reverse();
    names.join(" > ")
}

pub(crate) fn context_get(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let field = data_text(c)?;
    let id = receiver(c, this)?;
    match field.as_str() {
        "name" => {
            let name = with_state(c, |state| state.tree[id].name.clone());
            Ok(c.string_rooted(&name))
        }
        "fullName" => {
            let name = with_state(c, |state| full_name(state, id));
            Ok(c.string_rooted(&name))
        }
        "filePath" => {
            let file = with_state(c, |state| {
                state.tree[ROOT]
                    .location
                    .as_ref()
                    .map(|location| location.file.clone())
            });
            Ok(match file {
                Some(file) => c.string_rooted(&file),
                None => c.undefined(),
            })
        }
        "passed" => {
            let passed = with_state(c, |state| state.tree[id].failure.is_none());
            Ok(c.boolean(passed))
        }
        "error" => Ok(c.null()),
        "signal" => signal(c, id),
        "assert" => assertions::assert(c, id),
        "mock" => mock::test_tracker(c, id),
        _ => Ok(c.undefined()),
    }
}

/// The node's AbortSignal, from an AbortController made on first read.
fn signal(c: &mut Context<'_>, id: NodeId) -> Result<RootId, RootedError> {
    if let Some(signal) = with_state(c, |state| state.tree[id].signal) {
        return Ok(signal);
    }
    let global = c.global_root()?;
    // A lazy global read by name: its initializer is linked with this read.
    let _ = crate::host::shared_vm::operation!("eventGlobalsInitialize");
    let controller = get(c, global, "AbortController")?;
    let controller = c.construct_rooted(controller, controller, &[])?;
    let signal = get(c, controller, "signal")?;
    let signal = c.retain(signal)?;
    with_state(c, |state| state.tree[id].signal = Some(signal));
    Ok(signal)
}

pub(crate) fn diagnostic(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver(c, this)?;
    let message = args.first().copied().unwrap_or_else(|| c.undefined());
    let message = c.to_string(message)?;
    with_state(c, |state| state.tree[id].diagnostics.push(message));
    Ok(c.undefined())
}

pub(crate) fn plan(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver(c, this)?;
    let count = args.first().copied().unwrap_or_else(|| c.undefined());
    let maximum = c.number(f64::from(u32::MAX));
    let count = crate::modules::util_shared_vm::validate_integer(c, count, "count", 0.0, maximum)?;
    if with_state(c, |state| state.tree[id].plan.is_some()) {
        let error = c.error_rooted("cannot set plan more than once")?;
        crate::modules::node_errors_shared_vm::decorate_error(
            c,
            error,
            crate::modules::codes::TEST_FAILURE,
        )?;
        return Err(c.throw(error));
    }
    with_state(c, |state| state.tree[id].plan = Some(count as usize));
    Ok(c.undefined())
}

pub(crate) fn run_only(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver(c, this)?;
    let enabled = match args.first().copied() {
        Some(value) => c.truthy_rooted(value)?,
        None => false,
    };
    with_state(c, |state| state.tree[id].run_only = enabled);
    Ok(c.undefined())
}

pub(crate) fn directive(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let tag = data_text(c)?;
    let id = receiver(c, this)?;
    let message = match args.first().copied() {
        Some(message) => c.string_text(message)?.unwrap_or_default(),
        None => String::new(),
    };
    let directive = if tag == "skip" {
        report::Directive::Skip(message)
    } else {
        report::Directive::Todo(message)
    };
    with_state(c, |state| state.tree[id].directive = Some(directive));
    Ok(c.undefined())
}

pub(crate) fn subtest(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver(c, this)?;
    create(c, id, Kind::Test, Override::None, args)
}

pub(crate) fn context_hook(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = receiver(c, this)?;
    add_hook(c, id, args)
}
