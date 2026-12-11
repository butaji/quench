//! `util.MIMEType` and `util.MIMEParams` (lib/internal/mime.js) in Rust. A MIME type keeps
//! its type, subtype and parameters in private slots; parameters keep their ordered
//! name/value list (alternating strings).
use super::private_slots as slots;
use crate::modules::js::{Context, node_state};
use quench_runtime::{RootId, RootedError};

#[path = "util_mime_shared_vm/params.rs"]
mod params;
#[path = "util_mime_shared_vm/parse.rs"]
mod parse;

use params::serialize;
pub(crate) use params::{
    construct_params, params_delete, params_entries, params_get, params_has, params_keys,
    params_set, params_to_string, params_values,
};
use parse::{invalid_index, parse_params, parse_type, quoted_string, syntax_error, token};

const TYPE_SLOT: &str = "\0node/mime/type";

const SUBTYPE_SLOT: &str = "\0node/mime/subtype";

const PARAMS_SLOT: &str = "\0node/mime/params";

const LIST_SLOT: &str = "\0node/mime/list";

const PARAMS_CLASS: &str = "\0node/mime/MIMEParams";

/// HTTP whitespace, which surrounds types and parameters.
const WHITESPACE: &[char] = &['\r', '\n', '\t', ' '];

/// The `ACCESSORS` index of `essence`, the one getter derived from the stored type and subtype.
const ESSENCE_FIELD: usize = 2;
/// The list entries one parameter takes: its name and its value.
const NAME_VALUE_WIDTH: usize = 2;

/// The MIMEType accessors in prototype order, and whether each has a setter.
const ACCESSORS: &[(&str, bool)] = &[
    ("type", true),
    ("subtype", true),
    ("essence", false),
    ("params", false),
];

/// The MIMEParams methods in prototype order, with their lengths.
const PARAMS_METHODS: &[(&str, crate::host::shared_vm::MarkedOperation, f64)] = &[
    (
        "delete",
        crate::host::shared_vm::marked_operation!("mimeParamsDelete"),
        1.0,
    ),
    (
        "get",
        crate::host::shared_vm::marked_operation!("mimeParamsGet"),
        1.0,
    ),
    (
        "has",
        crate::host::shared_vm::marked_operation!("mimeParamsHas"),
        1.0,
    ),
    (
        "set",
        crate::host::shared_vm::marked_operation!("mimeParamsSet"),
        2.0,
    ),
    (
        "entries",
        crate::host::shared_vm::marked_operation!("mimeParamsEntries"),
        0.0,
    ),
    (
        "keys",
        crate::host::shared_vm::marked_operation!("mimeParamsKeys"),
        0.0,
    ),
    (
        "values",
        crate::host::shared_vm::marked_operation!("mimeParamsValues"),
        0.0,
    ),
    (
        "toString",
        crate::host::shared_vm::marked_operation!("mimeParamsToString"),
        0.0,
    ),
];

type Pairs = Vec<(String, String)>;

fn define_method(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    length: f64,
) -> Result<RootId, RootedError> {
    let function = c.host_function_named(operation, name)?;
    let key = c.string_rooted("length");
    let length = c.number(length);
    c.define_data_property_rooted(function, key, length, false, false, true)?;
    let key = c.string_rooted(name);
    c.define_data_property_rooted(target, key, function, true, false, true)?;
    Ok(function)
}

/// `(MIMEType, MIMEParams)`.
pub(crate) fn classes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let mime = define_mime_type(c)?;
    let params = define_mime_params(c)?;
    Ok((mime, params))
}

/// The `MIMEType` constructor, its accessors, `toString` and `toJSON`.
fn define_mime_type(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let mime = c.host_constructor_named(
        crate::host::shared_vm::operation!("mimeTypeConstruct"),
        "MIMEType",
    )?;
    let key = c.string_rooted("length");
    let one = c.number(1.0);
    c.define_data_property_rooted(mime, key, one, false, false, true)?;
    let prototype = c.get_named_property_rooted(mime, "prototype")?;
    define_accessors(c, prototype)?;
    let to_string = define_method(
        c,
        prototype,
        "toString",
        crate::host::shared_vm::operation!("mimeTypeToString"),
        0.0,
    )?;
    let key = c.string_rooted("toJSON");
    c.define_data_property_rooted(prototype, key, to_string, true, true, true)?;
    Ok(mime)
}

/// The `ACCESSORS`: getters over the slots, and setters where the table has one.
fn define_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (index, &(name, settable)) in ACCESSORS.iter().enumerate() {
        let data = c.number(index as f64);
        let descriptor = c.null_object_rooted()?;
        let getter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("mimeTypeGet"),
            &format!("get {name}"),
            data,
        )?;
        c.assign_named_property_rooted(descriptor, "get", getter)?;
        if settable {
            let setter = c.host_function_named_with_data(
                crate::host::shared_vm::operation!("mimeTypeSet"),
                &format!("set {name}"),
                data,
            )?;
            c.assign_named_property_rooted(descriptor, "set", setter)?;
        }
        let no = c.boolean(false);
        let yes = c.boolean(true);
        c.assign_named_property_rooted(descriptor, "enumerable", no)?;
        c.assign_named_property_rooted(descriptor, "configurable", yes)?;
        let key = c.string_rooted(name);
        c.define_property_descriptor_rooted(prototype, key, descriptor)?;
    }
    Ok(())
}

/// The `MIMEParams` constructor, its methods, and the class cached for `new MIMEType`.
fn define_mime_params(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let params = c.host_constructor_named(
        crate::host::shared_vm::operation!("mimeParamsConstruct"),
        "MIMEParams",
    )?;
    let key = c.string_rooted("length");
    let zero = c.number(0.0);
    c.define_data_property_rooted(params, key, zero, false, false, true)?;
    let params_prototype = c.get_named_property_rooted(params, "prototype")?;
    define_params_methods(c, params_prototype)?;
    let cached = c.retain(params)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(PARAMS_CLASS.to_owned(), cached);
    Ok(params)
}

/// The `PARAMS_METHODS`, with `toJSON` as `toString` and `Symbol.iterator` as `entries`.
fn define_params_methods(c: &mut Context<'_>, params_prototype: RootId) -> Result<(), RootedError> {
    let mut entries = None;
    let mut to_string = None;
    for &(name, operation_name, length) in PARAMS_METHODS {
        let function = define_method(c, params_prototype, name, operation_name.id(), length)?;
        match name {
            "entries" => entries = Some(function),
            "toString" => to_string = Some(function),
            _ => {}
        }
    }
    if let Some(to_string) = to_string {
        let key = c.string_rooted("toJSON");
        c.define_data_property_rooted(params_prototype, key, to_string, true, true, true)?;
    }
    if let Some(entries) = entries {
        let global = c.global_root()?;
        let symbol = c.get_named_property_rooted(global, "Symbol")?;
        let iterator = c.get_named_property_rooted(symbol, "iterator")?;
        c.define_data_property_rooted(params_prototype, iterator, entries, true, false, true)?;
    }
    Ok(())
}

fn store(c: &mut Context<'_>, params: RootId, pairs: &Pairs) -> Result<(), RootedError> {
    let mut values = Vec::with_capacity(pairs.len() * NAME_VALUE_WIDTH);
    for (name, value) in pairs {
        values.push(c.string_rooted(name));
        values.push(c.string_rooted(value));
    }
    let list = c.array_rooted(&values)?;
    slots::write(c, params, LIST_SLOT, list)
}

fn this_pairs(c: &mut Context<'_>, this: RootId) -> Result<Pairs, RootedError> {
    let Some(list) = slots::read(c, this, LIST_SLOT)? else {
        let error = c.type_error_rooted("Receiver must be an instance of class MIMEParams")?;
        return Err(c.throw(error));
    };
    let values = c.array_like_values_rooted(list)?;
    let mut pairs = Vec::with_capacity(values.len() / NAME_VALUE_WIDTH);
    for [name, value] in values.as_chunks::<NAME_VALUE_WIDTH>().0 {
        pairs.push((c.to_string(*name)?, c.to_string(*value)?));
    }
    Ok(pairs)
}

/// `new MIMEType(string)`.
pub(crate) fn construct_type(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let input = args.first().copied().unwrap_or(undefined);
    let text = super::url_whatwg_shared_vm::usv_string(c, input)?;
    let (kind, subtype, parameters) = match parse_type(&text) {
        Ok(parsed) => parsed,
        Err((production, index)) => return Err(syntax_error(c, production, &text, index)?),
    };
    let kind = c.string_rooted(&kind);
    slots::write(c, this, TYPE_SLOT, kind)?;
    let subtype = c.string_rooted(&subtype);
    slots::write(c, this, SUBTYPE_SLOT, subtype)?;
    let class = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(PARAMS_CLASS)
        .copied()
        .ok_or_else(|| RootedError::host("MIMEParams class missing"))?;
    let params = c.construct_rooted(class, class, &[])?;
    store(c, params, &parse_params(&text[parameters..]))?;
    slots::write(c, this, PARAMS_SLOT, params)?;
    Ok(this)
}

fn this_field(c: &mut Context<'_>, this: RootId, slot: &str) -> Result<RootId, RootedError> {
    match slots::read(c, this, slot)? {
        Some(value) => Ok(value),
        None => {
            let error = c.type_error_rooted("Receiver must be an instance of class MIMEType")?;
            Err(c.throw(error))
        }
    }
}

fn essence(c: &mut Context<'_>, this: RootId) -> Result<String, RootedError> {
    let kind = this_field(c, this, TYPE_SLOT)?;
    let subtype = this_field(c, this, SUBTYPE_SLOT)?;
    Ok(format!("{}/{}", c.to_string(kind)?, c.to_string(subtype)?))
}

/// A MIMEType accessor's getter; its data is its `ACCESSORS` index.
pub(crate) fn get_field(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    match c.to_number(data)? as usize {
        0 => this_field(c, this, TYPE_SLOT),
        1 => this_field(c, this, SUBTYPE_SLOT),
        ESSENCE_FIELD => {
            let essence = essence(c, this)?;
            Ok(c.string_rooted(&essence))
        }
        _ => this_field(c, this, PARAMS_SLOT),
    }
}

/// The `type` and `subtype` setters.
pub(crate) fn set_field(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let (production, slot) = if c.to_number(data)? == 0.0 {
        ("type", TYPE_SLOT)
    } else {
        ("subtype", SUBTYPE_SLOT)
    };
    this_field(c, this, slot)?;
    let undefined = c.undefined();
    let value = args.first().copied().unwrap_or(undefined);
    let text = super::url_whatwg_shared_vm::usv_string(c, value)?;
    let invalid = invalid_index(&text, token);
    if text.is_empty() || invalid.is_some() {
        return Err(syntax_error(c, production, &text, invalid)?);
    }
    let lower = c.string_rooted(&text.to_ascii_lowercase());
    slots::write(c, this, slot, lower)?;
    Ok(undefined)
}

pub(crate) fn type_to_string(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let mut text = essence(c, this)?;
    let params = this_field(c, this, PARAMS_SLOT)?;
    let pairs = this_pairs(c, params)?;
    if !pairs.is_empty() {
        text.push(';');
        text.push_str(&serialize(&pairs));
    }
    Ok(c.string_rooted(&text))
}
