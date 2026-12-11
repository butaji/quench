//! Node's deep equality (lib/internal/util/comparisons.js: `isDeepEqual`,
//! `isDeepStrictEqual` and `isPartialStrictEqual`) and its line diff (`util.diff`,
//! internal/assert/myers_diff.js). Keys, arrays, collections, object kinds and the diff are
//! child modules.
use crate::modules::js::{Context, get, node_state};
use quench_runtime::{BuiltinBrand, BuiltinData, RootId, RootedError, ValueType};

#[path = "util_comparisons_shared_vm/arrays.rs"]
mod arrays;
#[path = "util_comparisons_shared_vm/collections.rs"]
mod collections;
#[path = "util_comparisons_shared_vm/keys.rs"]
mod keys;
#[path = "util_comparisons_shared_vm/kinds.rs"]
mod kinds;
#[path = "util_comparisons_shared_vm/line_diff.rs"]
mod line_diff;

pub(crate) use line_diff::diff;

/// `kLoose`, `kStrict` and `kPartial`: primitives by `==` without prototypes, by
/// SameValue with constructors, or strictly with `actual` allowed to hold more.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Loose,
    Strict,
    Partial,
}

/// How `keyCheck` walks a container beyond its own keys (`kNoIterator`, `kIsArray`, ...).
#[derive(Clone, Copy, PartialEq)]
enum Iteration {
    None,
    Array,
    Set,
    Map,
}

/// The two sides of a comparison: `actual` and `expected`, or `left` and `right`.
const SIDES: usize = 2;

/// The constructors whose identity strict mode compares in place of prototypes.
const WELL_KNOWN_CONSTRUCTORS: [&str; 30] = [
    "Array",
    "ArrayBuffer",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "Boolean",
    "DataView",
    "Date",
    "Error",
    "Float16Array",
    "Float32Array",
    "Float64Array",
    "Function",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Map",
    "Number",
    "Object",
    "Promise",
    "RegExp",
    "Set",
    "String",
    "Symbol",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "WeakMap",
    "WeakSet",
];
const WELL_KNOWN_KEY: &str = "\0builtin:comparisons/wellKnownConstructors";

/// Whether `left` and `right` are deeply equal in `mode`.
pub(crate) fn deep_equal(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
    mode: Mode,
) -> Result<bool, RootedError> {
    Comparison {
        mode,
        in_progress: Vec::new(),
    }
    .equal(c, left, right)
}

/// `util.isDeepStrictEqual(val1, val2)`.
pub(crate) fn is_deep_strict_equal(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let left = args.first().copied().unwrap_or(undefined);
    let right = args.get(1).copied().unwrap_or(undefined);
    let equal = deep_equal(c, left, right, Mode::Strict)?;
    Ok(c.boolean(equal))
}

/// One comparison: its mode and the objects being compared, which a cycle compares equal
/// (`memos`).
struct Comparison {
    mode: Mode,
    in_progress: Vec<RootId>,
}

use crate::modules::util_shared_vm::type_of_value as type_of;

/// `typeof value === 'object' && value !== null`.
fn is_object(c: &Context<'_>, value: RootId) -> bool {
    type_of(c, value) == ValueType::Object
}

fn is_nan(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .and_then(|value| value.as_number())
        .is_some_and(f64::is_nan)
}

fn is_undefined(c: &Context<'_>, value: RootId) -> bool {
    type_of(c, value) == ValueType::Undefined
}

fn brand(c: &mut Context<'_>, value: RootId, brand: BuiltinBrand) -> Result<bool, RootedError> {
    c.has_builtin_brand_rooted(value, brand)
}

fn object_tag(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let tag = call_primordial(c, "objectToString", value, &[])?;
    c.to_string(tag)
}

fn call_primordial(
    c: &mut Context<'_>,
    name: &str,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let function = super::util_inspect_shared_vm::primordial(c, name)?;
    c.call_rooted(function, this, args)
}

fn collection_has(
    c: &mut Context<'_>,
    collection: RootId,
    value: RootId,
    method: &str,
) -> Result<bool, RootedError> {
    let found = call_primordial(c, method, collection, &[value])?;
    c.truthy_rooted(found)
}

fn has_own(c: &mut Context<'_>, object: RootId, key: RootId) -> Result<bool, RootedError> {
    Ok(c.own_property_fields_rooted(object, key)?.is_some())
}

fn has_enumerable(c: &mut Context<'_>, object: RootId, key: RootId) -> Result<bool, RootedError> {
    Ok(c.own_property_fields_rooted(object, key)?
        .is_some_and(|fields| fields.enumerable == Some(true)))
}

fn index_key(c: &mut Context<'_>, index: usize) -> RootId {
    c.string_rooted(&index.to_string())
}

/// `ObjectKeys`.
fn object_keys(c: &mut Context<'_>, object: RootId) -> Result<Vec<RootId>, RootedError> {
    c.enumerable_own_keys_rooted(object, false, true)
}

fn own_symbols(c: &mut Context<'_>, object: RootId) -> Result<Vec<RootId>, RootedError> {
    let mut symbols = Vec::new();
    for key in c.own_keys_rooted(object)? {
        if c.is_symbol_rooted(key)? {
            symbols.push(key);
        }
    }
    Ok(symbols)
}

fn length(c: &mut Context<'_>, value: RootId, name: &str) -> Result<f64, RootedError> {
    let length = get(c, value, name)?;
    c.to_number(length)
}

/// A Map's entries, or a Set's values each paired with itself, in insertion order.
fn entries(c: &mut Context<'_>, value: RootId) -> Result<Vec<(RootId, RootId)>, RootedError> {
    Ok(match c.builtin_data_rooted(value)? {
        Some(BuiltinData::Map(entries)) => entries,
        Some(BuiltinData::Set(values)) => values.into_iter().map(|value| (value, value)).collect(),
        _ => Vec::new(),
    })
}

/// The specific brand of an ArrayBuffer or view (`TypedArrayPrototypeGetSymbolToStringTag`)
/// and the bytes it covers.
fn binary(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<(Option<BuiltinBrand>, Vec<u8>), RootedError> {
    Ok(match c.builtin_data_rooted(value)? {
        Some(BuiltinData::Bytes { brand, bytes }) => (Some(brand), bytes),
        _ => (None, Vec::new()),
    })
}

/// `isPartialUint8Array`: `expected`'s bytes occur in `actual` in order.
fn is_partial_bytes(actual: &[u8], expected: &[u8]) -> bool {
    let mut remaining = actual.iter();
    expected
        .iter()
        .all(|byte| remaining.any(|candidate| candidate == byte))
}

/// `areSimilarFloatArrays`: loose element equality over the first byte-length indices.
fn similar_float_arrays(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
) -> Result<bool, RootedError> {
    let byte_length = length(c, left, "byteLength")?;
    if byte_length != length(c, right, "byteLength")? {
        return Ok(false);
    }
    for index in 0..byte_length as usize {
        let key = index_key(c, index);
        let left_value = c.get_property_rooted(left, key)?;
        let right_value = c.get_property_rooted(right, key)?;
        if !c.strict_equal_rooted(left_value, right_value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn is_error(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    super::util_inspect_shared_vm::is_error(c, value)
}

/// `isURL`: a WHATWG URL by its own shape, not a legacy `url.parse` result.
fn is_url(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    let href = get(c, value, "href")?;
    let protocol = get(c, value, "protocol")?;
    if !c.truthy_rooted(href)? || !c.truthy_rooted(protocol)? {
        return Ok(false);
    }
    let auth = get(c, value, "auth")?;
    let path = get(c, value, "path")?;
    Ok(is_undefined(c, auth) && is_undefined(c, path))
}

/// `isBoxedPrimitive` values of the same class and equal contents.
fn equal_boxed(c: &mut Context<'_>, left: RootId, right: RootId) -> Result<bool, RootedError> {
    let (
        Some(BuiltinData::Primitive {
            brand: left_brand,
            value: left_value,
        }),
        Some(BuiltinData::Primitive {
            brand: right_brand,
            value: right_value,
        }),
    ) = (c.builtin_data_rooted(left)?, c.builtin_data_rooted(right)?)
    else {
        return Ok(false);
    };
    Ok(left_brand == right_brand && c.same_value_rooted(left_value, right_value)?)
}

/// The well-known constructors, captured once from the startup realm.
fn well_known_constructors(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(list) = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(WELL_KNOWN_KEY)
        .copied()
    {
        return Ok(list);
    }
    let mut constructors = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        WELL_KNOWN_CONSTRUCTORS
            .iter()
            .map(|name| get(c, global, name))
            .collect::<Result<Vec<_>, _>>()
    })?;
    let buffer = crate::host::shared_vm::commonjs::builtin!(c, "buffer")?;
    constructors.push(get(c, buffer, "Buffer")?);
    let list = c.array_rooted(&constructors)?;
    let list = c.retain(list)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(WELL_KNOWN_KEY.into(), list);
    Ok(list)
}

fn is_well_known_constructor(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if type_of(c, value) != ValueType::Function {
        return Ok(false);
    }
    let list = well_known_constructors(c)?;
    for constructor in c.array_like_values_rooted(list)? {
        if c.strict_equal_rooted(constructor, value)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Loose mode's verdict on values that are not strictly equal; `None` when both are objects.
fn loose_verdict(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
) -> Result<Option<bool>, RootedError> {
    if !is_object(c, left) {
        return Ok(Some(
            !is_object(c, right)
                && (c.equal_rooted(left, right)? || (is_nan(c, left) && is_nan(c, right))),
        ));
    }
    Ok(if is_object(c, right) {
        None
    } else {
        Some(false)
    })
}

/// Strict mode's verdict on values that are not strictly equal; `None` when both are objects.
fn strict_verdict(c: &Context<'_>, left: RootId, right: RootId) -> Option<bool> {
    if type_of(c, left) == ValueType::Number {
        return Some(is_nan(c, left) && is_nan(c, right));
    }
    if !is_object(c, left) || !is_object(c, right) {
        return Some(false);
    }
    None
}

impl Comparison {
    /// `innerDeepEqual`.
    fn equal(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        if c.strict_equal_rooted(left, right)? {
            return Ok(self.mode == Mode::Loose || c.same_value_rooted(left, right)?);
        }
        let verdict = if self.mode == Mode::Loose {
            loose_verdict(c, left, right)?
        } else {
            strict_verdict(c, left, right)
        };
        match verdict {
            Some(answer) => Ok(answer),
            None => self.object_comparison_start(c, left, right),
        }
    }

    /// The sizes a pair compares by: equal, or `left` larger in partial mode.
    fn sizes_fit(&self, left: f64, right: f64) -> bool {
        left == right || (self.mode == Mode::Partial && left > right)
    }

    /// Partial mode lets `left`'s bytes be longer than `right`'s.
    fn partial_length_differs(&self, left: &[u8], right: &[u8]) -> bool {
        self.mode == Mode::Partial && left.len() != right.len()
    }
}
