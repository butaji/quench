//! A value's header text: `getPrefix`, `getIteratorBraces`, `getFunctionBase`, `getClassBase`,
//! `getBoxedBase`, and the constructor name a typed array's tag reports.

use super::entries::array_index;
use super::options::Stylize;
use super::*;
use quench_runtime::{BuiltinBrand, BuiltinData};

/// The typed array constructors `Symbol.toStringTag` names, by brand. Other brands are
/// `Uint8Array`.
const TYPED_ARRAY_NAMES: [(BuiltinBrand, &str); 11] = [
    (BuiltinBrand::Int8Array, "Int8Array"),
    (BuiltinBrand::Uint8ClampedArray, "Uint8ClampedArray"),
    (BuiltinBrand::Int16Array, "Int16Array"),
    (BuiltinBrand::Uint16Array, "Uint16Array"),
    (BuiltinBrand::Int32Array, "Int32Array"),
    (BuiltinBrand::Uint32Array, "Uint32Array"),
    (BuiltinBrand::Float16Array, "Float16Array"),
    (BuiltinBrand::Float32Array, "Float32Array"),
    (BuiltinBrand::Float64Array, "Float64Array"),
    (BuiltinBrand::BigInt64Array, "BigInt64Array"),
    (BuiltinBrand::BigUint64Array, "BigUint64Array"),
];

/// `getPrefix`.
pub(super) fn prefix(constructor: Option<&str>, tag: &str, fallback: &str, size: &str) -> String {
    match constructor {
        None if !tag.is_empty() && fallback != tag => {
            format!("[{fallback}{size}: null prototype] [{tag}] ")
        }
        None => format!("[{fallback}{size}: null prototype] "),
        Some(constructor) if !tag.is_empty() && constructor != tag => {
            format!("{constructor}{size} [{tag}] ")
        }
        Some(constructor) => format!("{constructor}{size} "),
    }
}

/// `getIteratorBraces`.
pub(super) fn iterator_braces(kind: &str, tag: &str) -> (String, String) {
    let iterator = format!("{kind} Iterator");
    let tag = if tag == iterator || tag.is_empty() {
        iterator
    } else {
        format!("{tag}] [{iterator}")
    };
    (format!("[{tag}] {{"), "}".to_owned())
}

/// The `[tag]` suffix, unless the tag is empty or names the constructor.
fn push_tag(base: &mut String, constructor: Option<&str>, tag: &str) {
    if !tag.is_empty() && constructor != Some(tag) {
        base.push_str(&format!(" [{tag}]"));
    }
}

/// `getFunctionBase` and `getClassBase`.
pub(super) fn function_base(
    c: &mut Context<'_>,
    value: RootId,
    constructor: Option<&str>,
    tag: &str,
) -> Result<String, RootedError> {
    let source = call_primordial(c, "functionToString", value, &[])?;
    let source = c.to_string(source)?;
    if is_class_source(&source) {
        return class_base(c, value, constructor, tag);
    }
    let kind = function_kind(c, value)?;
    let mut base = format!("[{kind}");
    if constructor.is_none() {
        base.push_str(" (null prototype)");
    }
    let name = get(c, value, "name")?;
    match c.string_text(name)? {
        Some(name) if name.is_empty() => base.push_str(" (anonymous)"),
        _ => {
            let name = c.to_string(name)?;
            base.push_str(&format!(": {name}"));
        }
    }
    base.push(']');
    if let Some(constructor) = constructor {
        if constructor != kind {
            base.push_str(&format!(" {constructor}"));
        }
    }
    push_tag(&mut base, constructor, tag);
    Ok(base)
}

/// Whether `source` is a class: `class` with a body whose first brace follows no parameter
/// list.
fn is_class_source(source: &str) -> bool {
    if !(source.starts_with("class") && source.ends_with('}')) {
        return false;
    }
    let body = &source["class".len()..source.len() - 1];
    body.find('{')
        .is_some_and(|bracket| !body[..bracket].contains('('))
}

/// `Function`, prefixed by `Generator` and `Async` as the function's brands say.
fn function_kind(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let mut kind = "Function".to_owned();
    if c.has_builtin_brand_rooted(value, BuiltinBrand::GeneratorFunction)? {
        kind = format!("Generator{kind}");
    }
    if c.has_builtin_brand_rooted(value, BuiltinBrand::AsyncFunction)? {
        kind = format!("Async{kind}");
    }
    Ok(kind)
}

/// The class's own `name`, or `(anonymous)`.
fn class_name(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let name_key = c.string_rooted("name");
    let name = if c.own_property_fields_rooted(value, name_key)?.is_some() {
        let name = c.get_property_rooted(value, name_key)?;
        if c.truthy_rooted(name)? {
            c.to_string(name)?
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    Ok(if name.is_empty() {
        "(anonymous)".to_owned()
    } else {
        name
    })
}

fn class_base(
    c: &mut Context<'_>,
    value: RootId,
    constructor: Option<&str>,
    tag: &str,
) -> Result<String, RootedError> {
    let mut base = format!("class {}", class_name(c, value)?);
    if let Some(constructor) = constructor {
        if constructor != "Function" {
            base.push_str(&format!(" [{constructor}]"));
        }
    }
    push_tag(&mut base, constructor, tag);
    if constructor.is_some() {
        let parent = c.prototype_rooted(value)?;
        let parent_name = get(c, parent, "name")?;
        if c.truthy_rooted(parent_name)? {
            base.push_str(&format!(" extends {}", c.to_string(parent_name)?));
        }
    } else {
        base.push_str(" extends [null prototype]");
    }
    Ok(format!("[{base}]"))
}

impl Inspector {
    /// `getBoxedBase`.
    pub(super) fn boxed_base(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
        keys: &mut Vec<RootId>,
        constructor: Option<&str>,
        tag: &str,
    ) -> Result<String, RootedError> {
        let Some(BuiltinData::Primitive {
            brand,
            value: primitive,
        }) = c.builtin_data_rooted(value)?
        else {
            return Ok(String::new());
        };
        let kind = boxed_kind(&brand);
        if brand == BuiltinBrand::StringObject {
            drop_string_indices(c, primitive, keys)?;
        }
        let mut base = format!("[{kind}");
        if Some(kind) != constructor {
            match constructor {
                None => base.push_str(" (null prototype)"),
                Some(constructor) => base.push_str(&format!(" ({constructor})")),
            }
        }
        let stylize = std::mem::replace(&mut self.options.stylize, Stylize::Plain);
        let primitive = self.format_primitive(c, primitive);
        self.options.stylize = stylize;
        base.push_str(&format!(": {}]", primitive?));
        push_tag(&mut base, constructor, tag);
        if !keys.is_empty() || matches!(self.options.stylize, Stylize::Plain) {
            return Ok(base);
        }
        self.stylize(c, &base, &kind.to_lowercase())
    }
}

/// The name of a boxed primitive's constructor.
fn boxed_kind(brand: &BuiltinBrand) -> &'static str {
    match brand {
        BuiltinBrand::NumberObject => "Number",
        BuiltinBrand::StringObject => "String",
        BuiltinBrand::BooleanObject => "Boolean",
        BuiltinBrand::BigIntObject => "BigInt",
        BuiltinBrand::External
        | BuiltinBrand::Date
        | BuiltinBrand::RegExp
        | BuiltinBrand::NativeError
        | BuiltinBrand::Promise
        | BuiltinBrand::Map
        | BuiltinBrand::Set
        | BuiltinBrand::WeakMap
        | BuiltinBrand::WeakSet
        | BuiltinBrand::Proxy
        | BuiltinBrand::ArrayBuffer
        | BuiltinBrand::SharedArrayBuffer
        | BuiltinBrand::AnyArrayBuffer
        | BuiltinBrand::DataView
        | BuiltinBrand::TypedArray
        | BuiltinBrand::ArrayBufferView
        | BuiltinBrand::Uint8Array
        | BuiltinBrand::Uint8ClampedArray
        | BuiltinBrand::Uint16Array
        | BuiltinBrand::Uint32Array
        | BuiltinBrand::Int8Array
        | BuiltinBrand::Int16Array
        | BuiltinBrand::Int32Array
        | BuiltinBrand::BigInt64Array
        | BuiltinBrand::BigUint64Array
        | BuiltinBrand::Float16Array
        | BuiltinBrand::Float32Array
        | BuiltinBrand::Float64Array
        | BuiltinBrand::ArgumentsObject
        | BuiltinBrand::AsyncFunction
        | BuiltinBrand::GeneratorFunction
        | BuiltinBrand::GeneratorObject
        | BuiltinBrand::MapIterator
        | BuiltinBrand::SetIterator
        | BuiltinBrand::ModuleNamespaceObject
        | BuiltinBrand::SymbolObject
        | BuiltinBrand::BoxedPrimitive => "Symbol",
    }
}

/// A boxed string shows its characters as its value, so the keys that name them are dropped.
fn drop_string_indices(
    c: &mut Context<'_>,
    primitive: RootId,
    keys: &mut Vec<RootId>,
) -> Result<(), RootedError> {
    let length = c
        .string_code_units(primitive)?
        .map(|units| units.len())
        .unwrap_or_default();
    let mut kept = Vec::with_capacity(keys.len());
    for &key in keys.iter() {
        let index = c.string_text(key)?.as_deref().and_then(array_index);
        if !index.is_some_and(|index| (index as usize) < length) {
            kept.push(key);
        }
    }
    *keys = kept;
    Ok(())
}

/// The constructor name a typed array's `Symbol.toStringTag` getter reports.
pub(super) fn typed_array_name(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<&'static str, RootedError> {
    let brand = c.buffer_storage_rooted(value)?.map(|storage| storage.kind);
    let known = brand.and_then(|brand| TYPED_ARRAY_NAMES.iter().find(|(known, _)| *known == brand));
    Ok(known.map_or("Uint8Array", |(_, name)| *name))
}
