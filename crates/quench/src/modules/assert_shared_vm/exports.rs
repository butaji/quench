//! The `assert` module's surface: its assertion functions, `AssertionError`, `Assert` with its
//! options symbol, and `assert.strict`.
use super::error_object::error_class;
use super::{Assertion, DEFAULT_DIFF, cache, cached};
use crate::modules::js::{Context, arg, get, is_undefined, put};
use quench_runtime::{RootId, RootedError};

const MODULE_KEY: &str = "\0builtin:assert/module";
/// The module's members after `AssertionError`, in Node's order.
const MEMBERS: [Assertion; 18] = [
    Assertion::Ok,
    Assertion::Fail,
    Assertion::Equal,
    Assertion::NotEqual,
    Assertion::DeepEqual,
    Assertion::NotDeepEqual,
    Assertion::DeepStrictEqual,
    Assertion::NotDeepStrictEqual,
    Assertion::StrictEqual,
    Assertion::NotStrictEqual,
    Assertion::PartialDeepStrictEqual,
    Assertion::Match,
    Assertion::DoesNotMatch,
    Assertion::Throws,
    Assertion::Rejects,
    Assertion::DoesNotThrow,
    Assertion::DoesNotReject,
    Assertion::IfError,
];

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

/// `assert.strict`'s loose names and the strict assertions they become.
const STRICT_ALIASES: [(&str, Assertion); 4] = [
    ("equal", Assertion::StrictEqual),
    ("deepEqual", Assertion::DeepStrictEqual),
    ("notEqual", Assertion::NotStrictEqual),
    ("notDeepEqual", Assertion::NotDeepStrictEqual),
];

fn assertion_function(c: &mut Context<'_>, assertion: Assertion) -> Result<RootId, RootedError> {
    let data = c.number(assertion.code());
    let function = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("assertCall"),
        assertion.name(),
        data,
    )?;
    let length = c.number(assertion.length());
    c.define_named_data_property_rooted(function, "length", length, false, false, true)?;
    Ok(function)
}

/// The `assert` module, built once.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(module) = cached(c, MODULE_KEY) {
        return Ok(module);
    }
    let error_class = error_class(c)?;
    let mut functions = Vec::with_capacity(MEMBERS.len());
    for assertion in MEMBERS {
        functions.push((assertion, assertion_function(c, assertion)?));
    }
    let module = functions[0].1;
    let class = assert_class(c, &functions)?;
    put(c, module, "AssertionError", error_class)?;
    for &(assertion, function) in &functions {
        put(c, module, assertion.name(), function)?;
    }
    let strict = assertion_function(c, Assertion::Strict)?;
    put(c, strict, "AssertionError", error_class)?;
    for &(assertion, function) in &functions {
        let alias = STRICT_ALIASES
            .iter()
            .find(|(name, _)| *name == assertion.name())
            .map(|&(_, target)| target);
        let function = match alias {
            Some(target) => functions
                .iter()
                .find(|(candidate, _)| *candidate == target)
                .map(|&(_, function)| function)
                .unwrap_or(function),
            None => function,
        };
        put(c, strict, assertion.name(), function)?;
    }
    put(c, strict, ASSERT_CLASS, class)?;
    put(c, strict, "strict", strict)?;
    put(c, module, "strict", strict)?;
    put(c, module, ASSERT_CLASS, class)?;
    cache(c, MODULE_KEY, module)?;
    Ok(module)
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
    let length = c.number(1.0);
    c.define_named_data_property_rooted(class, "length", length, false, false, true)?;
    let prototype = get(c, class, "prototype")?;
    for assertion in PROTOTYPE_MEMBERS {
        let function = match functions
            .iter()
            .find(|(candidate, _)| *candidate == assertion && assertion != Assertion::Ok)
        {
            Some(&(_, function)) => function,
            None => assertion_function(c, assertion)?,
        };
        c.define_named_data_property_rooted(
            prototype,
            assertion.name(),
            function,
            true,
            false,
            true,
        )?;
    }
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
    c.define_data_property_rooted(instance, symbol, options, false, false, false)?;
    let strict = get(c, options, "strict")?;
    if c.truthy_rooted(strict)? {
        for (loose, aliased) in STRICT_ALIASES {
            let function = get(c, instance, aliased.name())?;
            put(c, instance, loose, function)?;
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
