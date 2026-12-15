//! `util.MIMEType` and `util.MIMEParams` (lib/internal/mime.js) in Rust. A MIME type keeps
//! its type, subtype and parameters in private slots; parameters keep their ordered
//! name/value list (alternating strings).
use super::private_slots as slots;
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member, Method, MethodData, WellKnown, install_members,
};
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

/// The `TYPE_MEMBERS` index of `essence`, the one getter derived from the stored type and subtype.
const ESSENCE_FIELD: usize = 2;
/// The constructor `length` of `MIMEType`.
const LENGTH_ONE: [Member; 1] = [Member::Data(Key::Name("length"), DataValue::Number(1.0))];
/// The constructor `length` of `MIMEParams`.
const LENGTH_ZERO: [Member; 1] = [Member::Data(Key::Name("length"), DataValue::Number(0.0))];
/// The list entries one parameter takes: its name and its value.
const NAME_VALUE_WIDTH: usize = 2;

/// The `MIMEType` prototype in Node's order: the accessors (their data is the index in this
/// table, `ESSENCE_FIELD` among them), `toString`, and `toJSON` as the same function.
const TYPE_MEMBERS: [Member; 6] = [
    Member::accessor(
        "type",
        crate::host::shared_vm::marked_operation!("mimeTypeGet"),
        Some(crate::host::shared_vm::marked_operation!("mimeTypeSet")),
        0.0,
    ),
    Member::accessor(
        "subtype",
        crate::host::shared_vm::marked_operation!("mimeTypeGet"),
        Some(crate::host::shared_vm::marked_operation!("mimeTypeSet")),
        1.0,
    ),
    Member::accessor(
        "essence",
        crate::host::shared_vm::marked_operation!("mimeTypeGet"),
        None,
        2.0,
    ),
    Member::accessor(
        "params",
        crate::host::shared_vm::marked_operation!("mimeTypeGet"),
        None,
        3.0,
    ),
    Member::Method(
        Method::named(
            "toString",
            crate::host::shared_vm::marked_operation!("mimeTypeToString"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Alias(Key::Name("toJSON"), 4, Attrs::ENUMERABLE),
];

/// The `MIMEParams` prototype in Node's order, with `toJSON` as `toString` and
/// `Symbol.iterator` as `entries`.
const PARAMS_MEMBERS: [Member; 10] = [
    Member::Method(
        Method::named(
            "delete",
            crate::host::shared_vm::marked_operation!("mimeParamsDelete"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "get",
            crate::host::shared_vm::marked_operation!("mimeParamsGet"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "has",
            crate::host::shared_vm::marked_operation!("mimeParamsHas"),
            MethodData::Plain,
        )
        .with_length(1),
    ),
    Member::Method(
        Method::named(
            "set",
            crate::host::shared_vm::marked_operation!("mimeParamsSet"),
            MethodData::Plain,
        )
        .with_length(2),
    ),
    Member::Method(
        Method::named(
            "entries",
            crate::host::shared_vm::marked_operation!("mimeParamsEntries"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Method(
        Method::named(
            "keys",
            crate::host::shared_vm::marked_operation!("mimeParamsKeys"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Method(
        Method::named(
            "values",
            crate::host::shared_vm::marked_operation!("mimeParamsValues"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Method(
        Method::named(
            "toString",
            crate::host::shared_vm::marked_operation!("mimeParamsToString"),
            MethodData::Plain,
        )
        .with_length(0),
    ),
    Member::Alias(Key::Name("toJSON"), 7, Attrs::ENUMERABLE),
    Member::Alias(Key::Symbol(WellKnown::Iterator), 4, Attrs::HIDDEN),
];

type Pairs = Vec<(String, String)>;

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
    install_members(c, mime, &LENGTH_ONE, Attrs::CONFIGURABLE, &[])?;
    let prototype = c.get_named_property_rooted(mime, "prototype")?;
    install_members(c, prototype, &TYPE_MEMBERS, Attrs::HIDDEN, &[])?;
    Ok(mime)
}

/// The `MIMEParams` constructor, its methods, and the class cached for `new MIMEType`.
fn define_mime_params(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let params = c.host_constructor_named(
        crate::host::shared_vm::operation!("mimeParamsConstruct"),
        "MIMEParams",
    )?;
    install_members(c, params, &LENGTH_ZERO, Attrs::CONFIGURABLE, &[])?;
    let params_prototype = c.get_named_property_rooted(params, "prototype")?;
    install_members(c, params_prototype, &PARAMS_MEMBERS, Attrs::HIDDEN, &[])?;
    let cached = c.retain(params)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(PARAMS_CLASS.to_owned(), cached);
    Ok(params)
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

/// A MIMEType accessor's getter; its data is its `TYPE_MEMBERS` index.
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
