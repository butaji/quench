//! `inspect` with default options for the values the SDK-free writers format: a plain object
//! or short array of primitives (`inspect_flat`), with `formatValue` and `formatRaw` for each
//! entry and `groupArrayElements` for long arrays. Anything else is left to the SDK.
use super::layout::*;
use super::*;
use crate::modules::util_inspect_shared_vm::identifier_key;

/// `inspectDefaultOptions.maxArrayLength`: longer arrays end in `... n more items`, which this
/// path leaves to `inspect`.
const MAX_ARRAY_LENGTH: usize = crate::modules::console_format_shared_vm::DEFAULT_MAX_ARRAY_LENGTH;
/// `formatPrimitive` splits a string into lines past `kMinLineLength` and past
/// `breakLength - indentationLvl - STRING_LINE_RESERVE` characters.
const MIN_LINE_LENGTH: usize = 16;
pub(crate) const STRING_LINE_RESERVE: usize = 4;
/// The internal brands `formatValue` and `formatRaw` test before a value's prototype: each
/// is written its own way whatever its prototype, and a proxy is inspected through its target.
const INSPECTED_BRANDS: [quench_runtime::BuiltinBrand; 18] = {
    use quench_runtime::BuiltinBrand::*;
    [
        Proxy,
        External,
        Date,
        RegExp,
        NativeError,
        Promise,
        Map,
        Set,
        WeakMap,
        WeakSet,
        AnyArrayBuffer,
        ArrayBufferView,
        ArgumentsObject,
        GeneratorObject,
        MapIterator,
        SetIterator,
        ModuleNamespaceObject,
        BoxedPrimitive,
    ]
};
pub(crate) use crate::modules::keys::INSPECT_CUSTOM;
/// `strEscape`'s default quote; a string holding it, a backslash, or a character outside
/// printable ASCII would be escaped or quoted otherwise, which this path leaves to `inspect`.
const SINGLE_QUOTE: char = '\'';
const BACKSLASH: char = '\\';

/// `inspectDefaultOptions.depth`: deeper containers are written as `[Object]` or `[Array]`.
const DEPTH: usize = 2;

/// The state `inspect` threads through one value's containers (`ctx`).
#[derive(Default)]
struct Inspection {
    /// `ctx.indentationLvl`.
    indentation: usize,
    /// `ctx.currentDepth`: the depth of the container inspected last.
    current_depth: usize,
    /// `ctx.seen`: the containers being inspected, a circular one of which `inspect` labels.
    seen: Vec<RootId>,
}

/// `inspect` with default options for a plain object or an array of at most
/// `MAX_ARRAY_LENGTH` (`formatValue`), whose containers hold only primitives and
/// such containers; `None` for any value whose output depends on more: a proxy or another
/// builtin brand, another prototype or constructor, a `Symbol.toStringTag` or
/// `util.inspect.custom` member, a symbol, accessor or non-identifier key, a hole, a circular
/// reference, or a string `strEscape` would change.
pub(super) fn inspect_flat(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<Option<String>, RootedError> {
    if context.value_type_rooted(value) != Some(quench_runtime::ValueType::Object) {
        return Ok(None);
    }
    inspect_container(context, &mut Inspection::default(), value, 0)
}

/// `formatValue` of a property value at `recurse_times`.
fn inspect_value(
    context: &mut NativeContext<'_>,
    inspection: &mut Inspection,
    value: RootId,
    recurse_times: usize,
) -> Result<Option<String>, RootedError> {
    use quench_runtime::ValueType;
    match context.value_type_rooted(value) {
        Some(ValueType::Object) => inspect_container(context, inspection, value, recurse_times),
        Some(ValueType::String) => {
            let text = context.string_text(value)?.unwrap_or_default();
            let split = text.len() > MIN_LINE_LENGTH
                && text.len() + inspection.indentation + STRING_LINE_RESERVE > BREAK_LENGTH;
            let plain = text.chars().all(|character| {
                matches!(character, ' '..='~')
                    && character != SINGLE_QUOTE
                    && character != BACKSLASH
            });
            Ok((plain && !split).then(|| format!("{SINGLE_QUOTE}{text}{SINGLE_QUOTE}")))
        }
        _ => inspect_primitive(context, value),
    }
}

/// `formatRaw` and `reduceToSingleString` for a plain object or short array.
fn inspect_container(
    context: &mut NativeContext<'_>,
    inspection: &mut Inspection,
    value: RootId,
    recurse_times: usize,
) -> Result<Option<String>, RootedError> {
    if !is_fresh_container(context, inspection, value)? {
        return Ok(None);
    }
    let array = context.is_array_rooted(value)?;
    if !is_plain_shape(context, value, array)? {
        return Ok(None);
    }
    let Some(properties) = written_properties(context, value, array)? else {
        return Ok(None);
    };
    if let Some(text) = elided_container(&properties, array, recurse_times) {
        return Ok(Some(text));
    }
    let (open, close) = brackets(array);
    let recurse_times = recurse_times + 1;
    let Some((entries, numeric)) =
        inspect_members(context, inspection, value, &properties, recurse_times)?
    else {
        return Ok(None);
    };
    let count = entries.len();
    let grouped = group_members(entries, array, numeric, inspection.indentation);
    let compact = inspection.current_depth - recurse_times < COMPACT && grouped.len() == count;
    Ok(Some(reduce_to_string(
        &grouped,
        compact,
        open,
        close,
        inspection.indentation,
    )))
}

/// The brackets of a plain object or array.
fn brackets(array: bool) -> (&'static str, &'static str) {
    if array { ("[", "]") } else { ("{", "}") }
}

/// `formatRaw`'s text for a container without entries, or nested past `DEPTH`; `None` for any
/// other container.
fn elided_container(
    properties: &[WrittenKey],
    array: bool,
    recurse_times: usize,
) -> Option<String> {
    if properties.is_empty() {
        let (open, close) = brackets(array);
        return Some(format!("{open}{close}"));
    }
    (recurse_times > DEPTH).then(|| if array { "[Array]" } else { "[Object]" }.to_owned())
}

/// Whether `value`'s prototype and symbol members let `formatRaw` write it as a plain object
/// or array.
fn is_plain_shape(
    context: &mut NativeContext<'_>,
    value: RootId,
    array: bool,
) -> Result<bool, RootedError> {
    let global = context.global_root()?;
    let Some(prototype) = plain_prototype(context, global, value, array)? else {
        return Ok(false);
    };
    symbol_members_absent(context, global, value, prototype)
}

/// Whether `value` is a container `formatValue` may write: not one of the `INSPECTED_BRANDS`,
/// and not already being inspected.
fn is_fresh_container(
    context: &mut NativeContext<'_>,
    inspection: &Inspection,
    value: RootId,
) -> Result<bool, RootedError> {
    for brand in INSPECTED_BRANDS {
        if context.has_builtin_brand_rooted(value, brand)? {
            return Ok(false);
        }
    }
    for &seen in &inspection.seen {
        if context.strict_equal_rooted(seen, value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The prototype a plain object or array must have to be written as one (`getConstructorName`):
/// the global `Object` or `Array`'s own prototype, which names the constructor, with no own
/// `constructor` on `value`. `None` for any other prototype.
fn plain_prototype(
    context: &mut NativeContext<'_>,
    global: RootId,
    value: RootId,
    array: bool,
) -> Result<Option<RootId>, RootedError> {
    let name = if array { "Array" } else { "Object" };
    let Some(constructor) = context.startup_data_property_rooted(global, name) else {
        return Ok(None);
    };
    let Some(prototype) = context.startup_data_property_rooted(constructor, quench_runtime::static_name!("prototype")) else {
        return Ok(None);
    };
    let actual_prototype = context.prototype_rooted(value)?;
    if !context.strict_equal_rooted(actual_prototype, prototype)? {
        return Ok(None);
    }
    let constructor_key = context.string_rooted("constructor");
    if context
        .own_property_fields_rooted(value, constructor_key)?
        .is_some()
    {
        return Ok(None);
    }
    let named = context
        .own_property_fields_rooted(prototype, constructor_key)?
        .and_then(|fields| fields.value);
    match named {
        Some(named) if context.strict_equal_rooted(named, constructor)? => Ok(Some(prototype)),
        _ => Ok(None),
    }
}

/// The `Symbol.toStringTag` and `util.inspect.custom` keys, the symbol members `formatRaw`
/// writes itself; `None` when the global `Symbol` does not reach them.
fn symbol_keys(
    context: &mut NativeContext<'_>,
    global: RootId,
) -> Result<Option<(RootId, RootId)>, RootedError> {
    let Some(symbol) = context.startup_data_property_rooted(global, quench_runtime::static_name!("Symbol")) else {
        return Ok(None);
    };
    let Some(tag) = context.startup_data_property_rooted(symbol, quench_runtime::static_name!("toStringTag")) else {
        return Ok(None);
    };
    let Some(symbol_for) = context.startup_data_property_rooted(symbol, quench_runtime::static_name!("for")) else {
        return Ok(None);
    };
    let custom_key = context.string_rooted(INSPECT_CUSTOM);
    let custom = context.call_rooted(symbol_for, symbol, &[custom_key])?;
    Ok(Some((tag, custom)))
}

/// Whether neither `value` nor its `prototype` owns one of the `symbol_keys`.
fn symbol_members_absent(
    context: &mut NativeContext<'_>,
    global: RootId,
    value: RootId,
    prototype: RootId,
) -> Result<bool, RootedError> {
    let Some((tag, custom)) = symbol_keys(context, global)? else {
        return Ok(false);
    };
    for holder in [value, prototype] {
        for key in [tag, custom] {
            if context.own_property_fields_rooted(holder, key)?.is_some() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The keys `formatProperty` writes: a name, or `None` for an array element's index.
type WrittenKey = (RootId, Option<String>);

/// An array's element keys and its length; `None` for an array longer than `MAX_ARRAY_LENGTH`.
fn array_elements(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<Option<(Vec<WrittenKey>, usize)>, RootedError> {
    let length_key = context.string_rooted("length");
    let length = context.get_property_rooted(value, length_key)?;
    let length = context.to_number(length)? as usize;
    if length > MAX_ARRAY_LENGTH {
        return Ok(None);
    }
    let mut elements = Vec::with_capacity(length);
    for index in 0..length {
        elements.push((context.string_rooted(&index.to_string()), None));
    }
    Ok(Some((elements, length)))
}

/// The keys `formatProperty` writes for `value`: an array's elements, then an object's
/// enumerable own string keys. `None` when a key needs `inspect`.
fn written_properties(
    context: &mut NativeContext<'_>,
    value: RootId,
    array: bool,
) -> Result<Option<Vec<WrittenKey>>, RootedError> {
    let (mut properties, length) = match array {
        true => match array_elements(context, value)? {
            Some(elements) => elements,
            None => return Ok(None),
        },
        false => (Vec::new(), 0),
    };
    if !push_own_keys(context, value, array, length, &mut properties)? {
        return Ok(None);
    }
    Ok(Some(properties))
}

/// The text of a string key; `None` for a symbol key.
fn string_key_name(
    context: &mut NativeContext<'_>,
    key: RootId,
) -> Result<Option<String>, RootedError> {
    use quench_runtime::ValueType;
    if context.value_type_rooted(key) != Some(ValueType::String) {
        return Ok(None);
    }
    Ok(Some(context.string_text(key)?.unwrap_or_default()))
}

/// Whether an array's own key is one of its elements, or its `length`.
fn is_array_element_key(name: &str, length: usize) -> bool {
    name == "length" || name.parse::<usize>().is_ok_and(|index| index < length)
}

/// Whether `key` is an enumerable own property of `value`.
fn is_enumerable_own(
    context: &mut NativeContext<'_>,
    value: RootId,
    key: RootId,
) -> Result<bool, RootedError> {
    Ok(context
        .own_property_fields_rooted(value, key)?
        .is_some_and(|fields| fields.enumerable == Some(true)))
}

/// Pushes the enumerable own string keys of `value` that `formatProperty` writes, after an
/// array's `length` elements. `false` when a key needs `inspect`: an array's other keys, a
/// key `identifier_key` does not match, and `__proto__`, which the path leaves to `inspect`.
fn push_own_keys(
    context: &mut NativeContext<'_>,
    value: RootId,
    array: bool,
    length: usize,
    properties: &mut Vec<WrittenKey>,
) -> Result<bool, RootedError> {
    for key in context.own_keys_rooted(value)? {
        let Some(name) = string_key_name(context, key)? else {
            return Ok(false);
        };
        if array && is_array_element_key(&name, length) {
            continue;
        }
        if !is_enumerable_own(context, value, key)? {
            continue;
        }
        if array || !identifier_key(&name) || name == "__proto__" {
            return Ok(false);
        }
        properties.push((key, Some(name)));
    }
    Ok(true)
}

/// The entries of `value`'s `properties` (`inspect_entries`), with `value` on the seen stack
/// while they are inspected.
fn inspect_members(
    context: &mut NativeContext<'_>,
    inspection: &mut Inspection,
    value: RootId,
    properties: &[WrittenKey],
    recurse_times: usize,
) -> Result<Option<(Vec<String>, bool)>, RootedError> {
    inspection.seen.push(value);
    inspection.current_depth = recurse_times;
    let found = inspect_entries(context, inspection, value, properties, recurse_times)?;
    inspection.seen.pop();
    Ok(found)
}

/// `formatProperty` of each of `properties` on `value`, in order, at `recurse_times`, with
/// whether every value is a number or a bigint (`numeric`). `None` when one needs `inspect`.
fn inspect_entries(
    context: &mut NativeContext<'_>,
    inspection: &mut Inspection,
    value: RootId,
    properties: &[WrittenKey],
    recurse_times: usize,
) -> Result<Option<(Vec<String>, bool)>, RootedError> {
    use quench_runtime::ValueType;
    let mut entries = Vec::with_capacity(properties.len());
    let mut numeric = true;
    for (key, name) in properties {
        let Some(fields) = context.own_property_fields_rooted(value, *key)? else {
            return Ok(None);
        };
        let (Some(property), None, None) = (fields.value, fields.get, fields.set) else {
            return Ok(None);
        };
        numeric &= matches!(
            context.value_type_rooted(property),
            Some(ValueType::Number | ValueType::BigInt)
        );
        inspection.indentation += ENTRY_INDENTATION;
        let entry = inspect_value(context, inspection, property, recurse_times)?;
        inspection.indentation -= ENTRY_INDENTATION;
        let Some(entry) = entry else {
            return Ok(None);
        };
        entries.push(match name {
            Some(name) => format!("{name}: {entry}"),
            None => entry,
        });
    }
    Ok(Some((entries, numeric)))
}
