//! Building the `URL` and `URLSearchParams` classes and their prototypes once, at startup.
use super::*;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{Accessor, AccessorName, Attrs, DataValue, FunctionName, Key, Member, Method, MethodData, WellKnown, install_members, plain_method_keyed};

/// The `URLSearchParams.prototype` methods, in Node's order, with the arguments each
/// requires (`ERR_MISSING_ARGS`) and its length.
const PARAMS_METHODS: &[(&str, MarkedOperation, u8)] = &[
    ("append", marked_operation!("urlParamsAppend"), 2),
    ("delete", marked_operation!("urlParamsDelete"), 1),
    ("get", marked_operation!("urlParamsGet"), 1),
    ("getAll", marked_operation!("urlParamsGetAll"), 1),
    ("has", marked_operation!("urlParamsHas"), 1),
    ("set", marked_operation!("urlParamsSet"), 2),
    ("sort", marked_operation!("urlParamsSort"), 0),
    ("entries", marked_operation!("urlParamsEntries"), 0),
    ("forEach", marked_operation!("urlParamsForEach"), 1),
    ("keys", marked_operation!("urlParamsKeys"), 0),
    ("values", marked_operation!("urlParamsValues"), 0),
    ("toString", marked_operation!("urlParamsToString"), 0),
];

/// A plain method member taking `length` arguments.
fn plain_method(name: &'static str, operation: MarkedOperation, length: u8) -> Member {
    Member::Method(Method::named(name, operation, MethodData::Plain).with_length(length))
}

/// `URLSearchParams.prototype.size`, a getter alone named `get size`.
const PARAMS_SIZE: [Member; 1] = [Member::Accessor(Accessor {
    key: Key::Name("size"),
    getter: marked_operation!("urlParamsSize"),
    setter: None,
    getter_data: MethodData::Plain,
    setter_data: MethodData::Plain,
    naming: AccessorName::Exact("get size"),
})];

/// A constructor's `length`, configurable only.
fn constructor_length(
    c: &mut Context<'_>,
    constructor: RootId,
    length: f64,
) -> Result<(), RootedError> {
    let member = Member::Data(Key::Name("length"), DataValue::Number(length));
    install_members(c, constructor, &[member], Attrs::CONFIGURABLE, &[])
}

/// The `Symbol.toStringTag` of a class prototype.
fn tag(c: &mut Context<'_>, prototype: RootId, text: &'static str) -> Result<(), RootedError> {
    let member = Member::Data(Key::Symbol(WellKnown::ToStringTag), DataValue::Text(text));
    install_members(c, prototype, &[member], Attrs::CONFIGURABLE, &[])
}

/// The classes, made once: `(URL, URLSearchParams)`.
pub(crate) fn classes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    if let (Some(url), Some(params)) = (cached(c, URL_CLASS), cached(c, PARAMS_CLASS)) {
        return Ok((url, params));
    }
    c.with_startup_intrinsics(build_classes)
}

/// `[util.inspect.custom]`, named `[nodejs.util.inspect.custom]`, on a prototype.
fn custom_inspect(
    c: &mut Context<'_>,
    target: RootId,
    operation: MarkedOperation,
) -> Result<(), RootedError> {
    let primordials = crate::modules::util_shared_vm::primordials(c)?;
    let key = get(c, primordials, "custom")?;
    let member = plain_method_keyed(
        Key::Rooted(key),
        operation,
        FunctionName::Exact("[nodejs.util.inspect.custom]"),
    );
    install_members(c, target, &[member], Attrs::HIDDEN, &[])
}

fn build_classes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let url = build_url_class(c)?;
    let params = build_params_class(c)?;
    let url = cache(c, URL_CLASS, url)?;
    let params = cache(c, PARAMS_CLASS, params)?;
    Ok((url, params))
}

fn build_url_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let url =
        c.host_constructor_named(crate::host::shared_vm::operation!("urlConstruct"), "URL")?;
    constructor_length(c, url, 1.0)?;
    let prototype = get(c, url, "prototype")?;
    install_url_prototype(c, prototype)?;
    install_url_functions(c, url)?;
    Ok(url)
}

fn install_url_prototype(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let to_string = plain_method("toString", marked_operation!("urlToString"), 0);
    install_members(c, prototype, &[to_string], Attrs::ENUMERABLE, &[])?;
    install_component_accessors(c, prototype)?;
    let to_json = plain_method("toJSON", marked_operation!("urlToString"), 0);
    install_members(c, prototype, &[to_json], Attrs::ENUMERABLE, &[])?;
    tag(c, prototype, "URL")?;
    custom_inspect(c, prototype, marked_operation!("urlInspect"))
}

/// The URL component accessors, in `COMPONENTS` order: each getter reads its component by
/// index, and a setter is installed only for the settable ones.
fn install_component_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let members: Vec<Member> = COMPONENTS
        .iter()
        .enumerate()
        .map(|(index, &(name, _, settable))| {
            let setter = settable.then_some(marked_operation!("urlSet"));
            Member::accessor(name, marked_operation!("urlGet"), setter, index as f64)
        })
        .collect();
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}

/// `URL.parse`, `URL.canParse`, then the object-URL statics `Blob` adds to `URL`.
fn install_url_functions(c: &mut Context<'_>, url: RootId) -> Result<(), RootedError> {
    let statics = [
        plain_method("parse", marked_operation!("urlParseStatic"), 1),
        plain_method("canParse", marked_operation!("urlCanParse"), 1),
    ];
    install_members(c, url, &statics, Attrs::ENUMERABLE, &[])?;
    crate::modules::blob_shared_vm::install_url_statics(c, url)
}

fn build_params_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let params = c.host_constructor_named(
        crate::host::shared_vm::operation!("urlParamsConstruct"),
        "URLSearchParams",
    )?;
    constructor_length(c, params, 0.0)?;
    let params_prototype = get(c, params, "prototype")?;
    install_members(c, params_prototype, &PARAMS_SIZE, Attrs::ENUMERABLE, &[])?;
    install_params_methods(c, params_prototype)?;
    tag(c, params_prototype, "URLSearchParams")?;
    custom_inspect(c, params_prototype, marked_operation!("urlParamsInspect"))?;
    build_iterator_prototype(c)?;
    Ok(params)
}

/// The `URLSearchParams.prototype` methods, and `[Symbol.iterator]` as its `entries`.
fn install_params_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let mut members: Vec<Member> = PARAMS_METHODS
        .iter()
        .map(|&(name, operation, length)| plain_method(name, operation, length))
        .collect();
    let entries = PARAMS_METHODS
        .iter()
        .position(|&(name, _, _)| name == "entries");
    if let Some(entries) = entries {
        members.push(Member::Alias(
            Key::Symbol(WellKnown::Iterator),
            entries,
            Attrs::HIDDEN,
        ));
    }
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}

/// `%URLSearchParamsIteratorPrototype%`: inherits from the array iterator prototype.
fn build_iterator_prototype(c: &mut Context<'_>) -> Result<(), RootedError> {
    let iterator_prototype = c.object_rooted()?;
    let array = c.array_rooted(&[])?;
    let values = get(c, array, "values")?;
    let array_iterator = c.call_rooted(values, array, &[])?;
    let array_iterator_prototype = c.prototype_rooted(array_iterator)?;
    let base = c.prototype_rooted(array_iterator_prototype)?;
    c.set_prototype_rooted(iterator_prototype, base)?;
    let next = plain_method("next", marked_operation!("urlParamsIteratorNext"), 0);
    install_members(c, iterator_prototype, &[next], Attrs::ENUMERABLE, &[])?;
    tag(c, iterator_prototype, "URLSearchParams Iterator")?;
    custom_inspect(
        c,
        iterator_prototype,
        marked_operation!("urlParamsIteratorInspect"),
    )?;
    cache(c, ITERATOR_PROTOTYPE, iterator_prototype)?;
    Ok(())
}
