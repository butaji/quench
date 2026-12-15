//! The `assert` module's surface: its assertion functions, `AssertionError`, `Assert` with its
//! options symbol, and `assert.strict`.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::error_object::error_class;
use super::{Assertion, DEFAULT_DIFF, cache, cached};
use crate::modules::js::{Context, arg, get, is_undefined, put};
use quench_runtime::{RootId, RootedError};

const MODULE_KEY: &str = "\0builtin:assert/module";
/// `Assert.prototype`'s methods, in Node's order; its `ok` is its own function.
const PROTOTYPE_MEMBERS: [Assertion; 18] = [
    Assertion::Fail,
    Assertion::Ok,
    Assertion::Equal,
    Assertion::NotEqual,
    Assertion::DeepEqual,
    Assertion::NotDeepEqual,
    Assertion::DeepStrictEqual,
    Assertion::NotDeepStrictEqual,
    Assertion::StrictEqual,
    Assertion::NotStrictEqual,
    Assertion::PartialDeepStrictEqual,
    Assertion::Throws,
    Assertion::Rejects,
    Assertion::DoesNotThrow,
    Assertion::DoesNotReject,
    Assertion::IfError,
    Assertion::Match,
    Assertion::DoesNotMatch,
];

/// The diffs `new Assert({ diff })` accepts.
const DIFFS: [&str; 2] = [DEFAULT_DIFF, "full"];
/// The description of `Assert` instances' options symbol (`kOptions`).
const OPTIONS_DESCRIPTION: &str = "options";
const OPTIONS_KEY: &str = "\0builtin:assert/kOptions";
const ASSERT_CLASS: &str = "Assert";

/// `assert.strict`'s loose assertions and the strict ones they become.
const STRICT_ALIASES: [(Assertion, Assertion); 4] = [
    (Assertion::Equal, Assertion::StrictEqual),
    (Assertion::DeepEqual, Assertion::DeepStrictEqual),
    (Assertion::NotEqual, Assertion::NotStrictEqual),
    (Assertion::NotDeepEqual, Assertion::NotDeepStrictEqual),
];

/// The assertion `assert.strict` holds under `assertion`'s name.
fn strict_form(assertion: Assertion) -> Assertion {
    STRICT_ALIASES
        .iter()
        .find(|(loose, _)| *loose == assertion)
        .map_or(assertion, |&(_, strict)| strict)
}

fn assertion_function(c: &mut Context<'_>, assertion: Assertion) -> Result<RootId, RootedError> {
    let data = c.number(assertion.code());
    let function = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("assertCall"),
        assertion.name(),
        data,
    )?;
    set_length(c, function, assertion.length())?;
    Ok(function)
}

/// Defines a function's own `length`: configurable only, as functions report it.
fn set_length(c: &mut Context<'_>, function: RootId, length: f64) -> Result<(), RootedError> {
    let member = Member::Data(Key::Name("length"), DataValue::Number(length));
    install_members(c, function, &[member], Attrs::CONFIGURABLE, &[])
}

/// The `assert` module, built once.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(module) = cached(c, MODULE_KEY) {
        return Ok(module);
    }
    let error_class = error_class(c)?;
    // The module's members are every assertion but `strict`, in Node's order.
    let members = Assertion::ALL
        .into_iter()
        .filter(|assertion| *assertion != Assertion::Strict);
    let mut functions = Vec::with_capacity(Assertion::ALL.len() - 1);
    for assertion in members {
        functions.push((assertion, assertion_function(c, assertion)?));
    }
    let module = functions[0].1;
    let class = assert_class(c, &functions)?;
    put(c, module, "AssertionError", error_class)?;
    for &(assertion, function) in &functions {
        put(c, module, assertion.name(), function)?;
    }
    let strict = strict_object(c, &functions, error_class, class)?;
    put(c, module, "strict", strict)?;
    put(c, module, ASSERT_CLASS, class)?;
    cache(c, MODULE_KEY, module)?;
    Ok(module)
}

/// `assert.strict`: the module's assertions under their names, each loose one in its strict form.
fn strict_object(
    c: &mut Context<'_>,
    functions: &[(Assertion, RootId)],
    error_class: RootId,
    class: RootId,
) -> Result<RootId, RootedError> {
    let strict = assertion_function(c, Assertion::Strict)?;
    put(c, strict, "AssertionError", error_class)?;
    for &(assertion, own) in functions {
        let form = strict_form(assertion);
        let function = functions
            .iter()
            .find(|(candidate, _)| *candidate == form)
            .map_or(own, |&(_, function)| function);
        put(c, strict, assertion.name(), function)?;
    }
    put(c, strict, ASSERT_CLASS, class)?;
    put(c, strict, "strict", strict)?;
    Ok(strict)
}

/// `Assert`, whose prototype carries the module's assertions (and an `ok` of its own).
fn assert_class(
    c: &mut Context<'_>,
    functions: &[(Assertion, RootId)],
) -> Result<RootId, RootedError> {
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("assertAssert"),
        ASSERT_CLASS,
    )?;
    set_length(c, class, 1.0)?;
    let prototype = get(c, class, "prototype")?;
    let mut members = Vec::with_capacity(PROTOTYPE_MEMBERS.len());
    let mut values = Vec::with_capacity(PROTOTYPE_MEMBERS.len());
    for assertion in PROTOTYPE_MEMBERS {
        let function = match functions
            .iter()
            .find(|(candidate, _)| *candidate == assertion && assertion != Assertion::Ok)
        {
            Some(&(_, function)) => function,
            None => assertion_function(c, assertion)?,
        };
        values.push(function);
        members.push(Member::Data(
            Key::Name(assertion.name()),
            DataValue::Capture(values.len() - 1),
        ));
    }
    install_members(c, prototype, &members, Attrs::HIDDEN, &values)?;
    Ok(class)
}

fn options_symbol(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(symbol) = cached(c, OPTIONS_KEY) {
        return Ok(symbol);
    }
    let symbol = c.symbol_rooted(Some(OPTIONS_DESCRIPTION));
    cache(c, OPTIONS_KEY, symbol)?;
    Ok(symbol)
}

/// `Class constructor Assert cannot be invoked without `new``, the `TypeError` thrown.
fn missing_new_call(c: &mut Context<'_>) -> Result<RootedError, RootedError> {
    let error = c.type_error_rooted("Class constructor Assert cannot be invoked without `new`")?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::CONSTRUCT_CALL_REQUIRED,
    )?;
    Ok(c.throw(error))
}

/// The options object `Object.assign({ strict: true }, given)`.
fn assigned_options(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let options = c.null_object_rooted()?;
    let strict = c.boolean(true);
    put(c, options, "strict", strict)?;
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let assign = get(c, object, "assign")?;
    let given = arg(c, args, 0);
    c.call_rooted(assign, object, &[options, given])?;
    Ok(options)
}

/// `options.diff`, when given, must be one of `DIFFS`.
fn check_diff(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    let diff = get(c, options, "diff")?;
    if is_undefined(c, diff)
        || DIFFS
            .iter()
            .any(|name| c.string_text(diff).ok().flatten().as_deref() == Some(name))
    {
        return Ok(());
    }
    let allowed = DIFFS.map(|name| format!("'{name}'")).join(", ");
    Err(crate::modules::util_shared_vm::argument_value_error(
        c,
        diff,
        "options.diff",
        &format!("must be one of: {allowed}"),
    )?)
}

/// `new Assert(options)`: the options over `{ strict: true }`, a valid `diff`, and with
/// `strict` the loose assertions replaced by the strict ones.
pub(crate) fn assert_constructor(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(target) = c.new_target_rooted() else {
        return Err(missing_new_call(c)?);
    };
    let options = assigned_options(c, args)?;
    check_diff(c, options)?;
    let prototype = get(c, target, "prototype")?;
    let instance = c.object_rooted()?;
    c.set_prototype_rooted(instance, prototype)?;
    let error_class = error_class(c)?;
    put(c, instance, "AssertionError", error_class)?;
    let symbol = options_symbol(c)?;
    let options_member = Member::Data(Key::Rooted(symbol), DataValue::Capture(0));
    install_members(c, instance, &[options_member], Attrs::of(&[]), &[options])?;
    let strict = get(c, options, "strict")?;
    if c.truthy_rooted(strict)? {
        for (loose, strict) in STRICT_ALIASES {
            let function = get(c, instance, strict.name())?;
            put(c, instance, loose.name(), function)?;
        }
    }
    Ok(instance)
}

/// The receiver's `diff` option, undefined unless it is an `Assert` given one.
pub(super) fn receiver_diff(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    if !c.is_object_rooted(receiver)? {
        return Ok(c.undefined());
    }
    let symbol = options_symbol(c)?;
    let options = c.get_property_rooted(receiver, symbol)?;
    if !c.is_object_rooted(options)? {
        return Ok(c.undefined());
    }
    get(c, options, "diff")
}

/// `assert/strict`.
pub(crate) fn strict_module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = module(c)?;
    get(c, module, "strict")
}

/// The module's function for `assertion`, the stack's start.
pub(super) fn function_of(
    c: &mut Context<'_>,
    assertion: Assertion,
) -> Result<RootId, RootedError> {
    let module = module(c)?;
    if assertion == Assertion::Strict {
        return get(c, module, "strict");
    }
    get(c, module, assertion.name())
}
