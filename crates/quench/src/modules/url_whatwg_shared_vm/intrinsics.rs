//! Building the `URL` and `URLSearchParams` classes and their prototypes once, at startup.
use super::*;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use quench_runtime::HostFunctionId;

/// The `URLSearchParams.prototype` methods, in Node's order, with the arguments each
/// requires (`ERR_MISSING_ARGS`) and its length.
const PARAMS_METHODS: &[(&str, MarkedOperation, usize)] = &[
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

use crate::modules::js::define_to_string_tag as tag;

/// The classes, made once: `(URL, URLSearchParams)`.
pub(crate) fn classes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    if let (Some(url), Some(params)) = (cached(c, URL_CLASS), cached(c, PARAMS_CLASS)) {
        return Ok((url, params));
    }
    c.with_startup_intrinsics(build_classes)
}

fn accessor(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    getter: RootId,
    setter: Option<RootId>,
) -> Result<(), RootedError> {
    let descriptor = c.null_object_rooted()?;
    c.assign_named_property_rooted(descriptor, "get", getter)?;
    if let Some(setter) = setter {
        c.assign_named_property_rooted(descriptor, "set", setter)?;
    }
    let yes = c.boolean(true);
    c.assign_named_property_rooted(descriptor, "enumerable", yes)?;
    c.assign_named_property_rooted(descriptor, "configurable", yes)?;
    let key = c.string_rooted(name);
    c.define_property_descriptor_rooted(target, key, descriptor)?;
    Ok(())
}

fn method(
    c: &mut Context<'_>,
    target: RootId,
    key: RootId,
    name: &str,
    operation_name: HostFunctionId,
    length: usize,
    enumerable: bool,
) -> Result<RootId, RootedError> {
    let function = c.host_function_named(operation_name, name)?;
    let length_key = c.string_rooted("length");
    let length = c.number(length as f64);
    c.define_data_property_rooted(function, length_key, length, false, false, true)?;
    c.define_data_property_rooted(target, key, function, true, enumerable, true)?;
    Ok(function)
}

fn named_method(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation_name: HostFunctionId,
    length: usize,
) -> Result<RootId, RootedError> {
    let key = c.string_rooted(name);
    method(c, target, key, name, operation_name, length, true)
}

fn custom_inspect(
    c: &mut Context<'_>,
    target: RootId,
    operation_name: HostFunctionId,
) -> Result<(), RootedError> {
    let primordials = crate::modules::util_shared_vm::primordials(c)?;
    let key = get(c, primordials, "custom")?;
    let function = c.host_function_named(operation_name, "[nodejs.util.inspect.custom]")?;
    c.define_data_property_rooted(target, key, function, true, false, true)?;
    Ok(())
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
    let key = c.string_rooted("length");
    let one = c.number(1.0);
    c.define_data_property_rooted(url, key, one, false, false, true)?;
    let prototype = get(c, url, "prototype")?;
    install_url_prototype(c, prototype)?;
    install_url_functions(c, url)?;
    Ok(url)
}

fn install_url_prototype(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    named_method(
        c,
        prototype,
        "toString",
        crate::host::shared_vm::operation!("urlToString"),
        0,
    )?;
    install_component_accessors(c, prototype)?;
    named_method(
        c,
        prototype,
        "toJSON",
        crate::host::shared_vm::operation!("urlToString"),
        0,
    )?;
    tag(c, prototype, "URL")?;
    custom_inspect(
        c,
        prototype,
        crate::host::shared_vm::operation!("urlInspect"),
    )
}

fn install_component_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (index, &(name, _, settable)) in COMPONENTS.iter().enumerate() {
        let data = c.number(index as f64);
        let getter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("urlGet"),
            &format!("get {name}"),
            data,
        )?;
        let setter = if settable {
            Some(c.host_function_named_with_data(
                crate::host::shared_vm::operation!("urlSet"),
                &format!("set {name}"),
                data,
            )?)
        } else {
            None
        };
        accessor(c, prototype, name, getter, setter)?;
    }
    Ok(())
}

/// `URL.parse`, `URL.canParse`, then the object-URL statics `Blob` adds to `URL`.
fn install_url_functions(c: &mut Context<'_>, url: RootId) -> Result<(), RootedError> {
    for (name, operation_name) in [
        ("parse", marked_operation!("urlParseStatic")),
        ("canParse", marked_operation!("urlCanParse")),
    ] {
        let function = c.host_function_named(operation_name.id(), name)?;
        let key = c.string_rooted("length");
        let one = c.number(1.0);
        c.define_data_property_rooted(function, key, one, false, false, true)?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(url, key, function, true, true, true)?;
    }
    crate::modules::blob_shared_vm::install_url_statics(c, url)
}

fn build_params_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let params = c.host_constructor_named(
        crate::host::shared_vm::operation!("urlParamsConstruct"),
        "URLSearchParams",
    )?;
    let key = c.string_rooted("length");
    let zero = c.number(0.0);
    c.define_data_property_rooted(params, key, zero, false, false, true)?;
    let params_prototype = get(c, params, "prototype")?;
    let size = c.host_function_named(
        crate::host::shared_vm::operation!("urlParamsSize"),
        "get size",
    )?;
    accessor(c, params_prototype, "size", size, None)?;
    install_params_methods(c, params_prototype)?;
    tag(c, params_prototype, "URLSearchParams")?;
    custom_inspect(
        c,
        params_prototype,
        crate::host::shared_vm::operation!("urlParamsInspect"),
    )?;
    build_iterator_prototype(c)?;
    Ok(params)
}

/// The `URLSearchParams.prototype` methods, and `[Symbol.iterator]` as its `entries`.
fn install_params_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let mut entries = None;
    for &(name, operation_name, length) in PARAMS_METHODS {
        let function = named_method(c, prototype, name, operation_name.id(), length)?;
        if name == "entries" {
            entries = Some(function);
        }
    }
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let iterator = get(c, symbol, "iterator")?;
    if let Some(entries) = entries {
        c.define_data_property_rooted(prototype, iterator, entries, true, false, true)?;
    }
    Ok(())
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
    named_method(
        c,
        iterator_prototype,
        "next",
        crate::host::shared_vm::operation!("urlParamsIteratorNext"),
        0,
    )?;
    tag(c, iterator_prototype, "URLSearchParams Iterator")?;
    custom_inspect(
        c,
        iterator_prototype,
        crate::host::shared_vm::operation!("urlParamsIteratorInspect"),
    )?;
    cache(c, ITERATOR_PROTOTYPE, iterator_prototype)?;
    Ok(())
}
